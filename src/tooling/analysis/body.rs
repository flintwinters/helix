//! Static checking of function bodies and call sites without running anything. It covers a
//! deliberately small fragment: literals, annotated parameters, arithmetic and comparison,
//! conditions, sequences, declared map/filter callbacks, structural records and constant-key
//! access/update, builtin calls against their registered prototypes, calls of named functions
//! with annotated parameters, and annotation expressions
//! made of literal type constructors.
//! Unknown record fields retain `any`; other unsupported expressions have no static type.
//!
//! A finding is an `error` only when the program is certain to fail: the inferred type and the
//! expected type have no value in common. When they might agree at run time, or an expression
//! has no static type, the obligation is reported `unchecked` instead of passing silently.
use crate::builtins::{self, describe, function_type, Descriptor, Evaluation, Field, Ty};
use crate::tooling::find;
use crate::graph::{Effects, Graph, NodeId, Site, Syntax, ROOT};
use crate::model::{string as s, HelixError, Modules};
use crate::value::{Hash, Value};
use std::collections::{HashMap, HashSet};
use yaml_rust2::Yaml;

const MAX_TYPE_CONSTRUCTOR_DEPTH: usize = 8;
const MAX_TYPE_SHAPE_NODES: usize = 4096;
// Local precision limits complement the expanded inferred-type shape budget.
const MAX_INFERRED_STRING_BYTES: usize = 256;
const MAX_SEQUENCE_ALTERNATIVES: usize = 32;

/// Count expanded type structure, stopping before a shared source DAG can grow
/// into an unbounded inferred tree. Count retained value slots, but do not walk
/// their shared contents or function environments; this is not a total-memory cap.
fn type_cost(ty: &Ty, limit: usize, byte_limit: usize) -> Option<(usize, usize)> {
    let mut pending = vec![ty];
    let mut size = 0usize;
    let mut bytes = 0usize;
    while let Some(ty) = pending.pop() {
        size = size.checked_add(1)?;
        if size > limit { return None; }
        match ty {
            Ty::List(item) | Ty::Refine(item, _) | Ty::Rec(_, item) => pending.push(item),
            Ty::Map(item, keys) => { pending.push(item); pending.push(keys); }
            Ty::Fn(params, result, _) => {
                if params.len() + 1 > limit - size { return None; }
                pending.extend(params);
                pending.push(result);
            }
            Ty::Union(members) | Ty::Intersection(members) | Ty::Tuple(members) => {
                if members.len() > limit - size { return None; }
                pending.extend(members);
            }
            Ty::Record(fields) | Ty::Class(fields, ..) => {
                if fields.len() > limit - size { return None; }
                for (name, field) in fields {
                    bytes = bytes.checked_add(name.len())?;
                    size = size.checked_add(usize::from(field.default.is_some()))?;
                }
                if let Ty::Class(_, fixed, constraints) = ty {
                    size = size.checked_add(fixed.len())?.checked_add(constraints.len())?;
                    for (name, _) in fixed { bytes = bytes.checked_add(name.len())?; }
                }
                pending.extend(fields.iter().map(|(_, field)| &field.ty));
            }
            Ty::Enum(values) => {
                size = size.checked_add(values.len())?;
                for value in values {
                    if let Value::String(text) = value { bytes = bytes.checked_add(text.len())?; }
                }
            }
            Ty::Any | Ty::Never | Ty::Int | Ty::Float | Ty::Str | Ty::Bool
                | Ty::Null | Ty::Secret | Ty::Function | Ty::Vm | Ty::Promise(_) | Ty::Var(_) => {}
        }
        if size > limit || bytes > byte_limit { return None; }
        if pending.len() > limit - size { return None; }
    }
    Some((size, bytes))
}

/// The type of a value of any of `types`, in order, such as a list's elements: adjacent repeats
/// collapse, and beyond the alternative or shape budget it widens to `any`.
fn join(types: impl IntoIterator<Item = Ty>) -> Ty {
    let mut members = Vec::new();
    let mut remaining = MAX_TYPE_SHAPE_NODES - 2; // list and possible union
    let mut remaining_bytes = crate::model::MAX_VALUE_SIZE;
    // A `never` element produces no value, so it adds no alternative.
    for ty in types.into_iter().filter(|ty| *ty != Ty::Never) {
        // Compact homogeneous runs without quadratic shape comparisons.
        if members.last() == Some(&ty) {
            continue;
        }
        let Some((nodes, bytes)) = type_cost(&ty, remaining, remaining_bytes).filter(|_| members.len() < MAX_SEQUENCE_ALTERNATIVES) else {
            return Ty::Any;
        };
        remaining -= nodes;
        remaining_bytes -= bytes;
        members.push(ty);
    }
    match members.len() {
        0 => Ty::Never,
        1 => members.pop().unwrap(),
        _ => Ty::Union(members),
    }
}

/// What the checks found: definite failures, and obligations they could not settle.
#[derive(Default)]
pub(super) struct Findings {
    pub errors: Vec<HelixError>,
    pub unchecked: Vec<HelixError>,
}

/// Check the program from its root. `modules` maps each import to the module it links, so calls
/// into imported modules check against their declared signatures; [`Modules::default`] links nothing.
pub(super) fn check(graph: &Graph, modules: &Modules) -> Findings {
    check_roots(graph, modules, &[ROOT])
}

/// Analyze selected source roots using the same checker and inference cache.
pub(super) fn check_roots(graph: &Graph, modules: &Modules, roots: &[NodeId]) -> Findings {
    let mut checker = Checker::new(graph, modules);
    let mut pending = roots.to_vec();
    while let Some(id) = pending.pop() {
        match graph.syntax(id) {
            Syntax::Call(items) => {
                checker.infer(id);
                match graph.form(id) {
                    Some("fn") => checker.function(id),
                    Some("type_time") => checker.region(id),
                    _ => {}
                }
                // A computed head contains executable source just like an argument.
                pending.extend(items.iter().rev());
            }
            Syntax::Mapping(entries) => pending.extend(entries.iter().rev().map(|(_, id)| *id)),
            Syntax::Sequence(items) => pending.extend(items.iter().rev()),
            _ => {}
        }
    }
    checker.findings
}

