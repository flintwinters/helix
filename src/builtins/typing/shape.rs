//! Shapes: incomplete descriptions of a record that combine by parent merging. A shape is
//! `{type: shape, name, parents, fields, values, provenance, concrete}`. Merging parents merges fields,
//! defaults and fixed values and nothing else (no methods, no dispatch), so the result is always
//! the flat record one could have written by hand.
//!
//! Merge rules, in full:
//! - parents contribute in order; a field's declaration and its fixed value each come from one source;
//! - two parents that disagree on a field's declaration, or on its fixed value, are a `conflict`
//!   unless the merging parents shape resolves it: it may redeclare the field (as a subtype of every
//!   parent's declaration) and set the value;
//! - lists and maps never merge element-wise: a value is taken whole or conflicts;
//! - `realize` fills defaults and refuses (`unfilled`) while a required field has no value.

use crate::value::Hash;
use crate::value::Value;

use super::construct::{descriptor, validate_field};
use super::ty::{check_ty, constraints, mapping, predicate, predicate_shape, same_predicate, subtype, value_kind, Field, Pred, Ty, ValueKind, Violation, DEFAULT_SOURCE};
use crate::builtins::fault::Fault;
use crate::builtins::value::{equal, is_function};
use crate::model::string as s;

/// One field of a shape: its declaration, who declared it, and its value with who supplied it.
#[derive(Clone)]
struct Slot {
    name: String,
    spec: Value,
    declared_by: String,
    value: Option<(Value, String, ValueKind)>,
}

/// Argument positions of the declared fields and fixed values, for blaming the right one.
#[derive(Clone, Copy)]
struct Where {
    fields: usize,
    values: usize,
}

struct Shape {
    name: String,
    parents: Vec<String>,
    slots: Vec<Slot>,
    /// Predicates over the whole record of values, checked when the shape is realized, each
    /// with the name of the shape that added it (`constraint_sources` in the descriptor).
    constraints: Vec<(Value, String)>,
    concrete: bool,
}

pub(super) fn apply(actor: &str, args: &[Value], pred: &mut Pred) -> Result<Value, Fault> {
    match actor {
        "shape" => {
            let values = if args.len() > 2 { hash_arg(args, 2)? } else { &Hash::new() };
            Ok(extend(name_arg(args, 0)?, &[], fields_arg(args, 1)?, values, Where { fields: 1, values: 2 }, pred)?.to_value())
        }
        "extend" => Ok(extend(name_arg(args, 0)?, &parents_arg(args, 1)?, fields_arg(args, 2)?, hash_arg(args, 3)?, Where { fields: 2, values: 3 }, pred)?.to_value()),
        "from_parents" => {
            let shape = extend(name_arg(args, 0)?, &parents_arg(args, 1)?, &Hash::new(), hash_arg(args, 2)?, Where { fields: 1, values: 2 }, pred)?;
            Ok(realize(shape, None, pred)?.to_value())
        }
        "realize" => Ok(realize(Shape::from_value(&args[0], 0)?, Some(0), pred)?.to_value()),
        "open_fields" => open_fields(&args[0]),
        "constrain" => {
            let mut shape = Shape::from_value(&args[0], 0)?;
            if !is_function(&args[1]) {
                return Err(Fault::expected(1, "function", &args[1]));
            }
            predicate_shape(&args[1]).map_err(|why| Fault::at(1, "type", why))?;
            let name = shape.name.clone();
            shape.constraints.push((args[1].clone(), name));
            // A stronger declaration needs explicit realization before its values are planned.
            shape.concrete = false;
            Ok(shape.to_value())
        }
        _ => unreachable!("`{actor}` is not a shape builtin"),
    }
}


/// Required fields still needing a value; defaults and optional fields need no override.
fn open_fields(value: &Value) -> Result<Value, Fault> {
    let shape = Shape::from_value(value, 0)?;
    let mut fields = Hash::new();
    for slot in shape.slots {
        let field = Field::parse(&slot.spec).map_err(|why| Fault::at(0, "type", why))?;
        if slot.value.is_none() && field.required && field.default.is_none() {
            fields.insert(s(&slot.name), slot.spec);
        }
    }
    Ok(Value::Hash(fields))
}

fn name_arg(args: &[Value], at: usize) -> Result<&str, Fault> {
    match &args[at] {
        Value::String(name) if !name.is_empty() => Ok(name),
        other => Err(Fault::expected(at, "a non-empty shape name", other)),
    }
}

