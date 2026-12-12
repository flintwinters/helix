//! What a saved machine needs from its environment to continue: a read-only report over an
//! executable snapshot. It reuses the snapshot's embedded programs and the machine's promise
//! permissions; there is no separate dependency inventory.
//!
//! Derivation: an effect can only be requested by a written `effect` or `http_serve` call (call
//! heads are fixed, builtins are not values, and `source_parse` yields data), so scanning every
//! embedded linked program over-approximates what the machine can still request. Code that
//! already ran is included: the bound is sound, not tight. Promises narrow it and are enforced
//! by admission, restoration and every transition; the report never trusts declarations alone.
use crate::model::Program;
use crate::Vm;
use std::collections::BTreeMap;
use std::process::ExitCode;
use std::sync::Arc;
use yaml_rust2::Yaml;

/// Example sites listed per operation; `sites` always gives the full count.
const SHOWN_SITES: usize = 5;

/// Requested through a granted executable whose ambient access a grant cannot enumerate
/// (HOST.md: an executable grant authorizes that executable's subprocesses and reads).
const OPEN: &[&str] = &["command", "ssh_command"];
/// Bound operations served outside the standard host libraries.
const COORDINATED: &[&str] = &["http_serve", "peer_send", "peer_receive"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Class { Closed, Bound, Open }
impl Class {
    fn name(self) -> &'static str {
        match self { Self::Closed => "closed", Self::Bound => "bound", Self::Open => "open" }
    }
}

/// `None` is an operation the source computes, which may be any operation.
fn boundary(operation: Option<&str>) -> Class {
    match operation {
        Some(op) if OPEN.contains(&op) => Class::Open,
        Some(op) if COORDINATED.contains(&op) || crate::Libraries::default().operations().any(|known| known == op) => Class::Bound,
        // A computed name, or an operation without a standard contract (an embedder's library).
        _ => Class::Open,
    }
}

/// Every effect request site in the embedded programs: (operation if written, `file:line:col`).
fn sites(programs: &[Arc<Program>]) -> Vec<(Option<String>, String)> {
    let mut found = Vec::new();
    for program in programs {
        let graph = &program.graph;
        for id in 0..graph.nodes.len() {
            let operation = match graph.builtin_call(id).map(|actor| actor.name) {
                Some("effect") => graph.call(id).and_then(|items| items.get(1)).and_then(|&op| graph.identifier(op)).map(str::to_owned),
                Some("http_serve") => Some("http_serve".into()),
                _ => continue,
            };
            found.push((operation, graph.place(id)));
        }
    }
    found.sort();
    found.dedup();
    found
}

fn class_of<'a>(operations: impl IntoIterator<Item = Option<&'a str>>) -> Class {
    operations.into_iter().map(boundary).max().unwrap_or(Class::Closed)
}

fn s(text: &str) -> Yaml { Yaml::String(text.into()) }
fn map(fields: Vec<(&str, Yaml)>) -> Yaml {
    Yaml::Hash(fields.into_iter().map(|(k, v)| (s(k), v)).collect())
}

pub(crate) fn report(vm: &Vm, programs: &[Arc<Program>]) -> Yaml {
    let permitted = vm.permitted_effects();
    let mut reachable: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let pending = vm.pending_effect();
    let written = sites(programs).into_iter()
        .chain(pending.map(|request| (Some(request.operation.clone()), "pending".into())));
    for (operation, place) in written {
        match (&operation, &permitted) {
            (Some(op), Some(allowed)) if !allowed.contains(op) => *refused.entry(op.clone()).or_default() += 1,
            // A computed name can only reach the operations the promises permit.
            (None, Some(allowed)) => allowed.iter().for_each(|op| reachable.entry(Some(op.clone())).or_default().push(place.clone())),
            _ => reachable.entry(operation).or_default().push(place),
        }
    }
    let class = class_of(reachable.keys().map(Option::as_deref));
    // The promises alone guarantee the class when it would hold whatever the scan missed.
    let enforced = permitted.as_ref().is_some_and(|allowed| class_of(allowed.iter().map(|op| Some(op.as_str()))) <= class);
    let operations = reachable.into_iter().map(|(operation, places)| {
        let class = boundary(operation.as_deref());
        map(vec![
            ("operation", operation.as_deref().map_or(Yaml::Null, s)),
            ("boundary", s(class.name())),
            ("sites", Yaml::Integer(places.len() as i64)),
            ("at", Yaml::Array(places.iter().take(SHOWN_SITES).map(|p| s(p)).collect())),
        ])
    }).collect();
    let completed = vm.state()["effects"].as_vec().map_or(0, Vec::len);
    let note = match (class, enforced) {
        (Class::Closed, true) => "promises forbid every effect; restore needs no grants",
        (Class::Closed, false) => "no effect site is embedded; attach a promise (snapshot --effects '') to enforce it",
        (Class::Bound, true) => "destination must bind each operation with fresh grants; promises forbid all others",
        (Class::Bound, false) => "destination must bind each operation with fresh grants; restrict with snapshot --effects to enforce it",
        (Class::Open, _) => "open operations can discover dependencies no grant enumerates; portability is not established",
    };
    map(vec![
        ("format", s("helix.dependencies.v1")),
        ("class", s(class.name())),
        ("enforced", Yaml::Boolean(enforced)),
        ("status", s(vm.status().as_str())),
        ("captured", map(vec![
            ("programs", Yaml::Integer(programs.len() as i64)),
            ("completed_effects", Yaml::Integer(completed as i64)),
        ])),
        ("permitted", permitted.map_or(Yaml::Null, |ops| Yaml::Array(ops.iter().map(|op| s(op)).collect()))),
        ("pending_effect", pending.map_or(Yaml::Null, |request| map(vec![
            ("id", Yaml::Integer(request.id as i64)),
            ("operation", s(&request.operation)),
            ("payload", request.payload.clone()),
        ]))),
        ("operations", Yaml::Array(operations)),
        ("refused", Yaml::Hash(refused.into_iter().map(|(op, count)| (s(&op), Yaml::Integer(count as i64))).collect())),
        ("note", s(note)),
    ])
}

/// The promise `--effects OPS` attaches: only these comma-separated operations ('' forbids all).
pub(crate) fn promise(operations: &str) -> Yaml {
    let operations = operations.split(',').filter(|op| !op.is_empty()).map(s).collect();
    map(vec![("type", s("promise")), ("name", s("dependencies")),
        ("requires", Yaml::Array(vec![map(vec![("effects", Yaml::Array(operations))])]))])
}

/// Accepts an executable snapshot or a durable effect journal (whose metadata is validated).
pub fn command(path: &str) -> ExitCode {
    use crate::vm::effects::durable::{Checkpoint, MAX_BYTES};
    // Journals are JSON naming their format; anything else is read as a snapshot.
    let result = crate::tooling::stream::read_bounded(path, MAX_BYTES.max(crate::snapshot::MAX_BYTES as u64))
        .and_then(|text| match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(doc) if doc["format"] == "helix-effects" => Checkpoint::parse(&text).map(|(tree, ..)| tree),
            _ => crate::snapshot::parse(&text),
        })
        .and_then(Vm::restore_with_programs);
    match result {
        Ok((vm, programs)) => {
            print!("{}", crate::emit::document(&report(&vm, &programs)));
            ExitCode::SUCCESS
        }
        Err(message) => super::recovery::error("dependencies", &message),
    }
}