struct Checker<'g> {
    graph: &'g Graph,
    modules: &'g Modules,
    memo: HashMap<NodeId, Option<Ty>>,
    active: HashSet<NodeId>,
    findings: Findings,
    type_memo: HashMap<(NodeId, usize), Option<Value>>,
    invalid_annotations: HashSet<NodeId>,
    exhausted: HashSet<NodeId>,
}

impl<'g> Checker<'g> {
    fn new(graph: &'g Graph, modules: &'g Modules) -> Self {
        Checker { graph, modules, memo: HashMap::new(), active: HashSet::new(), findings: Findings::default(), type_memo: HashMap::new(), invalid_annotations: HashSet::new(), exhausted: HashSet::new() }
    }
    /// Imported module bodies are inferred only to type calls into them; their own findings
    /// belong to checking that module, not the importing program.
    fn local(&self, at: NodeId) -> bool {
        self.graph.source(at).is_none()
    }
    /// The node a possibly dotted name denotes, following imports into the modules they link.
    fn named_node(&self, from: NodeId, name: &str) -> Option<NodeId> {
        self.graph.named_node(from, name, &|node| self.modules.root_of(node).unwrap_or(node))
    }
    fn error(&mut self, at: NodeId, message: String) {
        if self.local(at) {
            self.findings.errors.push(self.graph.error(at, "type", message));
        }
    }
    /// A bound of the analysis, not of the program, made a result unknown. Reported as its own
    /// `exhausted` kind in the `unchecked` list so it is never mistaken for an unsupported form.
    fn exhaust(&mut self, at: NodeId, message: &str) {
        if self.exhausted.insert(at) && self.local(at) {
            self.findings.unchecked.push(self.graph.error(at, "exhausted", message.into()));
        }
    }
    fn unchecked(&mut self, at: NodeId, message: String) {
        if self.local(at) { self.findings.unchecked.push(self.graph.error(at, "unchecked", message)); }
    }

    /// The static type of an expression, checking its operands on the way. Each node is checked once.
    fn infer(&mut self, id: NodeId) -> Option<Ty> {
        if let Some(known) = self.memo.get(&id) {
            return known.clone();
        }
        if !self.active.insert(id) {
            return None;
        }
        let found = self.infer_node(id);
        let found = if found.as_ref().is_some_and(|ty|
            type_cost(ty, MAX_TYPE_SHAPE_NODES, crate::model::MAX_VALUE_SIZE).is_none()) {
            self.exhaust(id, "the inferred type exceeds the analysis shape budget, so it is treated as unknown");
            None
        } else { found };
        self.active.remove(&id);
        self.memo.insert(id, found.clone());
        found
    }

    fn infer_node(&mut self, id: NodeId) -> Option<Ty> {
        match self.graph.syntax(id) {
            Syntax::Scalar(Yaml::Integer(_)) => Some(Ty::Int),
            Syntax::Scalar(Yaml::Real(_)) => Some(Ty::Float),
            Syntax::Scalar(Yaml::String(text)) => Some(if text.len() <= MAX_INFERRED_STRING_BYTES {
                Ty::Enum(vec![s(text)])
            } else {
                Ty::Str
            }),
            Syntax::Scalar(Yaml::Boolean(_)) => Some(Ty::Bool),
            Syntax::Scalar(Yaml::Null) => Some(Ty::Null),
            Syntax::Reference(name) if !name.contains('.') => match self.graph.lexical_site(id, name)? {
                Site::Parameter(function, index) => self.parameter_type(function, index),
                Site::Entry(target) => self.infer(target),
            },
            Syntax::Reference(name) => self.named_node(id, name).and_then(|target| self.infer(target)),
            Syntax::Call(items) => self.infer_call(id, items),
            Syntax::Sequence(items) => {
                // Every item is checked, even past the alternatives the join retains.
                let types = items.iter().map(|&item| self.infer(item).unwrap_or(Ty::Any)).collect::<Vec<_>>();
                Some(Ty::List(Box::new(join(types))))
            }
            Syntax::Mapping(entries) => {
                let mut fields = Vec::new();
                let mut remaining = Some(MAX_TYPE_SHAPE_NODES - 1);
                let mut remaining_bytes = crate::model::MAX_VALUE_SIZE;
                for (name, node) in entries {
                    let ty = self.infer(*node).unwrap_or(Ty::Any);
                    if let Some(left) = remaining {
                        let cost = remaining_bytes.checked_sub(name.len())
                            .and_then(|bytes| type_cost(&ty, left, bytes));
                        if let Some((nodes, bytes)) = cost {
                            remaining = Some(left - nodes);
                            remaining_bytes -= name.len() + bytes;
                            fields.push((name.clone(), Field { ty, required: true, default: None }));
                        } else {
                            remaining = None;
                            fields.clear();
                        }
                    }
                }
                Some(if remaining.is_some() { Ty::Record(fields) } else { Ty::Map(Box::new(Ty::Any), Box::new(Ty::Any)) })
            }
            _ => None,
        }
    }

    fn parameter_type(&mut self, function: NodeId, index: usize) -> Option<Ty> {
        let (_, annotation) = self.graph.parameters(function).ok()?.into_iter().nth(index)?;
        self.annotation(annotation?)
    }