fn hash_arg(args: &[Value], at: usize) -> Result<&Hash, Fault> {
    match &args[at] {
        Value::Hash(h) => Ok(h),
        other => Err(Fault::expected(at, "map", other)),
    }
}

/// The declared fields of the record type at `at`.
fn fields_arg(args: &[Value], at: usize) -> Result<&Hash, Fault> {
    match &args[at] {
        Value::Hash(map) if map.get(&s("type")) == Some(&s("record")) => match map.get(&s("fields")) {
            Some(Value::Hash(fields)) => Ok(fields),
            _ => Err(Fault::at(at, "type", "malformed record type".into())),
        },
        other => Err(Fault::expected(at, "a record type of fields", other)),
    }
}

fn parents_arg(args: &[Value], at: usize) -> Result<Vec<Shape>, Fault> {
    match &args[at] {
        Value::Array(items) => items.iter().map(|item| Shape::from_value(item, at)).collect(),
        other => Err(Fault::expected(at, "list of shapes", other)),
    }
}

impl Shape {
    fn from_value(shape: &Value, arg: usize) -> Result<Shape, Fault> {
        let bad = || Fault::at(arg, "type", "expected a shape".into());
        let Value::Hash(map) = shape else { return Err(bad()) };
        let get = |k: &str| map.get(&s(k));
        let (Some(Value::String(name)), Some(Value::Hash(fields)), Some(Value::Hash(values)), Some(Value::Hash(prov)), Some(Value::Array(parents)), Some(Value::Boolean(concrete))) =
            (get("name"), get("fields"), get("values"), get("provenance"), get("parents"), get("concrete"))
        else {
            return Err(bad());
        };
        if get("type") != Some(&s("shape")) {
            return Err(bad());
        }
        let source = |field: &str, which: &str| match prov.get(&s(field)) {
            Some(Value::Hash(entry)) => match entry.get(&s(which)) {
                Some(Value::String(by)) => Ok(by.to_string()),
                _ => Err(bad()),
            },
            _ => Err(bad()),
        };
        let checks = constraints(map).map_err(|why| Fault::at(arg, "type", why))?;
        let sources: Vec<String> = match get("constraint_sources") {
            // A hand-written descriptor declares its own constraints.
            None => vec![name.to_string(); checks.len()],
            Some(Value::Array(items)) if items.len() == checks.len() =>
                items.iter().map(|item| if let Value::String(by) = item { Ok(by.to_string()) } else { Err(bad()) }).collect::<Result<_, _>>()?,
            _ => return Err(Fault::at(arg, "type", "shape `constraint_sources` must name one shape per constraint".into())),
        };
        let constraints = checks.into_iter().zip(sources).collect();
        let slots = fields
            .iter()
            .map(|(field, spec)| {
                let Value::String(field) = field else { return Err(bad()) };
                let value = values.get(&s(field)).map(|v| {
                    let kind = value_kind(map, field).map_err(|why| Fault::at(arg, "type", why))?;
                    Ok((v.clone(), source(field, "value")?, kind))
                }).transpose()?;
                Ok(Slot { name: field.to_string(), spec: spec.clone(), declared_by: source(field, "type")?, value })
            })
            .collect::<Result<_, _>>()?;
        let parents = parents.iter().map(|p| if let Value::String(p) = p { Ok(p.to_string()) } else { Err(bad()) }).collect::<Result<_, _>>()?;
        Ok(Shape { name: name.to_string(), parents, slots, constraints, concrete: *concrete })
    }

    fn to_value(&self) -> Value {
        let (mut fields, mut values, mut provenance) = (Hash::new(), Hash::new(), Hash::new());
        for slot in &self.slots {
            fields.insert(s(&slot.name), slot.spec.clone());
            let mut origin = Hash::new();
            origin.insert(s("type"), s(&slot.declared_by));
            if let Some((value, by, kind)) = &slot.value {
                values.insert(s(&slot.name), value.clone());
                origin.insert(s("value"), s(by));
                origin.insert(s("value_kind"), s(kind.as_str()));
            }
            provenance.insert(s(&slot.name), Value::Hash(origin));
        }
        let mut shape = descriptor("shape", [("name", s(&self.name)), ("parents", Value::Array(self.parents.iter().map(|p| s(p)).collect()))]);
        if let Value::Hash(map) = &mut shape {
            for (k, v) in [("fields", fields), ("values", values)] {
                map.insert(s(k), Value::Hash(v));
            }
            if !self.constraints.is_empty() {
                map.insert(s("constraints"), Value::Array(self.constraints.iter().map(|(check, _)| check.clone()).collect()));
                map.insert(s("constraint_sources"), Value::Array(self.constraints.iter().map(|(_, by)| s(by)).collect()));
            }
            map.insert(s("provenance"), Value::Hash(provenance));
            map.insert(s("concrete"), Value::Boolean(self.concrete));
        }
        shape
    }
}

