//! The standard library: modules written in Helix, embedded in the binary and imported as `std:NAME`.

use crate::graph::syntax::{Syntax};
use crate::model::{Graph, ROOT};
use crate::model::NodeId;

/// `(name, source)` of every standard module.
/// Modules written in Helix are always core; `http` and `sqlite` are present only when the host
/// drivers behind their effects are built, so an omitted library is absent from `std:` rather
/// than importable and failing later.
const MODULES: &[(&str, &str)] = &[
    ("transform", include_str!("../../std/transform.yaml")),
    ("source", include_str!("../../std/source.yaml")),
    ("search", include_str!("../../std/search.yaml")),
    ("actor", include_str!("../../std/actor.yaml")),
    #[cfg(feature = "http")]
    ("http", include_str!("../../std/http.yaml")),
    ("facts", include_str!("../../std/facts.yaml")),
    ("nginx", include_str!("../../std/nginx.yaml")),
    ("linux", include_str!("../../std/linux.yaml")),
    ("helper", include_str!("../../std/helper.yaml")),
    ("ssh", include_str!("../../std/ssh.yaml")),
    #[cfg(feature = "sqlite")]
    ("sqlite", include_str!("../../std/sqlite.yaml")),
    ("convergence", include_str!("../../std/convergence.yaml")),
    ("type_descriptor", include_str!("../../std/type_descriptor.yaml")),
    ("command", include_str!("../../std/command.yaml")),
    ("provider", include_str!("../../std/provider.yaml")),
    ("orchestration", include_str!("../../std/orchestration.yaml")),
    ("inventory", include_str!("../../std/inventory.yaml")),
    ("fuzz", include_str!("../../std/fuzz.yaml")),
    ("validation", include_str!("../../std/validation.yaml")),
    ("dependency", include_str!("../../std/dependency.yaml")),
    ("text", include_str!("../../std/text.yaml")),
    ("diff", include_str!("../../std/diff.yaml")),
    ("json", include_str!("../../std/json.yaml")),
    ("csv", include_str!("../../std/csv.yaml")),
    ("set", include_str!("../../std/set.yaml")),
    ("stack", include_str!("../../std/stack.yaml")),
    ("queue", include_str!("../../std/queue.yaml")),
    ("yaml", include_str!("../../std/yaml.yaml")),
    ("math", include_str!("../../std/math.yaml")),
    ("list", include_str!("../../std/list.yaml")),
    ("group", include_str!("../../std/group.yaml")),
    ("map", include_str!("../../std/map.yaml")),
    ("types", include_str!("../../std/types.yaml")),
    ("proof", include_str!("../../std/proof.yaml")),
    ("test", include_str!("../../std/test.yaml")),
    ("machine", include_str!("../../std/machine.yaml")),
];

/// The source of the standard module `name`.
pub fn source(name: &str) -> Option<&'static str> {
    MODULES.iter().find(|(n, _)| *n == name).map(|&(_, src)| src)
}

/// Every standard module name, in documentation order.
pub fn names() -> impl Iterator<Item = &'static str> {
    MODULES.iter().map(|&(name, _)| name)
}

/// `(module, export names)` of every standard module, read once from the embedded sources.
/// Only diagnostics consult it.
pub(crate) fn exports() -> &'static [(&'static str, Vec<String>)] {
    static EXPORTS: std::sync::OnceLock<Vec<(&'static str, Vec<String>)>> = std::sync::OnceLock::new();
    EXPORTS.get_or_init(|| {
        MODULES
            .iter()
            .map(|&(name, src)| {
                let keys = Graph::parse(src).map_or_else(|_| Vec::new(), |graph| exported(&graph).into_iter().map(|(key, _)| key).collect());
                (name, keys)
            })
            .collect()
    })
}

/// A module's statically visible exports with their definitions: a root map's entries, or the
/// literal keys of a root `let` whose body is a `dict`, each resolved to the binding it names.
/// Any other root computes its exports, so none are known without evaluation.
pub(crate) fn exported(graph: &Graph) -> Vec<(String, NodeId)> {
    match graph.syntax(ROOT) {
        Syntax::Mapping(entries) => entries.to_vec(),
        Syntax::Call([_, bindings, body]) if graph.form(ROOT) == Some("let") && graph.form(*body) == Some("dict") => {
            let bindings = match graph.syntax(*bindings) {
                Syntax::Mapping(bindings) => bindings,
                _ => &[],
            };
            let fields = graph.call(*body).map_or(&[][..], |items| &items[1..]);
            fields
                .chunks(2)
                .filter_map(|pair| {
                    let (key, value) = (graph.identifier(pair[0])?, *pair.get(1)?);
                    let definition = match graph.syntax(value) {
                        Syntax::Reference(name) => bindings.iter().find(|(binding, _)| binding == name).map_or(value, |(_, id)| *id),
                        _ => value,
                    };
                    Some((key.to_string(), definition))
                })
                .collect()
        }
        _ => Vec::new(),
    }
}