    fn infer_call(&mut self, id: NodeId, items: &[NodeId]) -> Option<Ty> {
        let operands = &items[1..];
        let head = self.graph.identifier(items[0]);
        let Some(actor) = head.and_then(builtins::descriptor) else {
            return self.infer_user_call(id, items);
        };
        // The source pass owns arity diagnostics; it still invokes this pass
        // after finding them, so malformed calls must not index missing operands.
        let (min, max) = actor.arity;
        if operands.len() < min || max.is_some_and(|max| operands.len() > max) {
            return None;
        }
        let number = Ty::Union(vec![Ty::Int, Ty::Float]);
        match actor.name {
            "add" | "sub" | "mul" | "div" | "mod" | "neg" => {
                let types = operands.iter().map(|&operand| self.expect(operand, actor.name, &number)).collect::<Vec<_>>();
                Some(match types.into_iter().collect::<Option<Vec<_>>>() {
                    Some(all) if all.iter().all(|t| *t == Ty::Int) => Ty::Int,
                    Some(all) if all.iter().any(|t| *t == Ty::Float) && all.iter().all(|t| t.below(&number)) => Ty::Float,
                    _ => number,
                })
            }
            "lt" | "le" | "gt" | "ge" => {
                // Each operand is a number or a string, and both must be the same kind.
                let ordered = Ty::Union(vec![Ty::Int, Ty::Float, Ty::Str]);
                let types = operands.iter().map(|&operand| self.expect(operand, actor.name, &ordered)).collect::<Vec<_>>();
                if let [Some(a), Some(b)] = types.as_slice() {
                    if a.below(&ordered) && b.below(&ordered) {
                        let same = |kind: &Ty| a.below(kind) && b.below(kind);
                        let may_share = |kind: &Ty| a.overlaps(kind) && b.overlaps(kind);
                        if !may_share(&number) && !may_share(&Ty::Str) {
                            self.error(id, format!("`{}` compares two numbers or two strings, got {} and {}; \
                                convert one operand with `int`, `float` or `str`", actor.name, a.name(), b.name()));
                        } else if !same(&number) && !same(&Ty::Str) {
                            self.unchecked(id, format!("`{}` compares two numbers or two strings; {} and {} may be one of each",
                                actor.name, a.name(), b.name()));
                        }
                    }
                }
                Some(Ty::Bool)
            }
            "not" | "and" | "or" => {
                operands.iter().for_each(|&operand| drop(self.expect(operand, actor.name, &Ty::Bool)));
                Some(Ty::Bool)
            }
            "if" => {
                self.expect(operands[0], "if", &Ty::Bool);
                let (then, otherwise) = (self.infer(operands[1]), self.infer(operands[2]));
                Some(Ty::Union(vec![then?, otherwise?]))
            }
            "cond" if operands.len() % 2 == 1 => {
                let (pairs, default) = operands.split_at(operands.len() - 1);
                let mut results = Vec::new();
                for pair in pairs.chunks(2) {
                    self.expect(pair[0], "cond", &Ty::Bool);
                    results.push(self.infer(pair[1]));
                }
                results.push(self.infer(default[0]));
                Some(Ty::Union(results.into_iter().collect::<Option<Vec<_>>>()?))
            }
            "vm" | "refine" => { self.callbacks(actor.name, operands); self.prototype(actor, operands) }
            "expect" => self.annotated_value(operands[0], operands[1], "the value of `expect`"),
            "let" => self.infer(operands[1]),
            "type_time" => self.infer(operands[0]),
            "map" | "filter" => self.collection(actor.name, operands[0], operands[1]),
            "each" => { self.collection(actor.name, operands[0], operands[1]); Some(Ty::Null) }
            "call" => {
                let name = match self.graph.syntax(operands[0]) { Syntax::Reference(name) => name, _ => "the computed callee" };
                let signature = self.infer(operands[0]);
                self.apply(id, name, signature, &operands[1..])
            }
            // Collection results refine the prototype, which still checks every operand.
            "get" => { let declared = self.prototype(actor, operands); self.element(operands).or(declared) }
            "keys" | "values" => { let declared = self.prototype(actor, operands); self.entries(actor.name, operands[0]).or(declared) }
            "set" if operands.len() == 3 => { let declared = self.prototype(actor, operands); self.record_set(operands).or(declared) }
            "concat" | "slice" | "append" | "list" | "finally" | "try" | "fold" | "until" => {
                self.callbacks(actor.name, operands);
                let declared = self.prototype(actor, operands);
                self.polymorphic(actor.name, operands).or(declared)
            }
            "fn" => self.function_type(id),
            _ => self.prototype(actor, operands),
        }
    }

    /// Builtins whose prototype result is only an upper bound: the result built from the operand
    /// types they combine, when those are known. Callbacks contribute their declared or inferred
    /// result, and an accumulator its initial value, since zero iterations return it unchanged.
    fn polymorphic(&mut self, actor: &str, operands: &[NodeId]) -> Option<Ty> {
        let list = |element| Some(Ty::List(Box::new(element)));
        match actor {
            "concat" => {
                let types = operands.iter().map(|&operand| self.infer(operand)).collect::<Vec<_>>().into_iter().collect::<Option<Vec<_>>>()?;
                if types.iter().all(|ty| ty.below(&Ty::Str)) {
                    return Some(Ty::Str);
                }
                list(join(types.into_iter().map(|ty| match ty { Ty::List(element) => Some(*element), _ => None }).collect::<Option<Vec<_>>>()?))
            }
            "slice" => match self.infer(operands[0])? {
                ty if ty.below(&Ty::Str) => Some(Ty::Str),
                ty @ Ty::List(_) => Some(ty),
                _ => None,
            },
            "append" | "list" => {
                // Every operand is inferred, even past the alternatives the join retains.
                let types = operands.iter().map(|&operand| self.infer(operand)).collect::<Vec<_>>();
                let mut types = types.into_iter().map(|ty| ty.unwrap_or(Ty::Any));
                let first = match actor { "append" => match types.next()? { Ty::List(element) => Some(*element), _ => return None }, _ => None };
                list(join(first.into_iter().chain(types)))
            }
            "finally" => self.infer(operands[0]),
            "try" => Some(join([self.infer(operands[0])?, self.result_of(operands[1])?])),
            "fold" => Some(join([self.infer(operands[1])?, self.result_of(operands[0])?])),
            "until" => Some(join([self.infer(operands[2])?, self.result_of(operands[1])?])),
            _ => None,
        }
    }

    /// The functions `fold`, `until`, `try`, `vm` and `refine` invoke, checked against the values
    /// they receive: the accumulator or state joins its initial value with the step result it is
    /// fed back, a machine's function takes nothing, and a refinement predicate answers a boolean.
    fn callbacks(&mut self, actor: &str, operands: &[NodeId]) {
        match actor {
            "fold" => {
                let state = self.infer(operands[1]).zip(self.result_of(operands[0])).map(|(initial, result)| join([initial, result]));
                let element = match self.infer(operands[2]) { Some(Ty::List(element)) => Some(*element), _ => None };
                self.invoked(actor, operands[0], &[state, element]);
            }
            "until" => {
                let state = self.infer(operands[2]).zip(self.result_of(operands[1])).map(|(initial, result)| join([initial, result]));
                if let Some(done) = self.invoked(actor, operands[0], &[state.clone()]) {
                    self.callback_type(operands[0], actor, "result", &done, &Ty::Bool, false);
                }
                self.invoked(actor, operands[1], &[state]);
            }
            "try" => drop(self.invoked(actor, operands[1], &[Some(Ty::Map(Box::new(Ty::Any), Box::new(Ty::Str)))])),
            "vm" => drop(self.invoked(actor, operands[0], &[])),
            "refine" => if let Some(result) = self.invoked(actor, operands[1], &[None]) {
                self.callback_type(operands[1], actor, "result", &result, &Ty::Bool, false);
            },
            _ => {}
        }
    }

