//! Non-executing source tools. These passes never construct an evaluator. Plain checking links
//! imports through the same linker execution uses, which reads module files but runs nothing.
use crate::model::{Graph, Kind, ROOT};
use crate::model::Modules;
use crate::graph::reflect::check;
use std::path::Path;
use yaml_rust2::Yaml;

/// The schema covers YAML's data shape; expression semantics belong to the checker.
pub fn schema() -> &'static str {
    include_str!("helix.schema.json")
}

fn object(entries: impl IntoIterator<Item = (&'static str, Yaml)>) -> Yaml {
    Yaml::Hash(
        entries
            .into_iter()
            .map(|(key, value)| (Yaml::String(key.into()), value))
            .collect(),
    )
}

/// Definite failures, as the LSP reports them. The editor opens no workspace files, so imports
/// stay unlinked and calls into them unchecked.
pub(super) fn diagnostics(source: &str) -> Vec<Yaml> {
    analyze(source, None).0
}

/// Definite failures, then obligations the static fragment could not settle. With `link`, imports
/// resolve relative to its file, or the working directory as `run` resolves standard input. A
/// failed link is itself a diagnostic; checking continues with nothing linked, as search does.
fn analyze(source: &str, link: Option<Option<&Path>>) -> (Vec<Yaml>, Vec<Yaml>) {
    let mut graph = match Graph::parse(source) {
        Ok(graph) => graph,
        Err(error) => return (vec![error.to_value().plain_yaml().unwrap()], Vec::new()),
    };
    let mut errors = Vec::new();
    let modules = match link.map(|file| crate::link::link(&mut graph, file, None)) {
        Some(Ok(modules)) => modules,
        Some(Err(error)) => {
            errors.push(error.to_value().plain_yaml().unwrap());
            Modules::default()
        }
        None => Modules::default(),
    };
    let mut pending = vec![ROOT];
    while let Some(id) = pending.pop() {
        match graph.syntax(id) {
            crate::graph::syntax::Syntax::Call(items) => {
                let actor = graph.form(id);
                if let Some(name) = actor
                    && crate::builtins::arity(name).is_none() && graph.lexical_base(id, name).is_none() {
                        errors.push(graph.unbound(items[0], name, true)
                            .to_value().plain_yaml().unwrap());
                    }
                if let Some((message, hint)) =
                    actor.and_then(crate::builtins::descriptor).and_then(|found| found.misfit(items.len() - 1))
                {
                    errors.push(graph.error(id, "arity", message).with_hint(Some(hint)).to_value().plain_yaml().unwrap());
                }
                // Parameter declarations are syntax, not calls. Annotations and the body
                // are still inspected, including bodies that will never be invoked.
                if actor == Some("fn") && graph.lexical_site(id, "fn").is_none() {
                    pending.extend(items.iter().skip(2).rev().copied());
                    if let Some(params) = items.get(1)
                        && let Kind::Seq(params) = graph.kind(*params) {
                            for param in params.iter().rev() {
                                if let Kind::Seq(pair) = graph.kind(*param)
                                    && let Some(annotation) = pair.get(1) {
                                        pending.push(*annotation);
                                    }
                            }
                        }
                } else {
                    pending.extend(items.iter().rev().copied());
                }
            }
            crate::graph::syntax::Syntax::Mapping(entries) => {
                pending.extend(entries.iter().rev().map(|(_, id)| *id))
            }
            crate::graph::syntax::Syntax::Sequence(items) => pending.extend(items.iter().rev()),
            crate::graph::syntax::Syntax::Reference(name)
                if !crate::builtins::typing::is_primitive(name) && graph.lexical_base(id, name).is_none() =>
            {
                errors.push(graph.unbound(id, name, false)
                    .to_value().plain_yaml().unwrap());
            }
            crate::graph::syntax::Syntax::Invalid(message) => errors.push(
                graph
                    .error(id, "syntax", message.into())
                    .to_value()
                    .plain_yaml()
                    .unwrap(),
            ),
            _ => {}
        }
    }
    let found = check::check(&graph, &modules);
    let yaml = |list: Vec<crate::model::HelixError>| list.into_iter().map(|e| e.to_value().plain_yaml().unwrap());
    errors.extend(yaml(found.errors));
    (errors, yaml(found.unchecked).collect())
}

/// Collect source-local syntax, arity, missing-name and bounded type diagnostics.
/// No expression is run; dynamic member lookup and unsupported types remain unresolved.
/// `complete` also rejects every listed `unchecked` or `exhausted` obligation as `incomplete`;
/// expressions that create no obligation stay invisible to it.
pub fn check(source: &str, file: Option<&Path>, complete: bool) -> (String, bool) {
    let (errors, unchecked) = analyze(source, Some(file));
    let warnings = literal_warnings(source);
    let status = if !errors.is_empty() {
        "error"
    } else if complete && !unchecked.is_empty() {
        "incomplete"
    } else {
        "ok"
    };
    let report = object([
        ("version", Yaml::Integer(1)),
        ("mode", Yaml::String(if complete { "static-complete" } else { "static" }.into())),
        ("status", Yaml::String(status.into())),
        ("diagnostics", Yaml::Array(errors)),
        ("warnings", Yaml::Array(warnings)),
        ("unchecked", Yaml::Array(unchecked)),
    ]);
    (crate::emit::document(&report), status == "ok")
}

/// Fail closed on a deliberately small, source-local scalar function fragment.
/// This is a type-compatibility analysis conditional on successful evaluation;
/// it does not establish termination, absence of arithmetic faults, or a theorem
/// about the implementation of the evaluator.
pub fn strict(source: &str, selected: Option<&str>) -> (String, bool) {
    use crate::graph::{Site};
    use crate::graph::syntax::{Syntax};
    use crate::model::{NodeId};
    use std::collections::HashSet;
    let mut errors = Vec::new();
    let mut unchecked = Vec::new();
    let mut functions = Vec::<(String, NodeId)>::new();
    let mut contracts = Vec::<Yaml>::new();
    let mut calls = Vec::<(NodeId, String, String)>::new();
    let mut call_evidence = Vec::<Yaml>::new();
    match Graph::parse(source) {
        Err(error) => errors.push(error.to_value().plain_yaml().unwrap()),
        Ok(graph) => {
            let unsupported = |at, message: &str| graph.error(at, "unchecked", message.into()).to_value().plain_yaml().unwrap();
            let scalar_type = |id| matches!(graph.syntax(id), Syntax::Reference(name)
                if matches!(name, "integer" | "float" | "boolean") && graph.lexical_site(id, name).is_none());
            let selected_node = match selected {
                None => Some(("<root>".to_owned(), ROOT)),
                Some(name) => match graph.syntax(ROOT) {
                    Syntax::Mapping(entries) => entries.iter().find(|(key, _)| key == name).map(|(key, node)| (key.clone(), *node)),
                    _ => None,
                },
            };
            if let Some(function) = selected_node {
                let mut pending_functions = vec![function];
                let mut seen = HashSet::new();
                while let Some((name, function)) = pending_functions.pop() {
                    if !seen.insert(function) { continue; }
                    functions.push((name, function));
                    if graph.form(function) != Some("fn") || graph.lexical_site(function, "fn").is_some() || graph.call(function).is_none_or(|items| items.len() != 4) {
                        unchecked.push(unsupported(function, "strict analysis requires an explicitly annotated scalar function"));
                        continue;
                    }
                    let Ok(params) = graph.parameters(function) else {
                        unchecked.push(unsupported(function, "malformed function parameters"));
                        continue;
                    };
                    let mut names = HashSet::new();
                    for (name, annotation) in params {
                        if !names.insert(name.clone()) || crate::builtins::descriptor(&name).is_some() || annotation.is_none_or(|id| !scalar_type(id)) {
                            unchecked.push(unsupported(function, "strict analysis requires distinct scalar parameters and unshadowed builtin names"));
                        }
                    }
                    let items = graph.call(function).unwrap();
                    if !scalar_type(items[3]) {
                        unchecked.push(unsupported(items[3], "strict analysis supports unshadowed integer, float and boolean result annotations"));
                    }
                    let mut pending = vec![items[2]];
                    while let Some(id) = pending.pop() {
                        match graph.syntax(id) {
                            Syntax::Scalar(Yaml::Integer(_) | Yaml::Real(_) | Yaml::Boolean(_)) => {},
                            Syntax::Reference(name) => match graph.lexical_site(id, name) {
                                Some(Site::Parameter(owner, _)) if owner == function => {},
                                Some(Site::Entry(target)) if graph.parent(target) == Some(ROOT)
                                    && matches!(graph.syntax(target), Syntax::Scalar(Yaml::Integer(_) | Yaml::Real(_) | Yaml::Boolean(_))) => {},
                                _ => unchecked.push(unsupported(id, "reference is outside the strict scalar function fragment")),
                            },
                            Syntax::Call(parts) => {
                                let Some(actor) = graph.form(id) else {
                                    unchecked.push(unsupported(id, "computed calls are outside the strict scalar function fragment"));
                                    continue;
                                };
                                let builtin = matches!(actor, "add" | "sub" | "mul" | "div" | "mod" | "neg" | "lt" | "le" | "gt" | "ge" | "eq" | "ne" | "not" | "and" | "or" | "if")
                                    && graph.lexical_site(id, actor).is_none();
                                if builtin {
                                    let (min, max) = crate::builtins::arity(actor).unwrap();
                                    let count = parts.len() - 1;
                                    if count < min || max.is_some_and(|max| count > max) {
                                        unchecked.push(unsupported(id, "builtin call has invalid arity"));
                                    }
                                } else if let Some(Site::Entry(target)) = graph.lexical_site(id, actor) {
                                    if crate::builtins::descriptor(actor).is_some() {
                                        unchecked.push(unsupported(id, "strict analysis does not permit shadowing builtin calls"));
                                    } else if graph.parent(target) == Some(ROOT) {
                                        pending_functions.push((actor.to_owned(), target));
                                    } else {
                                        unchecked.push(unsupported(id, "call target is outside the selected module"));
                                    }
                                } else {
                                    unchecked.push(unsupported(id, "call target is outside the strict scalar function fragment"));
                                }
                                calls.push((id, functions.last().unwrap().0.clone(), actor.to_owned()));
                                pending.extend(parts.iter().skip(1).rev().copied());
                            }
                            _ => unchecked.push(unsupported(id, "expression is outside the strict scalar function fragment")),
                        }
                    }
                }
                let roots: Vec<_> = functions.iter().map(|(_, node)| *node).collect();
                let findings = check::check_roots(&graph, &Modules::default(), &roots);
                errors.extend(findings.errors.into_iter().map(|e| e.to_value().plain_yaml().unwrap()));
                unchecked.extend(findings.unchecked.into_iter().map(|e| e.to_value().plain_yaml().unwrap()));
                if errors.is_empty() && unchecked.is_empty() {
                    functions.sort_by(|a, b| a.0.cmp(&b.0));
                    contracts = functions.iter().map(|(name, node)| object([
                        ("function", Yaml::String(name.clone())),
                        ("evidence", check::evidence(&graph, &Modules::default(), *node)),
                    ])).collect();
                    calls.sort_by_key(|(node, _, _)| *node);
                    call_evidence = calls.iter().map(|(node, owner, actor)| {
                        let span = graph.span(*node);
                        object([
                            ("function", Yaml::String(owner.clone())),
                            ("call", Yaml::String(actor.clone())),
                            ("line", Yaml::Integer(span.line as i64)),
                            ("column", Yaml::Integer(span.col as i64)),
                            ("evidence", check::expression_evidence(&graph, &Modules::default(), *node)),
                        ])
                    }).collect();
                }
            } else {
                unchecked.push(unsupported(ROOT, "selected function was not found in the root module"));
            }
        }
    }
    functions.sort_by(|a, b| a.0.cmp(&b.0));
    let valid = errors.is_empty() && unchecked.is_empty();
    // The same status vocabulary as `check --complete`: definite errors outrank open obligations.
    let status = if !errors.is_empty() { "error" } else if valid { "ok" } else { "incomplete" };
    let report = object([
        ("version", Yaml::Integer(1)),
        ("mode", Yaml::String("strict-scalar".into())),
        ("status", Yaml::String(status.into())),
        ("claim", Yaml::String("source-local scalar annotation compatibility conditional on successful evaluation".into())),
        ("functions", Yaml::Array(if valid { functions.into_iter().map(|(name, _)| Yaml::String(name)).collect() } else { Vec::new() })),
        ("contracts", Yaml::Array(contracts)),
        ("calls", Yaml::Array(call_evidence)),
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
            crate::graph::syntax::Syntax::Literal(value) if !literal => pending.push((value, true)),
            crate::graph::syntax::Syntax::Call(_) | crate::graph::syntax::Syntax::Reference(_) if literal => {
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