/// One disagreement found while merging; `extend` reports all of them in one `conflict` error.
struct Conflict {
    field: String,
    sources: [String; 2],
    message: String,
    arg: usize,
}

fn conflict(field: &str, first: &str, second: &str, what: &str, resolver: &str) -> Conflict {
    let message = format!("field `{field}` has {what} from both `{first}` and `{second}`; resolve it in `{resolver}`");
    Conflict { field: field.into(), sources: [first.into(), second.into()], message, arg: 1 }
}

/// Blame the first conflict's argument; `data.conflicts` lists every conflict in field order.
fn conflicts_fault(found: Vec<Conflict>) -> Fault {
    let more = match found.len() {
        1 => String::new(),
        n => format!(" (and {} more conflict{})", n - 1, if n == 2 { "" } else { "s" }),
    };
    let message = format!("{}{more}", found[0].message);
    let entries: Vec<_> = found
        .iter()
        .map(|c| mapping([("field", s(&c.field)), ("sources", Value::Array(c.sources.iter().map(|x| s(x)).collect())), ("message", s(&c.message))]))
        .collect();
    Fault { hint: None, cause: None, kind: "conflict".into(), message, arg: Some(found[0].arg), data: Some(mapping([("conflicts", Value::Array(entries.into()))])) }
}

/// Merge `parents` with this shape's own `fields` and `values` (arguments 2 and 3 of `extend`).
fn extend(name: &str, parents: &[Shape], fields: &Hash, values: &Hash, at: Where, pred: &mut Pred) -> Result<Shape, Fault> {
    let mut order: Vec<&str> = Vec::new();
    for slot in parents.iter().flat_map(|p| &p.slots) {
        if !order.contains(&slot.name.as_str()) {
            order.push(&slot.name);
        }
    }
    let own_order: Vec<String> = fields.keys().map(|k| if let Value::String(k) = k { k.to_string() } else { String::new() }).collect();
    let (mut slots, mut conflicts) = (Vec::new(), Vec::new());
    for field in order.iter().map(|f| f.to_string()).chain(own_order.into_iter().filter(|f| !parents.iter().any(|p| p.slots.iter().any(|s| s.name == *f)))) {
        let merged: Vec<&Slot> = parents.iter().filter_map(|p| p.slots.iter().find(|s| s.name == field)).collect();
        let own_spec = fields.get(&s(&field));
        let own_value = values.get(&s(&field));
        let (spec, declared_by) = match own_spec {
            Some(spec) => {
                conflicts.extend(narrow(&field, spec, &merged, name, at.fields, pred)?);
                (spec.clone(), name.to_string())
            }
            None => {
                // Defaults and captured predicates can distinguish language-equal values;
                // choosing an merged declaration must not change behavior with parent order.
                for other in merged.iter().skip(1) {
                    if !other.spec.same_view(&merged[0].spec) {
                        conflicts.push(conflict(&field, &merged[0].declared_by, &other.declared_by, "different declarations", name));
                        continue;
                    }
                    // Preserve validation of duplicate declarations even when no value is set.
                    Field::parse(&merged[0].spec).map_err(|why| Fault::at(1, "type", why))?;
                }
                (merged[0].spec.clone(), merged[0].declared_by.clone())
            }
        };
        let value = match own_value {
            Some(v) => Some((v.clone(), name.to_string(), ValueKind::Explicit)),
            None => {
                let supplied: Vec<&(Value, String, ValueKind)> = merged.iter().filter_map(|s| s.value.as_ref()).collect();
                match supplied.iter().find(|other| !equal(&other.0, &supplied[0].0)) {
                    Some(other) => {
                        conflicts.push(conflict(&field, &supplied[0].1, &other.1, "different values", name));
                        None
                    }
                    None => {
                        // An equal default cannot erase another parent's fixed-value obligation.
                        let selected = supplied.iter().copied().find(|v| v.2 == ValueKind::Explicit)
                            .or_else(|| supplied.first().copied());
                        if let Some(first) = selected {
                            // Only winning contributions must agree on a representative:
                            // membership equality alone does not preserve predicate behavior.
                            if let Some(other) = supplied.iter().find(|v| v.2 == first.2 && !v.0.same_view(&first.0)) {
                                conflicts.push(conflict(&field, &first.1, &other.1, "different value representations", name));
                            }
                        }
                        selected.cloned()
                    }
                }
            }
        };
        slots.push(Slot { name: field, spec, declared_by, value });
    }
    if !conflicts.is_empty() {
        return Err(conflicts_fault(conflicts));
    }
    if let Some(stray) = values.keys().find(|k| !slots.iter().any(|slot| s(&slot.name) == **k)) {
        let Value::String(stray) = stray else { unreachable!("value names are strings") };
        return Err(Fault::at(at.values, "type", format!("`{name}` sets `{stray}`, which no parent or field declares")));
    }
    let mut constraints: Vec<(Value, String)> = Vec::new();
    for constraint in parents.iter().flat_map(|p| &p.constraints) {
        if !constraints.iter().any(|existing| same_predicate(&existing.0, &constraint.0)) {
            constraints.push(constraint.clone());
        }
    }
    let shape = Shape { name: name.to_string(), parents: parents.iter().map(|p| p.name.clone()).collect(), slots, constraints, concrete: false };
    validate(&shape, Some(at.fields), Some(at), pred)?;
    Ok(shape)
}

