//! Explicit, versioned wire codecs. Node references are source paths, never arena indices.
use crate::model::*;
use crate::value::Hash;
use serde_json::Value as J;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::path::PathBuf;

pub(super) type R<T> = Result<T, String>;
pub(crate) const MAX_BYTES: usize = 32 * 1024 * 1024;
pub(super) const MAX_OBJECTS: usize = 100_000;
pub(super) const MAX_DEPTH: usize = 128;

pub(super) fn field<'a>(j: &'a J, name: &str) -> R<&'a J> {
    j.get(name)
        .ok_or_else(|| format!("missing snapshot field {name}"))
}
pub(super) fn array(j: &J) -> R<&Vec<J>> {
    j.as_array().ok_or("expected snapshot list".into())
}
pub(super) fn keys(j: &J, names: &[&str]) -> R<()> {
    let map = j.as_object().ok_or("expected snapshot record")?;
    if map.len() != names.len() || names.iter().any(|name| !map.contains_key(*name)) {
        return Err(format!(
            "snapshot record requires fields {}",
            names.join(", ")
        ));
    }
    Ok(())
}

pub(super) struct Encoder {
    pub(super) program: Option<Arc<Program>>,
    pub(super) caller: Option<Arc<Program>>,
    pub(super) objects: BTreeMap<String, J>,
    pub(super) identities: HashMap<(&'static str, usize), String>,
    pub(super) depth: usize,
    pub(super) units: usize,
}
impl Encoder {
    pub(super) fn v<T: Wire>(&mut self, v: &T) -> R<J> {
        if self.depth >= MAX_DEPTH || self.units >= MAX_BYTES {
            return Err("snapshot encoding budget exhausted".into());
        }
        self.depth += 1;
        self.units += 32;
        let result = v.put(self);
        self.depth -= 1;
        result
    }
    pub(super) fn object<T>(
        &mut self,
        kind: &'static str,
        v: &Arc<T>,
        encode: impl FnOnce(&T, &mut Self) -> R<J>,
    ) -> R<J> {
        let identity = (kind, Arc::as_ptr(v) as usize);
        if let Some(name) = self.identities.get(&identity) {
            return Ok(J::String(name.clone()));
        }
        if self.identities.len() >= MAX_OBJECTS {
            return Err("too many snapshot objects".into());
        }
        let name = format!("{kind}-{}", self.identities.len());
        self.identities.insert(identity, name.clone());
        let value = encode(v, self)?;
        self.objects.insert(
            name.clone(),
            serde_json::json!({"kind":kind, "value":value}),
        );
        Ok(J::String(name))
    }
    pub(super) fn account(&mut self, size: usize) -> R<()> {
        self.units = self.units.saturating_add(size);
        if self.units > MAX_BYTES {
            return Err("snapshot encoding budget exhausted".into());
        }
        Ok(())
    }
    pub(super) fn location(&mut self, graph: &Graph, node: NodeId) -> R<J> {
        let reference = reference(graph, node)?;
        self.account(reference.to_string().len())?;
        Ok(reference)
    }
    pub(super) fn n(&mut self, n: &NodeId) -> R<J> {
        let p = self.program.clone().ok_or("node without source program")?;
        self.location(&p.graph, *n)
    }
    pub(super) fn caller(&mut self, n: &NodeId) -> R<J> {
        let p = self
            .caller
            .clone()
            .or(self.program.clone())
            .ok_or("call without source program")?;
        self.location(&p.graph, *n)
    }
    pub(super) fn ns(&mut self, ns: &[NodeId]) -> R<J> {
        Ok(J::Array(ns.iter().map(|n| self.n(n)).collect::<R<_>>()?))
    }
    pub(super) fn on(&mut self, n: &Option<NodeId>) -> R<J> {
        n.as_ref().map(|n| self.n(n)).unwrap_or(Ok(J::Null))
    }
    pub(super) fn memo(&mut self, memo: &crate::model::Memo) -> R<J> {
        let mut entries = memo.iter().collect::<Vec<_>>();
        entries.sort_by_key(|(n, _)| **n);
        Ok(J::Array(
            entries
                .into_iter()
                .map(|(n, v)| Ok(serde_json::json!({"node":self.n(n)?,"value":self.v(v)?})))
                .collect::<R<_>>()?,
        ))
    }
    pub(super) fn omemo(&mut self, memo: &Option<crate::model::Memo>) -> R<J> {
        memo.as_ref().map(|m| self.memo(m)).unwrap_or(Ok(J::Null))
    }
    pub(super) fn phase(&mut self, phase: &Option<&'static str>) -> R<J> {
        Ok(phase.map(|s| J::String(s.into())).unwrap_or(J::Null))
    }
}

#[derive(Clone)]
pub(super) enum Object {
    Program(Arc<Program>),
    Function(Arc<Function>),
    Machine(Arc<Vm>),
    Evaluator(Arc<Evaluator>),
}
pub(super) struct Decoder {
    pub(super) program: Option<Arc<Program>>,
    pub(super) caller: Option<Arc<Program>>,
    pub(super) objects: BTreeMap<String, J>,
    pub(super) completed: HashMap<String, Object>,
    pub(super) loading: std::collections::HashSet<String>,
    pub(super) references: HashMap<usize, HashMap<String, NodeId>>,
    pub(super) depth: usize,
    pub(super) units: usize,
}
impl Decoder {
    pub(super) fn v<T: Wire>(&mut self, j: &J) -> R<T> {
        if self.depth >= MAX_DEPTH || self.units >= MAX_BYTES {
            return Err("snapshot decoding budget exhausted".into());
        }
        self.depth += 1;
        self.units += 1;
        let result = T::get(j, self);
        self.depth -= 1;
        result
    }
    pub(super) fn object(
        &mut self,
        j: &J,
        kind: &str,
        decode: impl FnOnce(&J, &mut Self) -> R<Object>,
    ) -> R<Object> {
        let name = j.as_str().ok_or("expected object reference")?;
        if let Some(object) = self.completed.get(name) {
            return Ok(object.clone());
        }
        if !self.loading.insert(name.into()) {
            return Err("cyclic executable object references".into());
        }
        let row = self
            .objects
            .get(name)
            .ok_or_else(|| format!("missing object {name}"))?
            .clone();
        keys(&row, &["kind", "value"])?;
        if field(&row, "kind")?.as_str() != Some(kind) {
            return Err(format!("expected {kind} object"));
        }
        let result = decode(field(&row, "value")?, self)?;
        self.loading.remove(name);
        self.completed.insert(name.into(), result.clone());
        Ok(result)
    }
    pub(super) fn node_in(&mut self, j: &J, p: Arc<Program>) -> R<NodeId> {
        let identity = Arc::as_ptr(&p) as usize;
        if !self.references.contains_key(&identity) {
            let refs = (0..p.graph.nodes.len())
                .map(|n| Ok((reference_key(&reference(&p.graph, n)?)?, n)))
                .collect::<R<_>>()?;
            self.references.insert(identity, refs);
        }
        self.references[&identity]
            .get(&reference_key(j)?)
            .copied()
            .ok_or("unknown source reference".into())
    }
    pub(super) fn n(&mut self, j: &J) -> R<NodeId> {
        self.node_in(
            j,
            self.program.clone().ok_or("node without source program")?,
        )
    }
    pub(super) fn caller(&mut self, j: &J) -> R<NodeId> {
        self.node_in(
            j,
            self.caller
                .clone()
                .or(self.program.clone())
                .ok_or("call without source program")?,
        )
    }
    pub(super) fn ns(&mut self, j: &J) -> R<Vec<NodeId>> {
        array(j)?.iter().map(|n| self.n(n)).collect()
    }
    pub(super) fn on(&mut self, j: &J) -> R<Option<NodeId>> {
        if j.is_null() {
            Ok(None)
        } else {
            Ok(Some(self.n(j)?))
        }
    }
    pub(super) fn memo(&mut self, j: &J) -> R<crate::model::Memo> {
        let mut memo = crate::model::Memo::default();
        for row in array(j)? {
            keys(row, &["node", "value"])?;
            let node = self.n(field(row, "node")?)?;
            let value = self.v(field(row, "value")?)?;
            if memo.insert(node, value).is_some() {
                return Err("duplicate memoized source node".into());
            }
        }
        Ok(memo)
    }
    pub(super) fn omemo(&mut self, j: &J) -> R<Option<crate::model::Memo>> {
        if j.is_null() {
            Ok(None)
        } else {
            Ok(Some(self.memo(j)?))
        }
    }
    pub(super) fn phase(&mut self, j: &J) -> R<Option<&'static str>> {
        match j.as_str() {
            Some("type") => Ok(Some("type")),
            None if j.is_null() => Ok(None),
            _ => Err("unknown execution phase".into()),
        }
    }
}