    /// A callback a form may invoke with values of the given types: an unknown signature, an arity
    /// mismatch or an argument it may not accept is an obligation, since the form need not invoke it.
    fn invoked(&mut self, actor: &str, callback: NodeId, args: &[Option<Ty>]) -> Option<Ty> {
        let Some(Ty::Fn(params, result, _)) = self.infer(callback) else {
            self.unchecked(callback, format!("`{actor}` callback has no known callable signature"));
            return None;
        };
        if params.len() != args.len() {
            self.unchecked(callback, format!("`{actor}` callback takes {} arguments, expected {}", params.len(), args.len()));
            return Some(*result);
        }
        for (arg, param) in args.iter().zip(&params) {
            match arg {
                Some(arg) => self.callback_type(callback, actor, "argument", arg, param, false),
                None if *param == Ty::Any => {}
                None => self.unchecked(callback, format!("`{actor}` callback argument has no static type; expected {}", param.name())),
            }
        }
        Some(*result)
    }

    /// The result type of a function-typed expression.
    fn result_of(&mut self, function: NodeId) -> Option<Ty> {
        match self.infer(function)? {
            Ty::Fn(_, result, _) => Some(*result),
            _ => None,
        }
    }

    /// `get` yields a list element, a map value or a record field, or fails with `missing`, so
    /// without a default its result is the element type; a default joins its own type.
    fn element(&mut self, operands: &[NodeId]) -> Option<Ty> {
        let element = match self.infer(operands[0])? {
            Ty::List(item) => {
                self.argument(operands[1], "argument 2 of `get` on a list", &Ty::Int);
                *item
            }
            Ty::Map(value, _) => *value,
            Ty::Record(mut fields) => {
                let Value::String(key) = self.scalar(operands[1])? else { return None };
                match fields.iter().position(|(name, _)| name == &key) {
                    Some(at) => fields.swap_remove(at).1.ty,
                    // A closed record never carries an undeclared field, so only the default remains.
                    None if operands.len() == 3 => return self.infer(operands[2]),
                    None => {
                        let names = fields.iter().map(|(name, _)| format!("`{name}`")).collect::<Vec<_>>().join(", ");
                        let has = if names.is_empty() { "no fields".into() } else { format!("only {names}") };
                        self.error(operands[1], format!("`get` of field `{key}` always fails with `missing`: the record has {has}; use a declared field or pass a default as argument 3"));
                        Ty::Never
                    }
                }
            }
            _ => return None,
        };
        match operands.get(2) {
            None => Some(element),
            Some(&default) => Some(Ty::Union(vec![element, self.infer(default)?])),
        }
    }

    /// The `keys` or `values` of a map or record, each a list of their element type.
    fn entries(&mut self, actor: &str, operand: NodeId) -> Option<Ty> {
        let element = match (actor, self.infer(operand)?) {
            ("keys", Ty::Map(_, keys)) => *keys,
            ("values", Ty::Map(value, _)) => *value,
            (_, Ty::Record(fields)) if fields.is_empty() => Ty::Never,
            ("keys", Ty::Record(fields)) => Ty::Enum(fields.into_iter().map(|(name, _)| s(&name)).collect()),
            ("values", Ty::Record(fields)) => Ty::Union(fields.into_iter().map(|(_, field)| field.ty).collect()),
            _ => return None,
        };
        Some(Ty::List(Box::new(element)))
    }

    fn record_set(&mut self, operands: &[NodeId]) -> Option<Ty> {
        let Value::String(key) = self.scalar(operands[1])? else { return None };
        let Ty::Record(mut fields) = self.infer(operands[0])? else { return None };
        let field = Field { ty: self.infer(operands[2]).unwrap_or(Ty::Any), required: true, default: None };
        if let Some((_, previous)) = fields.iter_mut().find(|(name, _)| name == &key) {
            *previous = field;
        } else {
            fields.push((key, field));
        }
        Some(Ty::Record(fields))
    }

    /// The registered prototype of a builtin: eagerly evaluated operands are checked against its
    /// parameter types like the arguments of a declared function, and the call has its declared
    /// result. Forms decide how their operands are evaluated, so only their result is used.
    fn prototype(&mut self, actor: &Descriptor, operands: &[NodeId]) -> Option<Ty> {
        let (params, result) = prototype(actor);
        if !matches!(actor.evaluation, Evaluation::Form(_)) {
            for (position, &operand) in operands.iter().enumerate() {
                // Outside forms a variadic parameter is always last and covers the remaining operands.
                let Some((expected, _)) = params.get(position).filter(|(_, variadic)| !variadic).or(params.last()) else { break };
                self.argument(operand, &format!("argument {} of `{}`", position + 1, actor.name), expected);
            }
        }
        (result != Ty::Any).then_some(result)
    }

