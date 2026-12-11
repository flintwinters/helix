//! Memoized facts that are pure functions of the immutable source graph.
//!
//! The YAML graph stays the only authority: every entry is computed by the same graph
//! functions a non-caching reader would call (`lexical_site`, `parameters`, ...), at most
//! once per node, and is dropped whenever the graph is mutated. Nothing here is
//! serialized, inspected or compared, so deleting the cache changes no behavior.
use super::scope::Site;
use super::syntax::Class;
use super::{Graph, Kind, NodeId};
use crate::builtins::{self, Descriptor};
use crate::model::HelixError;
use crate::value::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

pub(crate) type Parameters = Vec<(String, Option<NodeId>)>;

/// Lexical declarations a name written at one node resolves to. A name is a function of
/// its node (a reference's text, or a call's actor), so the cache records the name it was
/// computed for and a lookup with any other name bypasses it.
#[derive(Clone)]
pub(crate) struct Sites {
    name: String,
    pub(crate) exact: Option<Site>,
    /// The declaration of the root of a dotted name.
    pub(crate) root: Option<Site>,
}

pub(crate) struct Tables {
    /// Filled eagerly: classifying is one cheap pass, and every evaluation step reads it.
    classes: Vec<Class>,
    /// The builtin a call node names, if its head is a builtin identifier.
    builtins: Vec<OnceLock<Option<&'static Descriptor>>>,
    sites: Vec<OnceLock<Sites>>,
    parameters: Vec<OnceLock<Result<Parameters, HelixError>>>,
    /// Enclosing `fn` nodes: the frames a closure created here captures.
    ancestors: Vec<OnceLock<Box<[NodeId]>>>,
    /// Mapping values by key, so name lookup does not scan the mapping.
    entries: Vec<OnceLock<HashMap<String, NodeId>>>,
    lowerable: Vec<OnceLock<bool>>,
    /// The rendered location value of each node; evidence rows and summaries embed it repeatedly.
    references: Vec<OnceLock<Value>>,
}

/// Lazily built per graph; reset by every mutation. Clones start empty; equality and debug
/// output ignore it.
#[derive(Default)]
pub(crate) struct Derived(OnceLock<Tables>);

impl Derived {
    pub(crate) fn reset(&mut self) {
        self.0.take();
    }
}
impl Clone for Derived {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl PartialEq for Derived {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for Derived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Derived")
    }
}

fn cells<T>(len: usize) -> Vec<OnceLock<T>> {
    (0..len).map(|_| OnceLock::new()).collect()
}

impl Graph {
    fn tables(&self) -> &Tables {
        self.derived.0.get_or_init(|| Tables {
            classes: (0..self.nodes.len()).map(|id| self.classify(id)).collect(),
            builtins: cells(self.nodes.len()),
            sites: cells(self.nodes.len()),
            parameters: cells(self.nodes.len()),
            ancestors: cells(self.nodes.len()),
            entries: cells(self.nodes.len()),
            lowerable: cells(self.nodes.len()),
            references: cells(self.nodes.len()),
        })
    }

    /// The syntactic class of `id`, classified once.
    pub(crate) fn class(&self, id: NodeId) -> Class {
        self.tables().classes[id]
    }

    /// The builtin that call `call` names by its head identifier. A node's head is fixed, so
    /// the entry needs no name check.
    pub(crate) fn builtin_call(&self, call: NodeId) -> Option<&'static Descriptor> {
        *self.tables().builtins[call].get_or_init(|| {
            self.call(call).and_then(|items| self.identifier(items[0])).and_then(builtins::descriptor)
        })
    }

    /// The declarations `name`, written at `from`, resolves to.
    pub(crate) fn sites(&self, from: NodeId, name: &str) -> std::borrow::Cow<'_, Sites> {
        let cell = &self.tables().sites[from];
        let found = cell.get_or_init(|| self.compute_sites(from, name));
        if found.name == name {
            return std::borrow::Cow::Borrowed(found);
        }
        std::borrow::Cow::Owned(self.compute_sites(from, name))
    }

    fn compute_sites(&self, from: NodeId, name: &str) -> Sites {
        Sites {
            name: name.to_string(),
            exact: self.lexical_site_uncached(from, name),
            root: name.split_once('.').and_then(|(head, _)| self.root_site(from, head)),
        }
    }

    /// Parameters of the `fn` at `function`, parsed once.
    pub(crate) fn params(&self, function: NodeId) -> Result<&Parameters, &HelixError> {
        self.tables().parameters[function].get_or_init(|| self.parameters_uncached(function)).as_ref()
    }

    /// The value under `key` when `map` is a mapping.
    pub(crate) fn entry(&self, map: NodeId, key: &str) -> Option<NodeId> {
        let Kind::Map(entries) = self.kind(map) else { return None };
        self.tables().entries[map]
            .get_or_init(|| entries.iter().cloned().collect())
            .get(key)
            .copied()
    }

    /// `compute`d once: whether the lowered tier may evaluate the call at `call`.
    pub(super) fn lowerable_cached(&self, call: NodeId, compute: impl FnOnce() -> bool) -> bool {
        *self.tables().lowerable[call].get_or_init(compute)
    }

    /// `compute`d once: the location value of `node`; a clone shares the cached mapping.
    pub(super) fn reference_cached(&self, node: NodeId, compute: impl FnOnce() -> Value) -> Value {
        self.tables().references[node].get_or_init(compute).clone()
    }

    /// The `fn` nodes enclosing `node`, innermost first.
    pub(crate) fn enclosing_functions(&self, node: NodeId) -> &[NodeId] {
        self.tables().ancestors[node].get_or_init(|| {
            let mut found = Vec::new();
            let mut parent = self.parent(node);
            while let Some(id) = parent {
                if self.form(id) == Some("fn") {
                    found.push(id);
                }
                parent = self.parent(id);
            }
            found.into()
        })
    }
}