// Object presentation order never changes the identity of a source reference.
pub(super) fn reference_key(j: &J) -> R<String> {
    keys(j, &["source", "path"])?;
    let source = field(j, "source")?
        .as_str()
        .ok_or("invalid reference source")?;
    let path = array(field(j, "path")?)?;
    if path.len() > MAX_NESTING || path.iter().any(|p| !p.is_string() && p.as_u64().is_none()) {
        return Err("invalid reference path".into());
    }
    Ok(serde_json::json!([source, path]).to_string())
}

pub(super) fn reference(g: &Graph, n: NodeId) -> R<J> {
    if n >= g.nodes.len() {
        return Err("source node outside graph".into());
    }
    Ok(
        serde_json::json!({"source":g.source(n).unwrap_or("<root>"), "path":g.segments(n).iter().map(|s| match s {
        Segment::Key(k) => J::String(k.clone()), Segment::Index(i) => serde_json::json!(i),
    }).collect::<Vec<_>>()}),
    )
}

pub(super) trait Wire: Sized {
    fn put(&self, e: &mut Encoder) -> R<J>;
    fn get(j: &J, d: &mut Decoder) -> R<Self>;
}
macro_rules! scalar {
    ($t:ty) => {
        impl Wire for $t {
            fn put(&self, _: &mut Encoder) -> R<J> {
                Ok(serde_json::json!(self))
            }
            fn get(j: &J, _: &mut Decoder) -> R<Self> {
                serde_json::from_value(j.clone())
                    .map_err(|_| format!("expected {}", stringify!($t)))
            }
        }
    };
}
impl Wire for String {
    fn put(&self, e: &mut Encoder) -> R<J> {
        e.account(self.len())?;
        Ok(J::String(self.clone()))
    }
    fn get(j: &J, _: &mut Decoder) -> R<Self> {
        j.as_str()
            .map(str::to_owned)
            .ok_or("expected string".into())
    }
}
impl Wire for std::sync::Arc<str> {
    fn put(&self, e: &mut Encoder) -> R<J> {
        e.account(self.len())?;
        Ok(J::String(self.to_string()))
    }
    fn get(j: &J, _: &mut Decoder) -> R<Self> {
        j.as_str().map(Into::into).ok_or("expected string".into())
    }
}
scalar!(usize);
scalar!(u64);
scalar!(i64);
scalar!(bool);
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, e: &mut Encoder) -> R<J> {
        Ok(J::Array(self.iter().map(|v| e.v(v)).collect::<R<_>>()?))
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        array(j)?.iter().map(|v| d.v(v)).collect()
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, e: &mut Encoder) -> R<J> {
        self.as_ref().map(|v| e.v(v)).unwrap_or(Ok(J::Null))
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        if j.is_null() {
            Ok(None)
        } else {
            Ok(Some(d.v(j)?))
        }
    }
}
impl<T: Wire, E: Wire> Wire for Result<T, E> {
    fn put(&self, e: &mut Encoder) -> R<J> {
        match self {
            Ok(v) => Ok(serde_json::json!({"ok": e.v(v)?})),
            Err(v) => Ok(serde_json::json!({"error": e.v(v)?})),
        }
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        if let Some(v) = j.get("ok") {
            keys(j, &["ok"])?;
            Ok(Ok(d.v(v)?))
        } else {
            keys(j, &["error"])?;
            Ok(Err(d.v(field(j, "error")?)?))
        }
    }
}
impl Wire for PathBuf {
    fn put(&self, e: &mut Encoder) -> R<J> {
        e.v(&self.to_str().ok_or("non-UTF-8 source path")?.to_owned())
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        Ok(PathBuf::from(d.v::<String>(j)?))
    }
}
impl Wire for List {
    fn put(&self, e: &mut Encoder) -> R<J> {
        e.v(self.0.as_ref())
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        Ok(d.v::<Vec<Value>>(j)?.into())
    }
}
impl Wire for Value {
    fn put(&self, e: &mut Encoder) -> R<J> {
        Ok(match self {
            Self::Null => serde_json::json!({"null": true}),
            Self::Boolean(v) => serde_json::json!({"boolean": v}),
            Self::Integer(v) => serde_json::json!({"integer": v}),
            Self::Float(v) => serde_json::json!({"float": v.to_string()}),
            Self::String(v) => serde_json::json!({"string": e.v(v)?}),
            Self::Array(v) => serde_json::json!({"list": e.v(v)?}),
            Self::Hash(v) => {
                let mut map = serde_json::Map::new();
                for (k, v) in v.iter() {
                    map.insert(k.as_str().ok_or("non-string key")?.into(), e.v(v)?);
                }
                serde_json::json!({"map": map})
            }
            Self::Function(v) => serde_json::json!({"function": e.v(v)?}),
            Self::Machine(v) => serde_json::json!({"machine": e.v(v)?}),
        })
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        let map = j.as_object().ok_or("expected tagged execution value")?;
        if map.len() != 1 {
            return Err("execution value requires exactly one tag".into());
        }
        let (tag, v) = map.iter().next().unwrap();
        Ok(match tag.as_str() {
            "null" if v == &J::Bool(true) => Self::Null,
            "boolean" => Self::Boolean(d.v(v)?),
            "integer" => Self::Integer(d.v(v)?),
            "float" => {
                let v = d
                    .v::<String>(v)?
                    .parse::<f64>()
                    .map_err(|_| "invalid float")?;
                if !v.is_finite() {
                    return Err("non-finite float".into());
                }
                Self::Float(v)
            }
            "string" => Self::String(d.v(v)?),
            "list" => Self::Array(d.v(v)?),
            "map" => {
                let mut map = Hash::new();
                for (k, v) in v.as_object().ok_or("expected map")? {
                    map.insert(string(k), d.v(v)?);
                }
                Self::Hash(map)
            }
            "function" => Self::Function(d.v(v)?),
            "machine" => Self::Machine(d.v(v)?),
            _ => return Err(format!("unknown execution value tag {tag}")),
        })
    }
}
impl Wire for yaml_rust2::Yaml {
    fn put(&self, e: &mut Encoder) -> R<J> {
        e.v(&crate::value::from_host_yaml(self)?)
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        d.v::<Value>(j)?
            .plain_yaml()
            .ok_or("expected ordinary YAML data".into())
    }
}
impl Wire for Segment {
    fn put(&self, e: &mut Encoder) -> R<J> {
        match self {
            Self::Key(v) => e.v(v),
            Self::Index(v) => e.v(v),
        }
    }
    fn get(j: &J, d: &mut Decoder) -> R<Self> {
        if j.is_string() {
            Ok(Self::Key(d.v(j)?))
        } else {
            Ok(Self::Index(d.v(j)?))
        }
    }
}
impl Wire for Status {
    fn put(&self, _: &mut Encoder) -> R<J> {
        Ok(J::String(self.as_str().into()))
    }
    fn get(j: &J, _: &mut Decoder) -> R<Self> {
        match j.as_str() {
            Some("ready") => Ok(Self::Ready),
            Some("running") => Ok(Self::Running),
            Some("finished") => Ok(Self::Finished),
            Some("error") => Ok(Self::Error),
            Some("signaled") => Ok(Self::Signaled),
            _ => Err("unknown machine status".into()),
        }
    }
}