/// A redeclared field must fit every merged declaration (be a subtype, and no less required);
/// each parent declaration it does not fit is one conflict.
fn narrow(field: &str, spec: &Value, merged: &[&Slot], name: &str, arg: usize, pred: &mut Pred) -> Result<Vec<Conflict>, Fault> {
    let own = Field::parse(spec).map_err(|why| Fault::at(arg, "type", why))?;
    let mut found = Vec::new();
    for slot in merged {
        let theirs = Field::parse(&slot.spec).map_err(|why| Fault::at(1, "type", why))?;
        if !subtype(&own.ty, &theirs.ty, pred) || (!own.required && theirs.required) {
            let message = format!("`{name}` redeclares field `{field}` in a way that does not fit the declaration from `{}`", slot.declared_by);
            found.push(Conflict { field: field.into(), sources: [slot.declared_by.clone(), name.into()], message, arg });
        }
    }
    Ok(found)
}

/// Every set value must fit its field's type; all misfits are reported together. Each misfit names
/// the shapes that declared the field and supplied the value; while merging (`own` is given) the
/// first misfit blames this shape's own value or redeclaration, whichever it contributed.
fn validate(shape: &Shape, declaration_arg: Option<usize>, own: Option<Where>, pred: &mut Pred) -> Result<(), Fault> {
    let mut found = Vec::new();
    for slot in &shape.slots {
        let field = Field::parse(&slot.spec).map_err(|why| Fault { arg: declaration_arg, ..Fault::whole("type", why) })?;
        validate_field(&field, declaration_arg.unwrap_or(0), pred)
            .map_err(|fault| Fault { arg: declaration_arg, ..fault })?;
        let Some((value, supplied_by, _)) = &slot.value else { continue };
        let blame = own.and_then(|at| if *supplied_by == shape.name { Some(at.values) } else if slot.declared_by == shape.name { Some(at.fields) } else { None });
        for (mut violation, text) in check_slot(&slot.name, value, &field.ty, pred) {
            if let Value::Hash(entry) = &mut violation {
                entry.insert(s("declared_by"), s(&slot.declared_by));
                entry.insert(s("supplied_by"), s(supplied_by));
            }
            found.push((violation, format!("{text}{}", origin(&shape.name, &slot.declared_by, supplied_by)), blame));
        }
    }
    let Some((_, first, blame)) = found.first() else { return Ok(()) };
    let message = format!("{} misfit{} in the values of `{}`: {first}", found.len(), if found.len() == 1 { "" } else { "s" }, shape.name);
    let broken = found.iter().any(|(v, _, _)| matches!(v, Value::Hash(h) if h.get(&s("rule")).and_then(Value::as_str) == Some("predicate_error")));
    Err(Fault { hint: None, cause: None, kind: if broken { "predicate" } else { "type" }.into(), message, arg: *blame, data: Some(mapping([("violations", Value::Array(found.into_iter().map(|f| f.0).collect()))])) })
}