    /// Iteration calls its callback only when an element exists. Collection
    /// annotations permit empty lists, so only literal nonempty inputs justify
    /// definite invocation errors; no contextual callback-body inference is used.
    fn collection(&mut self, actor: &str, callback: NodeId, input: NodeId) -> Option<Ty> {
        let list = Ty::List(Box::new(Ty::Any));
        let actual = self.expect(input, actor, &list);
        let Some(Ty::List(element)) = actual else {
            if actual.as_ref().is_none_or(|ty| ty.overlaps(&list)) {
                self.unchecked(input, format!("`{actor}` input has no known list element type"));
            }
            return None;
        };
        let nonempty = match self.graph.syntax(input) {
            Syntax::Sequence(items) if items.is_empty() => return Some(Ty::List(Box::new(Ty::Never))),
            Syntax::Sequence(_) => true,
            _ => false,
        };
        let signature = self.infer(callback);
        let Some(Ty::Fn(params, result, _)) = signature else {
            match signature {
                Some(ty) if !ty.overlaps(&Ty::Function) && nonempty =>
                    self.error(callback, format!("`{actor}` callback is {}, expected function", ty.name())),
                _ => self.unchecked(callback, format!("`{actor}` callback has no known callable signature")),
            }
            return if actor == "filter" { Some(Ty::List(element)) } else { None };
        };
        if params.len() != 1 {
            let message = format!("`{actor}` callback takes {} arguments, expected 1", params.len());
            if nonempty { self.error(callback, message); } else { self.unchecked(callback, message); }
        } else {
            self.callback_type(callback, actor, "argument", &element, &params[0], nonempty);
        }
        if actor == "filter" {
            self.callback_type(callback, actor, "result", &result, &Ty::Bool, nonempty);
            Some(Ty::List(element))
        } else {
            if actor == "map" && *result == Ty::Any {
                self.unchecked(callback, "`map` callback result has no more specific static type than any".into());
            }
            Some(Ty::List(result))
        }
    }

    fn callback_type(&mut self, at: NodeId, actor: &str, part: &str, actual: &Ty, expected: &Ty, nonempty: bool) {
        if actual.below(expected) { return; }
        let message = format!("`{actor}` callback {part} is {}, expected {}", actual.name(), expected.name());
        if nonempty && !actual.overlaps(expected) { self.error(at, message); }
        else { self.unchecked(at, message); }
    }

    /// An operand's type, reporting a definite mismatch with `expected` and noting a possible one.
    fn expect(&mut self, operand: NodeId, what: &str, expected: &Ty) -> Option<Ty> {
        let actual = self.infer(operand);
        match &actual {
            Some(actual) if !actual.overlaps(expected) => {
                self.error(operand, format!("`{what}` expects {}, got {}", expected.name(), actual.name()));
            }
            Some(actual) if !actual.below(expected) => {
                self.unchecked(operand, format!("`{what}` expects {}; this is {}", expected.name(), actual.name()));
            }
            None => self.unchecked(operand, format!("`{what}` expects {}; operand has no static type", expected.name())),
            _ => {}
        }
        actual
    }

    /// A call of a function the source declares, or of a parameter typed as a function.
    fn infer_user_call(&mut self, id: NodeId, items: &[NodeId]) -> Option<Ty> {
        let name = self.graph.identifier(items[0]).unwrap_or("the computed callee");
        let signature = self.callee(items[0]);
        self.apply(id, name, signature, &items[1..])
    }

    /// Check a call's arguments against its callee's signature. A callee without a known
    /// signature leaves its arguments unchecked, which is itself an obligation.
    fn apply(&mut self, id: NodeId, name: &str, signature: Option<Ty>, args: &[NodeId]) -> Option<Ty> {
        let Some(Ty::Fn(params, result, _)) = signature else {
            self.unchecked(id, format!("`{name}` has no known signature, so its arguments are not checked; \
                call a declared `fn` or annotate the parameter with a function type"));
            return None;
        };
        if params.len() != args.len() {
            self.error(id, format!("`{name}` takes {} argument{}, got {}", params.len(), if params.len() == 1 { "" } else { "s" }, args.len()));
            return Some(*result);
        }
        for (position, (&arg, expected)) in args.iter().zip(&params).enumerate() {
            self.argument(arg, &format!("argument {} of `{name}`", position + 1), expected);
        }
        Some(*result)
    }

    /// The type of a call head: a declared function, a parameter's annotation, or a computed head.
    fn callee(&mut self, head: NodeId) -> Option<Ty> {
        let Some(name) = self.graph.identifier(head) else { return self.infer(head) };
        match self.graph.lexical_base(head, name)? {
            (Site::Parameter(function, index), None) => self.parameter_type(function, index),
            (Site::Parameter(..), Some(_)) => None,
            (Site::Entry(_), _) => {
                let target = self.named_node(head, name)?;
                self.function_type_of(target)
            }
        }
    }

    fn argument(&mut self, arg: NodeId, what: &str, expected: &Ty) {
        if *expected == Ty::Any {
            return;
        }
        match self.infer(arg) {
            Some(actual) if !actual.overlaps(expected) => self.error(arg, format!("{what} is {}, expected {}", actual.name(), expected.name())),
            Some(actual) if !actual.below(expected) => self.unchecked(arg, format!("{what} may not be {}; it is {}", expected.name(), actual.name())),
            Some(_) => {}
            None => self.unchecked(arg, format!("{what} has no static type; expected {}", expected.name())),
        }
    }

    /// The signature a `fn` declares; unannotated parameters and results are `any`. Pure when the
    /// source proves no effect.
    fn function_type(&mut self, function: NodeId) -> Option<Ty> {
        let params = self.graph.parameters(function).ok()?;
        let mut remaining = MAX_TYPE_SHAPE_NODES - 1;
        let mut remaining_bytes = crate::model::MAX_VALUE_SIZE;
        let mut declared = Vec::new();
        for (_, annotation) in params {
            let ty = annotation.map_or(Some(Ty::Any), |a| self.annotation(a))?;
            let (nodes, bytes) = type_cost(&ty, remaining, remaining_bytes)?;
            remaining -= nodes;
            remaining_bytes -= bytes;
            declared.push(ty);
        }
        let result = match self.graph.call(function)?.get(3) {
            Some(&annotation) => self.annotation(annotation)?,
            // No declared result: the body's inferred type is a sound upper bound on the
            // runtime result (parameters without annotations stay unknown, hence `any`).
            None => self.graph.call(function)?.get(2).and_then(|&body| self.infer(body)).unwrap_or(Ty::Any),
        };
        type_cost(&result, remaining, remaining_bytes)?;
        let pure = self.graph.effects(function, &|_| None) == Effects::None;
        Some(Ty::Fn(declared, Box::new(result), pure))
    }
    fn function_type_of(&mut self, node: NodeId) -> Option<Ty> {
        if self.graph.form(node) == Some("fn") { self.function_type(node) } else { None }
    }