macro_rules! record {
    ($t:ident { $($f:ident : $codec:ident),* $(,)? }) => { impl Wire for $t {
        fn put(&self, e: &mut Encoder) -> R<J> {
            Ok(serde_json::json!({ $(stringify!($f): e.$codec(&self.$f)?),* }))
        }
        fn get(j: &J, d: &mut Decoder) -> R<Self> {
            keys(j, &[$(stringify!($f)),*])?;
            Ok(Self { $($f: d.$codec(field(j, stringify!($f))?)?),* })
        }
    }};
}
record!(Span { line: v, col: v });
record!(Scope {
    function: n,
    args: v,
    born: v
});
record!(Region {
    site: n,
    mark: v,
    inputs: v
});
record!(Limits {
    max_depth: v,
    max_iterations: v,
    max_work: v,
    max_values: v,
    max_value_size: v,
    max_eval_depth: v
});
record!(Iteration {
    site: n,
    name: v,
    args: ns,
    values: v,
    index: v,
    output: v,
    state: v,
    count: v
});
record!(Atomic {
    site: n,
    nodes: ns,
    operation: v,
    answers: v,
    cause: v,
    predicate_failed: v
});
record!(EffectRequest {
    id: v,
    operation: v,
    payload: v
});
record!(HelixError {
    kind: v,
    phase: phase,
    message: v,
    hint: v,
    file: v,
    reference: v,
    span: v,
    data: v,
    calls: v,
    cause: v
});