/// Name the other shapes behind a misfit; a shape's own declaration and value need no note.
fn origin(name: &str, declared_by: &str, supplied_by: &str) -> String {
    let mut notes = Vec::new();
    if declared_by != name {
        notes.push(format!("declared by `{declared_by}`"));
    }
    if supplied_by != name && supplied_by != declared_by {
        notes.push(format!("value from `{supplied_by}`"));
    }
    if notes.is_empty() { String::new() } else { format!(" ({})", notes.join(", ")) }
}

fn check_slot(field: &str, value: &Value, ty: &Ty, pred: &mut Pred) -> Vec<(Value, String)> {
    check_ty(value, ty, pred)
        .into_iter()
        .map(|v| {
            let at = format!("/{field}{}", if v.at() == "/" { String::new() } else { v.at().to_string() });
            let Value::Hash(mut fields) = v.to_value() else { unreachable!() };
            fields.insert(s("at"), s(&at));
            (Value::Hash(fields), format!("{at}: {}", v.message()))
        })
        .collect()
}

/// Whole-record constraints run on the realized values; each failure is reported.
fn constrained(shape: &Shape, pred: &mut Pred) -> Result<(), Fault> {
    let values = Value::Hash(shape.slots.iter().filter_map(|slot| slot.value.as_ref().map(|(v, _, _)| (s(&slot.name), v.clone()))).collect());
    let mut found = Vec::new();
    for (i, (check, by)) in shape.constraints.iter().enumerate() {
        let from = if *by == shape.name { String::new() } else { format!(", added by `{by}`") };
        let (rule, why) = match predicate(pred, check, &values) {
            Ok(true) => continue,
            Ok(false) => ("constraint", format!("constraint {i} of `{}`{from} does not hold", shape.name)),
            Err(why) => ("predicate_error", format!("constraint {i} of `{}`{from} failed to run: {why}", shape.name)),
        };
        found.push((Violation::new("/", &Ty::Shape(Vec::new(), Vec::new(), Vec::new()), Some(&values), rule, why).predicate(check), by));
    }
    if found.is_empty() {
        return Ok(());
    }
    let entries: Vec<_> = found.iter().map(|(violation, by)| {
        let Value::Hash(mut entry) = violation.to_value() else { unreachable!("violations are maps") };
        entry.insert(s("added_by"), s(by));
        Value::Hash(entry)
    }).collect();
    let kind = if found.iter().any(|(v, _)| v.rule() == "predicate_error") { "predicate" } else { "type" };
    Err(Fault { hint: None, cause: None, kind: kind.into(), message: found[0].0.message().into(), arg: None, data: Some(mapping([("violations", Value::Array(entries.into()))])) })
}

/// Fill defaults and mark the shape concrete, or fail listing every required field still open.
fn realize(mut shape: Shape, arg: Option<usize>, pred: &mut Pred) -> Result<Shape, Fault> {
    let mut missing = Vec::new();
    for slot in &mut shape.slots {
        if slot.value.is_some() {
            continue;
        }
        let field = Field::parse(&slot.spec).map_err(|why| Fault { arg, ..Fault::whole("type", why) })?;
        match field.default {
            Some(default) => slot.value = Some((default, format!("{DEFAULT_SOURCE}{}", slot.declared_by), ValueKind::Default)),
            None if field.required => missing.push(slot.clone()),
            None => {}
        }
    }
    if !missing.is_empty() {
        let list = missing.iter().map(|m| format!("`{}` (required by {})", m.name, m.declared_by)).collect::<Vec<_>>().join(", ");
        let entries:Vec<_> = missing.iter().map(|m| mapping([("field", s(&m.name)), ("required_by", s(&m.declared_by))])).collect();
        let message = format!("shape `{}` is unfilled: missing {list}", shape.name);
        return Err(Fault { hint: None, cause: None, kind: "unfilled".into(), message, arg, data: Some(mapping([("missing", Value::Array(entries.into()))])) });
    }
    validate(&shape, arg, None, pred)?;
    constrained(&shape, pred)?;
    shape.concrete = true;
    Ok(shape)
}

/// The values of a realized shape, for machine-level builtins.
pub(super) fn concrete_values(shape: &Value, arg: usize) -> Result<Hash, Fault> {
    let parsed = Shape::from_value(shape, arg)?;
    if !parsed.concrete {
        return Err(Fault::at(arg, "unfilled", format!("shape `{}` is unfilled; realize it first", parsed.name)));
    }
    Ok(parsed.slots.into_iter().filter_map(|slot| slot.value.map(|(v, _, _)| (s(&slot.name), v))).collect())
}