    /// Locate a returned record member through wrappers whose result is exactly
    /// their body. Do not guess origins through references or conditional paths.
    fn result_field(&self, mut node: NodeId, field: &str) -> Option<NodeId> {
        loop {
            match self.graph.syntax(node) {
                Syntax::Mapping(entries) => return entries.iter()
                    .find(|(name, _)| name == field).map(|(_, value)| *value),
                Syntax::Call(items) => node = match (self.graph.form(node), items.len()) {
                    (Some("let"), 3) => items[2],
                    (Some("type_time"), 2) => items[1],
                    _ => return None,
                },
                _ => return None,
            }
        }
    }

    /// Every declaration is inspected even when the function is never called.
    fn function(&mut self, function: NodeId) {
        if let Ok(parameters) = self.graph.parameters(function) {
            for (_, annotation) in parameters {
                if let Some(annotation) = annotation {
                    if self.annotation(annotation).is_none() {
                        self.unchecked_annotation(annotation, "the parameter annotation is outside the supported static type fragment");
                    }
                }
            }
        }
        let Some(items) = self.graph.call(function) else { return };
        let (Some(&body), Some(&annotation)) = (items.get(2), items.get(3)) else { return };
        let what = format!("the body of `{}`", self.graph.place(function));
        self.annotated_value(body, annotation, &what);
    }

    fn unchecked_annotation(&mut self, annotation: NodeId, message: &str) {
        if !self.invalid_annotations.contains(&annotation) && !self.exhausted.contains(&annotation) {
            self.unchecked(annotation, message.into());
        }
    }

    /// Value annotations and function results share one non-executing obligation.
    /// `expect` returns its original value; checking does not invent a converted value.
    fn annotated_value(&mut self, body: NodeId, annotation: NodeId, what: &str) -> Option<Ty> {
        let declared = self.annotation(annotation);
        let actual = self.infer(body);
        let Some(declared) = declared else {
            self.unchecked_annotation(annotation, "the annotation is outside the supported static type fragment, so its value is not checked against it");
            return actual;
        };
        match &actual {
            Some(actual) if !actual.overlaps(&declared) => {
                let field = actual.disjoint_field(&declared);
                let at = field.as_ref().and_then(|field| self.result_field(body, field)).unwrap_or(body);
                let field = field.map_or(String::new(), |name| format!(" at field `{name}`"));
                self.error(at, format!("{what} is {}, declared {}{field}", actual.name(), declared.name()));
            }
            Some(actual) if !actual.below(&declared) => self.unchecked(body, format!("{what} may not be {}; it is {}", declared.name(), actual.name())),
            Some(_) => {}
            None => self.unchecked(body, format!("{what} has no static type; declared {}", declared.name())),
        }
        actual
    }

    /// Code a `type_time` region can reach must be free of effects, or it fails when run.
    fn region(&mut self, region: NodeId) {
        match self.graph.region_effects(region) {
            Effects::None => {}
            Effects::Requests(at) => self.error(at, "`effect` is reachable from a `type_time` region, which rejects effects".into()),
            Effects::Unproven(at) => self.unchecked(at, "a `type_time` region reaches a call the analysis cannot see through, so its purity is not proved".into()),
        }
    }

    /// The type a literal annotation expression denotes.
    fn annotation(&mut self, id: NodeId) -> Option<Ty> {
        let value = self.type_value(id, 0)?;
        if Self::annotation_budget(&value).is_none() {
            self.exhaust(id, "the annotation exceeds the analysis shape budget, so it is not checked");
            return None;
        }
        self.parse_annotation(id, &value)
    }

    /// Descriptor DAGs share values, but `Ty::parse` expands their structure.
    /// Bound that expanded work before asking the authoritative parser.
    fn annotation_budget(value: &Value) -> Option<()> {
        let mut pending = vec![value];
        let mut remaining = MAX_TYPE_SHAPE_NODES;
        let mut remaining_bytes = crate::model::MAX_VALUE_SIZE;
        while let Some(value) = pending.pop() {
            remaining = remaining.checked_sub(1)?;
            match value {
                Value::Array(items) => {
                    if items.len() > remaining.saturating_sub(pending.len()) { return None; }
                    pending.extend(items.iter());
                }
                Value::Hash(entries) => {
                    if entries.len().checked_mul(2)? > remaining.saturating_sub(pending.len()) { return None; }
                    pending.extend(entries.iter().flat_map(|(key, value)| [key, value]));
                }
                Value::String(text) => remaining_bytes = remaining_bytes.checked_sub(text.len())?,
                _ => {}
            }
        }
        Some(())
    }

    fn parse_annotation(&mut self, id: NodeId, value: &Value) -> Option<Ty> {
        match Ty::parse(value) {
            Ok(ty) => {
                let mut pending = vec![&ty];
                let mut defaults = false;
                while let Some(part) = pending.pop() {
                    match part {
                        Ty::Record(fields) | Ty::Class(fields, ..) => {
                            defaults |= fields.iter().any(|(_, field)| field.default.is_some());
                            pending.extend(fields.iter().map(|(_, field)| &field.ty));
                        }
                        Ty::List(item) | Ty::Refine(item, _) | Ty::Rec(_, item) => pending.push(item),
                        Ty::Map(item, keys) => { pending.push(item); pending.push(keys); }
                        Ty::Union(members) | Ty::Intersection(members) | Ty::Tuple(members) => pending.extend(members),
                        Ty::Fn(params, result, _) => { pending.extend(params); pending.push(result); }
                        _ => {}
                    }
                }
                if defaults {
                    self.unchecked_annotation(id, "default values require runtime declaration validation; static checking only establishes their type shape");
                }
                Some(ty)
            }
            Err(why) => {
                if self.invalid_annotations.insert(id) {
                    self.error(id, format!("invalid type declaration: {why}"));
                }
                None
            }
        }
    }