// The schema is exhaustive over runtime requests. Adding an engine continuation
// requires a deliberate wire-format decision; there is no debug-string fallback.
macro_rules! variants {
    ($t:ident { $( $variant:ident ( $($f:ident : $codec:ident),* ) ),* ;
                 $( $named:ident { $($nf:ident : $nc:ident),* } ),* $(,)? }) => {
        impl Wire for $t {
            fn put(&self, e: &mut Encoder) -> R<J> { match self {
                $(Self::$variant($($f),*) => Ok(serde_json::json!({"kind": stringify!($variant),
                    $(stringify!($f): e.$codec($f)?),*})),)*
                $(Self::$named { $($nf),* } => Ok(serde_json::json!({"kind": stringify!($named),
                    $(stringify!($nf): e.$nc($nf)?),*})),)*
            }}
            fn get(j: &J, d: &mut Decoder) -> R<Self> {
                match field(j, "kind")?.as_str().ok_or("expected continuation kind")? {
                    $(stringify!($variant) => { keys(j, &["kind", $(stringify!($f)),*])?;
                        Ok(Self::$variant($(d.$codec(field(j, stringify!($f))?)?),*)) },)*
                    $(stringify!($named) => { keys(j, &["kind", $(stringify!($nf)),*])?;
                        Ok(Self::$named { $($nf: d.$nc(field(j, stringify!($nf))?)?),* }) },)*
                    name => Err(format!("unknown {} kind {name}", stringify!($t))),
                }
            }
        }
    }
}
variants!(Actor { Builtin(name:v), Function(function:v); });
variants!(Operation { Builtin(name:v, values:v), Violations(value:v, ty:v); });
variants!(Request {
    Eval(node:n), Finish(node:n, depth:v, local:v), Actor(site:n, nodes:ns),
    Apply(site:n, actor:v, nodes:ns, values:v), Call(site:n, function:v, args:v, nodes:ns),
    Serve(site:n, options:v, handler:v), CallTrace(site:n, function:v), CallArgument(site:n, args:v, nodes:ns), CallResolved(site:n, args:v, nodes:ns),
    ResultAnnotation(body:n, declaration:n, value:v), ResultChecked(body:n, declaration:n, value:v, ty:v),
    Try(site:n), Finally(site:n), Cleanup(outcome:v), Iterate(iteration:v), UntilTest(iteration:v), UntilNext(iteration:v),
    Refine(site:n, nodes:ns, value:v), Refined(site:n, nodes:ns, value:v), Atomic(atomic:v), PredicateEnd(atomic:v, signature:v),
    SignatureOf(site:n, function:v, pure:v), SignatureSlot(function:v, found:v, pure:v);
    AdvanceChild {},
    ShareBinding { node:n, owner:v, eligible:v },
    TypeEnd { previous:v, memo:omemo },
    Project { site:n, name:v, members:v, actor:v },
    Collect { site:n, actor:v, nodes:ns, keys:v, values:v },
    CallEnd { environment:v, program:v },
    BodyEnd { result_type:on, body:n },
    SharedBodyEnd { result_type:on, body:n, born:v, bindings:memo },
    Parameters { site:caller, origin:v, function:v, args:v, index:v, found:v },
    ParameterType { site:caller, origin:v, function:v, args:v, index:v, found:v, annotation:n },
    ParameterChecked { site:caller, origin:v, function:v, args:v, index:v, ty:v, found:v },
    Branch { name:v, args:ns, index:v },
    Iterated { iteration:v, item:v },
    FormValue { site:n, name:v, args:ns, values:v, index:v }
});
