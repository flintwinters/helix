//! Non-executing source tools. These passes never link files or construct an evaluator.
use super::body;
use crate::graph::{Graph, Kind, ROOT};
use yaml_rust2::Yaml;

/// The schema covers YAML's data shape; expression semantics belong to the checker.
pub fn schema() -> &'static str {
    include_str!("../../../editor/helix.schema.json")
}

fn object(entries: impl IntoIterator<Item = (&'static str, Yaml)>) -> Yaml {
    Yaml::Hash(
        entries
            .into_iter()
            .map(|(key, value)| (Yaml::String(key.into()), value))
            .collect(),
    )
}

/// Definite failures, as the LSP reports them.
pub(super) fn diagnostics(source: &str) -> Vec<Yaml> {
    analyze(source).0
}

/// Definite failures, then obligations the static fragment could not settle.
fn analyze(source: &str) -> (Vec<Yaml>, Vec<Yaml>) {
    let graph = match Graph::parse(source) {
        Ok(graph) => graph,
        Err(error) => return (vec![error.to_value().plain_yaml().unwrap()], Vec::new()),
    };
    let mut errors = Vec::new();
    let mut pending = vec![ROOT];
    while let Some(id) = pending.pop() {
        match graph.syntax(id) {
            crate::graph::Syntax::Call(items) => {
                let actor = graph.form(id);
                if let Some(name) = actor {
                    if crate::builtins::arity(name).is_none() && graph.lexical_base(id, name).is_none() {
                        errors.push(graph.unbound(items[0], name, true)
                            .to_value().plain_yaml().unwrap());
                    }
                }
                if let Some((message, hint)) =
                    actor.and_then(crate::builtins::descriptor).and_then(|found| found.misfit(items.len() - 1))
                {
                    errors.push(graph.error(id, "arity", message).with_hint(Some(hint)).to_value().plain_yaml().unwrap());
                }
                // Parameter declarations are syntax, not calls. Annotations and the body
                // are still inspected, including bodies that will never be invoked.
                if actor == Some("fn") {
                    pending.extend(items.iter().skip(2).rev().copied());
                    if let Some(params) = items.get(1) {
                        if let Kind::Seq(params) = graph.kind(*params) {
                            for param in params.iter().rev() {
                                if let Kind::Seq(pair) = graph.kind(*param) {
                                    if let Some(annotation) = pair.get(1) {
                                        pending.push(*annotation);
                                    }
                                }
                            }
                        }
                    }
                } else {
                    pending.extend(items.iter().rev().copied());
                }
            }
            crate::graph::Syntax::Mapping(entries) => {
                pending.extend(entries.iter().rev().map(|(_, id)| *id))
            }
            crate::graph::Syntax::Sequence(items) => pending.extend(items.iter().rev()),
            crate::graph::Syntax::Reference(name)
                if !crate::builtins::is_primitive(name) && graph.lexical_base(id, name).is_none() =>
            {
                errors.push(graph.unbound(id, name, false)
                    .to_value().plain_yaml().unwrap());
            }
            crate::graph::Syntax::Invalid(message) => errors.push(
                graph
                    .error(id, "syntax", message.into())
                    .to_value()
                    .plain_yaml()
                    .unwrap(),
            ),
            _ => {}
        }
    }
    let found = body::check(&graph);
    let yaml = |list: Vec<crate::model::HelixError>| list.into_iter().map(|e| e.to_value().plain_yaml().unwrap());
    errors.extend(yaml(found.errors));
    (errors, yaml(found.unchecked).collect())
}

/// Collect source-local syntax, arity, missing-name and bounded type diagnostics.
/// No expression is run; dynamic member lookup and unsupported types remain unresolved.
pub fn check(source: &str) -> (String, bool) {
    let (errors, unchecked) = analyze(source);
    let warnings = literal_warnings(source);
    let valid = errors.is_empty();
    let report = object([
        ("version", Yaml::Integer(1)),
        ("mode", Yaml::String("static".into())),
        (
            "status",
            Yaml::String(if valid { "ok" } else { "error" }.into()),
        ),
        ("diagnostics", Yaml::Array(errors)),
        ("warnings", Yaml::Array(warnings)),
        ("unchecked", Yaml::Array(unchecked)),
    ]);
    (crate::emit::document(&report), valid)
}

/// Fail closed on a deliberately small, source-local scalar function fragment.
/// This is a type-compatibility analysis conditional on successful evaluation;
/// it does not establish termination, absence of arithmetic faults, or a theorem
/// about the implementation of the evaluator.
pub fn strict(source: &str) -> (String, bool) {
    use crate::graph::{Site, Syntax};
    let (mut errors, mut unchecked) = analyze(source);
    if let Ok(graph) = Graph::parse(source) {
        let unsupported = |at, message: &str| graph.error(at, "unchecked", message.into()).to_value().plain_yaml().unwrap();
        let scalar_type = |id| matches!(graph.syntax(id), Syntax::Reference(name) if matches!(name, "integer" | "float" | "boolean"));
        if graph.form(ROOT) != Some("fn") || graph.call(ROOT).is_none_or(|items| items.len() != 4) {
            unchecked.push(unsupported(ROOT, "strict analysis requires a single function with an explicit scalar result annotation"));
        } else if let Ok(params) = graph.parameters(ROOT) {
            for (name, annotation) in params {
                if crate::builtins::descriptor(&name).is_some() || annotation.is_none_or(|id| !scalar_type(id)) {
                    unchecked.push(unsupported(ROOT, "strict analysis requires scalar parameter annotations and unshadowed builtin names"));
                }
            }
            let items = graph.call(ROOT).unwrap();
            if !scalar_type(items[3]) {
                unchecked.push(unsupported(items[3], "strict analysis supports integer, float and boolean result annotations"));
            }
            let mut pending = vec![items[2]];
            while let Some(id) = pending.pop() {
                match graph.syntax(id) {
                    Syntax::Scalar(Yaml::Integer(_) | Yaml::Real(_) | Yaml::Boolean(_)) => {},
                    Syntax::Reference(name) if matches!(graph.lexical_site(id, name), Some(Site::Parameter(function, _)) if function == ROOT) => {},
                    Syntax::Call(parts) if matches!(graph.form(id), Some("add" | "sub" | "mul" | "div" | "mod" | "neg" | "lt" | "le" | "gt" | "ge" | "eq" | "ne" | "not" | "and" | "or" | "if")) => {
                        pending.extend(parts.iter().skip(1).rev().copied());
                    }
                    _ => unchecked.push(unsupported(id, "expression is outside the strict scalar function fragment")),
                }
            }
        } else {
            errors.push(unsupported(ROOT, "malformed function parameters"));
        }
    }
    let valid = errors.is_empty() && unchecked.is_empty();
    let report = object([
        ("version", Yaml::Integer(1)),
        ("mode", Yaml::String("strict-scalar".into())),
        ("status", Yaml::String(if valid { "ok" } else { "incomplete" }.into())),
        ("claim", Yaml::String("source-local scalar annotation compatibility conditional on successful evaluation".into())),
        ("diagnostics", Yaml::Array(errors)),
        ("unchecked", Yaml::Array(unchecked)),
    ]);
    (crate::emit::document(&report), valid)
}

/// Literal contents are data even when their shape resembles executable syntax.
fn literal_warnings(source: &str) -> Vec<Yaml> {
    let Ok(graph) = Graph::parse(source) else { return Vec::new() };
    let mut pending = vec![(ROOT, false)];
    let mut warnings = Vec::new();
    while let Some((id, literal)) = pending.pop() {
        match graph.syntax(id) {
            crate::graph::Syntax::Literal(value) if !literal => pending.push((value, true)),
            crate::graph::Syntax::Call(_) | crate::graph::Syntax::Reference(_) if literal => {
                warnings.push(graph.error(id, "literal-data", "Executable-looking form inside !literal is data and will not execute".into()).to_value().plain_yaml().unwrap());
            }
            _ => match graph.kind(id) {
                Kind::Map(entries) => pending.extend(entries.iter().rev().map(|(_, child)| (*child, literal))),
                Kind::Seq(items) => pending.extend(items.iter().rev().map(|child| (*child, literal))),
                _ => {}
            }
        }
    }
    warnings
}

/// Reuse the source emitter and refuse any output that changes the parsed program.
/// Comments are re-attached by structural path; scalar presentation is normalized and
/// lexical quoting remains semantic.
pub fn format(source: &str) -> Result<String, String> {
    let graph = Graph::parse(source)
        .map_err(|error| crate::emit::document(&error.to_value().plain_yaml().unwrap()))?;
    let formatted = crate::emit::source(&graph);
    let reparsed = Graph::parse(&formatted)
        .map_err(|_| "source cannot be represented by the canonical formatter\n".to_owned())?;
    if !graph.same_code(ROOT, &reparsed, ROOT) {
        return Err("canonical formatting would change source semantics\n".into());
    }
    let commented = super::comments::retain(source, &formatted);
    match Graph::parse(&commented) {
        Ok(with_comments) if graph.same_code(ROOT, &with_comments, ROOT) => Ok(commented),
        _ => Err("comment retention would change source semantics\n".into()),
    }
}
