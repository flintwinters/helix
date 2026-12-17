//! Static import linking. `!call [import, SPEC]` names its module with a literal, so every import is
//! resolved when a program loads: the module's file is parsed and grafted into the graph as a
//! detached subtree, once per file however many times it is imported. Loading is therefore
//! deterministic, independent of evaluation order, and reports a missing file or a circular
//! import before anything runs.
//!
//! `SPEC` is `std:NAME` for an embedded standard module, otherwise a path relative to the
//! importing file (or to the working directory for the main program when it is not a file).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use yaml_rust2::Yaml;

use crate::model::{Graph, Kind, NodeId, ROOT};
pub(crate) mod library;
mod unbound;
use crate::model::HelixError;

/// Maximum number of modules in an import chain, independent of syntax nesting.
const MAX_IMPORT_DEPTH: usize = 64;

/// The modules a program imports: each import form's module root, and which nodes are such roots.
use crate::model::Modules;
impl Modules {
    /// The root of the module the `!call [import, ...]` node `import` loads.
    pub fn root_of(&self, import: NodeId) -> Option<NodeId> {
        self.linked.get(&import).copied()
    }
}

/// Where relative imports resolve from.
#[derive(Clone)]
enum Origin {
    Dir(PathBuf),
    Std,
}

/// Link every import reachable from the program in `graph`; `main` is the program's own file,
/// when it has one.
pub fn link(
    graph: &mut Graph,
    main: Option<&Path>,
    roots: Option<&[PathBuf]>,
) -> Result<Modules, HelixError> {
    link_observed(graph, main, roots, &mut Vec::new())
}

/// Discover attempted file dependencies through the same linker used for execution.
/// Failed imports remain observable so watch mode can notice their later creation.
pub(crate) fn dependencies(source: &str, main: &Path) -> Vec<PathBuf> {
    let mut files = vec![main.to_path_buf()];
    if let Ok(mut graph) = Graph::parse(source) {
        let _ = link_observed(&mut graph, Some(main), None, &mut files);
    }
    files.sort();
    files.dedup();
    files
}