    fn type_value(&mut self, id: NodeId, depth: usize) -> Option<Value> {
        if depth > MAX_TYPE_CONSTRUCTOR_DEPTH {
            self.exhaust(id, "the annotation nests deeper than the analysis constructor limit, so it is not checked");
            return None;
        }
        if let Some(value) = self.type_memo.get(&(id, depth)) {
            return value.clone();
        }
        let mut target = id;
        let mut aliases = HashSet::new();
        let value = loop {
            if !aliases.insert(target) {
                break None;
            }
            let name = match self.graph.syntax(target) {
                Syntax::Reference(name) => name,
                // Ordinary strings are type values, never implicit lexical references.
                Syntax::Scalar(Yaml::String(name)) => break Some(s(name)),
                Syntax::Scalar(_) => break self.scalar(target),
                _ => break self.type_constructor(target, depth),
            };
            match self.graph.lexical_site(target, name) {
                None if builtins::is_primitive(name) => break Some(s(name)),
                Some(Site::Entry(next)) => {
                    if let Some(value) = self.type_memo.get(&(next, depth)) {
                        break value.clone();
                    }
                    target = next;
                }
                _ => break None,
            }
        };
        for alias in aliases {
            self.type_memo.insert((alias, depth), value.clone());
        }
        value
    }