fn link_observed(
    graph: &mut Graph,
    main: Option<&Path>,
    roots: Option<&[PathBuf]>,
    files: &mut Vec<PathBuf>,
) -> Result<Modules, HelixError> {
    let dir = main
        .and_then(Path::parent)
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let allowed = roots
        .map(|roots| {
            roots
                .iter()
                .map(|root| {
                    root.canonicalize().map_err(|e| {
                        graph.error(
                            ROOT,
                            "permission",
                            format!(
                                "cannot resolve allowed import root `{}`: {e}",
                                root.display()
                            ),
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let mut linker = Linker {
        graph,
        modules: Modules::default(),
        explicit_imports: HashMap::new(),
        loaded: HashMap::new(),
        stack: Vec::new(),
        allowed,
        files,
    };
    if let Some(main) = main
        && let Ok(path) = main.canonicalize() {
            linker
                .stack
                .push((path.display().to_string(), main.display().to_string()));
        }
    linker.scan(ROOT, &Origin::Dir(dir))?;
    // Presentation follows explicit imports, not implicit builtin implementation edges.
    let mut pending = vec![ROOT];
    while let Some(root) = pending.pop() {
        if let Some(imports) = linker.explicit_imports.remove(&root) {
            for imported in imports {
                if linker.modules.visible_roots.insert(imported) {
                    pending.push(imported);
                }
            }
        }
    }
    Ok(linker.modules)
}

struct Linker<'g> {
    graph: &'g mut Graph,
    modules: Modules,
    /// Explicit import edges between module roots, collected during linking.
    explicit_imports: HashMap<NodeId, Vec<NodeId>>,
    /// Module roots by identity key (canonical path, or `std:NAME`).
    loaded: HashMap<String, NodeId>,
    /// Identity keys of the files being loaded, outermost first: a repeat is a cycle.
    stack: Vec<(String, String)>,
    /// None retains trusted loading; an empty list permits only embedded modules.
    allowed: Option<Vec<PathBuf>>,
    files: &'g mut Vec<PathBuf>,
}

impl Linker<'_> {
    /// Link the imports inside the subtree at `tree`, a file living at `origin`.
    fn scan(&mut self, tree: NodeId, origin: &Origin) -> Result<(), HelixError> {
        if self.stack.len() > MAX_IMPORT_DEPTH {
            return Err(self.graph.error(
                tree,
                "depth",
                format!("imports nested deeper than {MAX_IMPORT_DEPTH} modules"),
            ));
        }
        let (mut imports, policies) = self.dependencies(tree);
        for module in policies {
            self.policy(module)?;
        }
        for import in &mut imports {
            let root = self.load(*import, origin)?;
            self.modules.linked.insert(*import, root);
            *import = root;
        }
        if !imports.is_empty() {
            self.explicit_imports.insert(tree, imports);
        }
        Ok(())
    }

    /// Every `!call [import, ...]` form in the subtree at `tree`, in document order.
    fn dependencies(&self, tree: NodeId) -> (Vec<NodeId>, Vec<&'static str>) {
        let mut found = Vec::new();
        let mut policies = Vec::new();
        let mut pending = vec![tree];
        while let Some(id) = pending.pop() {
            match self.graph.syntax(id) {
                crate::graph::syntax::Syntax::Call(items) => {
                    let actor = self.graph.identifier(items[0]);
                    if let Some(module) = actor.and_then(crate::builtins::policy_module)
                        && !policies.contains(&module) { policies.push(module); }
                    if actor == Some("import") && items.len() == 2 {
                        found.push(id);
                    }
                    pending.extend(items.iter().rev());
                }
                crate::graph::syntax::Syntax::Sequence(items) => pending.extend(items.iter().rev()),
                crate::graph::syntax::Syntax::Mapping(entries) => {
                    pending.extend(entries.iter().rev().map(|(_, child)| *child));
                }
                _ => {}
            }
        }
        (found, policies)
    }

    /// Builtin policy is linked into the caller's graph, preserving one node identity
    /// space for memoization, cycle guards and retained continuation inspection.
    fn policy(&mut self, module: &'static str) -> Result<(), HelixError> {
        if self.modules.policies.contains_key(module) { return Ok(()); }
        let key = format!("std:{module}");
        let root = if let Some(&root) = self.loaded.get(&key) {
            root
        } else {
            let source = library::source(module).expect("registered builtin policy module");
            let parsed = Graph::parse(source)?;
            let root = self.graph.graft(parsed)?;
            self.graph.set_source(root, key.clone());
            self.modules.roots.insert(root);
            // Register before scanning: policy modules can use other policy builtins.
            self.loaded.insert(key, root);
            self.modules.policies.insert(module.to_owned(), root);
            self.scan(root, &Origin::Std)?;
            root
        };
        self.modules.policies.insert(module.to_owned(), root);
        Ok(())
    }

    /// The root of the module imported by the `!call [import, SPEC]` node `import`, loading it if new.
    fn load(&mut self, import: NodeId, origin: &Origin) -> Result<NodeId, HelixError> {
        let Some(items) = self.graph.call(import) else {
            unreachable!("an import is a sequence")
        };
        let spec_node = items[1];
        let Kind::Scalar {
            value: Yaml::String(spec),
            ..
        } = self.graph.kind(spec_node)
        else {
            return Err(self.graph.error(spec_node, "type", "an import names its module with a literal string such as `lib/x.yaml` or `std:math`".into()));
        };
        let spec = spec.clone();
        let fail = |graph: &Graph, message: String| graph.error(spec_node, "import", message);
        let (key, label, source, next) = match spec.strip_prefix("std:") {
            Some(name) => match library::source(name) {
                Some(src) => (spec.clone(), spec.clone(), Cow::Borrowed(src), Origin::Std),
                None => {
                    return Err(fail(
                        self.graph,
                        format!(
                            "unknown standard module `{name}`; available: {}",
                            library::names().collect::<Vec<_>>().join(", ")
                        ),
                    ));
                }
            },
            None => {
                let Origin::Dir(dir) = origin else {
                    return Err(fail(
                        self.graph,
                        format!("standard modules can import only `std:` modules, not `{spec}`"),
                    ));
                };
                let path = dir.join(&spec);
                let path = if path.is_dir() { path.join("main.yaml") } else { path };
                self.files.push(path.clone());
                let read_path = if let Some(allowed) = &self.allowed {
                    let canonical = path.canonicalize().map_err(|_| {
                        self.graph.error(
                            spec_node,
                            "permission",
                            format!("cannot authorize import `{spec}`"),
                        )
                    })?;
                    if !allowed.iter().any(|root| canonical.starts_with(root)) {
                        return Err(self.graph.error(
                            spec_node,
                            "permission",
                            format!("file import `{spec}` is outside the allowed roots"),
                        ));
                    }
                    canonical
                } else {
                    path.clone()
                };
                let source = std::fs::read_to_string(&read_path).map_err(|e| {
                    fail(self.graph, format!("cannot read `{}`: {e}", path.display()))
                })?;
                let key = path
                    .canonicalize()
                    .map_err(|e| {
                        fail(
                            self.graph,
                            format!("cannot resolve `{}`: {e}", path.display()),
                        )
                    })?
                    .display()
                    .to_string();
                let next = Origin::Dir(path.parent().unwrap_or(Path::new(".")).to_path_buf());
                (key, path.display().to_string(), Cow::Owned(source), next)
            }
        };
        if let Some(at) = self.stack.iter().position(|(k, _)| *k == key) {
            let chain: Vec<&str> = self.stack[at..]
                .iter()
                .map(|(_, label)| label.as_str())
                .chain([label.as_str()])
                .collect();
            return Err(fail(
                self.graph,
                format!("circular import: {}", chain.join(" -> ")),
            ));
        }
        if let Some(&root) = self.loaded.get(&key) {
            return Ok(root);
        }
        let parsed = Graph::parse(&source).map_err(|e| HelixError {
            file: Some(label.clone()),
            ..e
        })?;
        let root = self.graph.graft(parsed)?;
        self.graph.set_source(root, label.clone());
        self.modules.roots.insert(root);
        self.stack.push((key.clone(), label));
        let scanned = self.scan(root, &next);
        self.stack.pop();
        scanned?;
        self.loaded.insert(key, root);
        Ok(root)
    }
}