    fn type_constructor(&mut self, id: NodeId, depth: usize) -> Option<Value> {
        match self.graph.syntax(id) {
            Syntax::Mapping(_) | Syntax::Sequence(_) | Syntax::Literal(_) => self.data_value(id, depth),
            Syntax::Call(items) => {
                let args = &items[1..];
                let head = self.graph.identifier(items[0])?;
                if let Some(value) = structural(head, args.len(), |i| self.type_value(args[i], depth + 1)) {
                    return Some(value);
                }
                match (head, args.len()) {
                    ("record", count) if count % 2 == 0 => {
                        let mut fields = Hash::new();
                        for pair in args.chunks_exact(2) {
                            let name @ Value::String(_) = self.scalar(pair[0])? else { return None };
                            if fields.insert(name, self.type_value(pair[1], depth + 1)?).is_some() {
                                return None;
                            }
                        }
                        Some(describe("record", [("fields", Value::Hash(fields))]))
                    }
                    ("with_field", 3) => {
                        let Value::Hash(record) = self.type_value(args[0], depth + 1)? else { return None };
                        if record.get(&s("type")) != Some(&s("record")) {
                            return None;
                        }
                        let Value::Hash(mut fields) = record.get(&s("fields"))?.clone() else { return None };
                        let name @ Value::String(_) = self.scalar(args[1])? else { return None };
                        fields.insert(name, self.type_value(args[2], depth + 1)?);
                        Some(describe("record", [("fields", Value::Hash(fields))]))
                    }
                    ("default", 2) => Some(describe("default", [("of", self.type_value(args[0], depth + 1)?), ("default", self.data_value(args[1], depth + 1)?)])),
                    // A secret handle is a value, not a type; describing it lets the parser reject it as the runtime does.
                    ("secret", 1) => Some(describe("secret", [("ref", self.scalar(args[0])?)])),
                    ("rec", 2) => {
                        let name @ Value::String(_) = self.scalar(args[0])? else { return None };
                        Some(describe("rec", [("name", name), ("of", self.type_value(args[1], depth + 1)?)]))
                    }
                    ("var", 1) => Some(describe("var", [("name", self.scalar(args[0])?)])),
                    ("enum", 1..) => Some(describe("enum", [("values", Value::Array(args.iter().map(|&arg| self.scalar(arg)).collect::<Option<Vec<_>>>()?.into()))])),
                    ("literal", 1) => Some(describe("literal", [("value", self.scalar(args[0])?)])),
                    (kind @ ("function_of" | "pure_function_of"), 2) => {
                        let Syntax::Sequence(params) = self.graph.syntax(args[0]) else { return None };
                        let params = params.iter().map(|&param| self.type_value(param, depth + 1)).collect::<Option<Vec<_>>>()?;
                        Some(function_type(params, self.type_value(args[1], depth + 1)?, kind == "pure_function_of"))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Materialize only data expressions, after bounding the entire expansion.
    /// Inside `!literal`, executable-looking maps remain opaque ordinary data.
    fn data_value(&self, id: NodeId, depth: usize) -> Option<Value> {
        use crate::model::Kind;
        let mut pending = vec![(id, false, depth)];
        let mut nodes = MAX_TYPE_SHAPE_NODES;
        let mut bytes = crate::model::MAX_VALUE_SIZE;
        while let Some((node, quoted, depth)) = pending.pop() {
            nodes = nodes.checked_sub(1)?;
            if depth > MAX_TYPE_CONSTRUCTOR_DEPTH { return None; }
            if !quoted {
                match self.graph.syntax(node) {
                    Syntax::Literal(value) => { pending.push((value, true, depth)); continue; }
                    Syntax::Call(_) | Syntax::Reference(_) | Syntax::Invalid(_) => return None,
                    _ => {}
                }
            }
            match self.graph.kind(node) {
                Kind::Scalar { value: Yaml::String(text) } => bytes = bytes.checked_sub(text.len())?,
                Kind::Scalar { .. } => {}
                Kind::Seq(items) => {
                    if items.len() > nodes.saturating_sub(pending.len()) { return None; }
                    pending.extend(items.iter().map(|item| (*item, quoted, depth + 1)));
                }
                Kind::Map(fields) => {
                    nodes = nodes.checked_sub(fields.len())?;
                    if fields.len() > nodes.saturating_sub(pending.len()) { return None; }
                    for (name, value) in fields {
                        bytes = bytes.checked_sub(name.len())?;
                        pending.push((*value, quoted, depth + 1));
                    }
                }
            }
        }
        fn materialize(graph: &Graph, node: NodeId) -> Value {
            match graph.syntax(node) {
                Syntax::Literal(value) => graph.data(value),
                Syntax::Mapping(fields) => Value::Hash(fields.iter()
                    .map(|(name, value)| (s(name), materialize(graph, *value))).collect()),
                Syntax::Sequence(items) => Value::Array(items.iter().map(|node| materialize(graph, *node)).collect()),
                _ => graph.data(node), // prewalk proved this is a scalar
            }
        }
        Some(materialize(self.graph, id))
    }

    fn scalar(&self, id: NodeId) -> Option<Value> {
        match self.graph.syntax(id) {
            Syntax::Scalar(Yaml::Integer(i)) => Some(Value::Integer(*i)),
            Syntax::Scalar(Yaml::Real(text)) => text.parse().ok().map(Value::Float),
            Syntax::Scalar(Yaml::String(text)) => Some(s(text)),
            Syntax::Scalar(Yaml::Boolean(b)) => Some(Value::Boolean(*b)),
            Syntax::Scalar(Yaml::Null) => Some(Value::Null),
            _ => None,
        }
    }
}

/// The descriptor of a constructor whose arguments are all types, as std/type_descriptor.yaml
/// builds it; annotations and builtin prototypes share it and supply argument `i` their own way.
/// `None` when `head` is no such constructor at this arity, or an argument has no descriptor.
fn structural(head: &str, count: usize, mut arg: impl FnMut(usize) -> Option<Value>) -> Option<Value> {
    let mut all = || (0..count).map(&mut arg).collect::<Option<Vec<_>>>().map(|args| Value::Array(args.into()));
    Some(match (head, count) {
        ("list_of", 1) => describe("list", [("of", arg(0)?)]),
        ("map_of", 1) => describe("map", [("of", arg(0)?)]),
        ("map_of", 2) => describe("map", [("of", arg(0)?), ("keys", arg(1)?)]),
        ("optional", 1) => describe("optional", [("of", arg(0)?)]),
        ("union", 1..) => describe("union", [("of", all()?)]),
        ("intersection", 1..) => describe("intersection", [("of", all()?)]),
        ("tuple_of", _) => describe("tuple", [("of", all()?)]),
        _ => return None,
    })
}

/// A builtin's written `types` as checker types: each parameter, marked when variadic, then the
/// result. The notation becomes a type descriptor for the authoritative descriptor parser.
fn prototype(actor: &Descriptor) -> (Vec<(Ty, bool)>, Ty) {
    fn descriptor(written: &find::Ty) -> Value {
        match written {
            find::Ty::Name(name) if name == "number" => describe("union", [("of", Value::Array(vec![s("integer"), s("float")].into()))]),
            // Type descriptors are ordinary values of several shapes.
            find::Ty::Name(name) if name == "type" => s("any"),
            find::Ty::Name(name) => s(name),
            find::Ty::Any => s("any"),
            find::Ty::App(head, args) => structural(head, args.len(), |i| Some(descriptor(&args[i])))
                .unwrap_or_else(|| panic!("builtin type `{written}` has no type descriptor")),
            other => panic!("builtin type `{other}` has no type descriptor"),
        }
    }
    let read = |text: &str| find::Ty::parse(text).ok().and_then(|written| Ty::parse(&descriptor(&written)).ok())
        .unwrap_or_else(|| panic!("`{}` declares type `{text}`, which is not a type", actor.name));
    let (params, result) = actor.parameter_types();
    let params = params.into_iter().map(|param| match param.strip_suffix("...") {
        Some(param) => (read(param), true),
        None => (read(param), false),
    }).collect();
    (params, read(result))
}

/// Search evidence uses the checker's bounded annotation and inference rules.
pub(crate) fn evidence(graph: &Graph, modules: &Modules, function: NodeId) -> Yaml {
    let mut checker = Checker::new(graph, modules);
    let signature = checker.function_type(function);
    let rendered = signature.as_ref().map(|t| s(&t.name())).unwrap_or(Value::Null);
    let declared = signature.as_ref().and_then(search_type).unwrap_or(Value::Null);
    let inferred = graph.call(function).and_then(|c| c.get(2)).and_then(|&b| checker.infer(b)).and_then(|t| search_type(&t)).unwrap_or(Value::Null);
    Value::Hash([(s("declared"), declared), (s("signature"), rendered), (s("inferred_result"), inferred),
        (s("unresolved"), Value::Array(checker.findings.unchecked.iter().chain(checker.findings.errors.iter()).map(|e| e.to_value()).collect()))].into_iter().collect()).plain_yaml().unwrap()
}

/// Evidence for a checked expression uses the same bounded inference rules.
pub(super) fn expression_evidence(graph: &Graph, modules: &Modules, expression: NodeId) -> Yaml {
    let mut checker = Checker::new(graph, modules);
    let inferred = checker.infer(expression).and_then(|ty| search_type(&ty)).unwrap_or(Value::Null);
    Value::Hash([(s("inferred_result"), inferred),
        (s("unresolved"), Value::Array(checker.findings.unchecked.iter().chain(checker.findings.errors.iter()).map(|e| e.to_value()).collect()))].into_iter().collect()).plain_yaml().unwrap()
}

fn search_type(ty: &Ty) -> Option<Value> {
    Some(match ty {
        Ty::List(of) => describe("list", [("of", search_type(of)?)]),
        Ty::Map(of, keys) if **keys == Ty::Any => describe("map", [("of", search_type(of)?)]),
        Ty::Map(of, keys) => describe("map", [("of", search_type(of)?), ("keys", search_type(keys)?)]),
        Ty::Fn(params,result,pure) => describe("function", [("params",Value::Array(params.iter().map(search_type).collect::<Option<Vec<_>>>()?.into())),("result",search_type(result)?),("pure",Value::Boolean(*pure))]),
        Ty::Record(fields) => describe("record", [("fields",Value::Hash(fields.iter().map(|(n,f)|Some((s(n), if f.required { search_type(&f.ty)? } else if let Some(default)=&f.default { describe("default", [("of",search_type(&f.ty)?),("default",default.clone())]) } else { describe("optional", [("of",search_type(&f.ty)?)]) }))).collect::<Option<Hash>>()?))]),
        Ty::Union(members) => describe("union", [("of",Value::Array(members.iter().map(search_type).collect::<Option<Vec<_>>>()?.into()))]),
        Ty::Intersection(members) => describe("intersection", [("of",Value::Array(members.iter().map(search_type).collect::<Option<Vec<_>>>()?.into()))]),
        Ty::Tuple(items) => describe("tuple", [("of",Value::Array(items.iter().map(search_type).collect::<Option<Vec<_>>>()?.into()))]),
        Ty::Enum(values) => describe("enum", [("values",Value::Array(values.clone().into()))]),
        Ty::Rec(name, of) => describe("rec", [("name", s(name)), ("of", search_type(of)?)]),
        Ty::Var(name) => describe("var", [("name", s(name))]),
        Ty::Class(..) | Ty::Refine(..) | Ty::Promise(..) => return None,
        _ => s(&ty.name()),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_builtin_prototype_is_a_type() {
        for name in crate::builtins::names() {
            super::prototype(crate::builtins::descriptor(name).unwrap());
        }
    }
}
