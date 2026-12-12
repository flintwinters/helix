//! Shared immutable syntax and execution state. Algorithms live in sibling modules.
mod hasher;
mod measure;
mod span;
pub(crate) use hasher::NodeHash;
pub(crate) use measure::Measure;
use measure::Measured;
pub(crate) use span::Span;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::any::{Any, TypeId};
use std::sync::{Arc, OnceLock};
use yaml_rust2::Yaml;
pub(crate) type NodeId = usize;
pub(crate) type Memo = HashMap<NodeId, Value, NodeHash>;
pub(crate) type Active = HashSet<(NodeId, usize), NodeHash>;
pub(crate) const ROOT: NodeId = 0;
// Source, computed values and host data share these structural bounds.
pub(crate) const MAX_NODES: usize = 100_000;
pub(crate) const MAX_NESTING: usize = 64;
pub(crate) const MAX_VALUE_SIZE: usize = 1_000_000;
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Segment {
    Key(String),
    Index(usize),
}
impl Segment {
    /// Plain-value spelling of a location: string keys and integer indices.
    pub(crate) fn render(segments: &[Segment]) -> Value {
        Value::Array(segments.iter().map(|part| match part {
            Segment::Key(key) => string(key),
            Segment::Index(index) => Value::Integer(*index as i64),
        }).collect())
    }
}
/// A source name and the path from its root.
pub(crate) type Location = (String, Vec<Segment>);
pub(crate) type Outcome = Result<Value, HelixError>;

#[derive(Clone, Debug)]
pub(crate) enum Value {
    Null,
    Boolean(bool),
    Integer(i64),
    Float(f64),
    String(String),
    Array(List),
    Hash(Hash),
    Function(Arc<Function>),
    Machine(Arc<Vm>),
}

/// Ordered, string-keyed objects. The language never permits arbitrary value keys.
#[derive(Clone, Debug, Default)]
pub(crate) struct Hash(pub(crate) Arc<std::collections::BTreeMap<MapKey, Value>>, pub(crate) Measured);

#[derive(Clone, Debug)]
pub(crate) struct MapKey(pub(crate) Value);

#[derive(Clone, Debug, Default)]
pub(crate) struct List(pub(crate) Arc<Vec<Value>>, pub(crate) Measured);


#[derive(Clone, Debug)]
pub(crate) struct Program {
    pub graph: Graph,
    pub(crate) modules: Modules,
    pub(crate) code: Vec<Value>,
}
/// One call frame. `born` identifies its activation within the evaluator and lets type
/// time distinguish earlier inputs from frames made in a region. Equality ignores it.
#[derive(Clone, Debug)]
pub(crate) struct Scope {
    pub function: NodeId,
    pub args: Vec<Value>,
    pub born: usize,
}
impl PartialEq for Scope {
    fn eq(&self, other: &Self) -> bool {
        self.function == other.function && self.args == other.args
    }
}
/// An outermost type-time region in progress: frames older than `mark` are outside the region,
/// so each value read from one is an input the region's result depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Region {
    pub(crate) site: NodeId,
    pub(crate) mark: usize,
    pub(crate) inputs: Vec<Value>,
}
#[derive(Clone, Debug)]
pub(crate) struct Function {
    pub program: Arc<Program>,
    pub node: NodeId,
    pub environment: Vec<Scope>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Binding {
    Node(NodeId),
    Value(Value),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Actor {
    Builtin(String),
    Function(Arc<Function>),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CallOrigin {
    pub program: Arc<Program>,
    pub site: NodeId,
    /// Empty for synthesized callback arguments, whose values have no source operands.
    pub args: Vec<NodeId>,
}
/// Each pending operation is plain, owned state; error handlers are continuations too.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    TypeEnd {
        previous: bool,
        memo: Option<Memo>,
    },
    Eval(NodeId),
    Finish(NodeId, usize, bool),
    Actor(NodeId, Vec<NodeId>),
    Project {
        site: NodeId,
        name: String,
        members: Vec<String>,
        actor: bool,
    },
    Collect {
        site: NodeId,
        actor: Option<Actor>,
        nodes: Vec<NodeId>,
        keys: Option<Vec<String>>,
        values: Vec<Value>,
    },
    Apply(NodeId, Actor, Vec<NodeId>, Vec<Value>),
    Call(NodeId, Arc<Function>, Vec<Value>, Vec<NodeId>),
    Serve(NodeId, Value, Arc<Function>),
    CallTrace(NodeId, Arc<Function>),
    CallArgument(NodeId, Vec<Value>, Vec<NodeId>),
    CallResolved(NodeId, Vec<Value>, Vec<NodeId>),
    CallEnd {
        environment: Vec<Scope>,
        program: Arc<Program>,
    },
    ShareBinding {
        node: NodeId,
        owner: usize,
        eligible: bool,
    },
    SharedBodyEnd {
        result_type: Option<NodeId>,
        body: NodeId,
        born: usize,
        bindings: Memo,
    },
    BodyEnd {
        result_type: Option<NodeId>,
        body: NodeId,
    },
    ResultAnnotation(NodeId, NodeId, Value),
    ResultChecked(NodeId, NodeId, Value, Value),
    Parameters {
        site: NodeId,
        origin: CallOrigin,
        function: Arc<Function>,
        args: Vec<Value>,
        index: usize,
        found: Vec<Value>,
    },
    ParameterType {
        site: NodeId,
        origin: CallOrigin,
        function: Arc<Function>,
        args: Vec<Value>,
        index: usize,
        found: Vec<Value>,
        annotation: NodeId,
    },
    ParameterChecked {
        site: NodeId,
        origin: CallOrigin,
        function: Arc<Function>,
        args: Vec<Value>,
        index: usize,
        ty: Value,
        found: Vec<Value>,
    },
    Branch {
        name: String,
        args: Vec<NodeId>,
        index: usize,
    },
    Try(NodeId),
    Finally(NodeId),
    Cleanup(Outcome),
    Iterate(Iteration),
    Iterated {
        iteration: Iteration,
        item: Value,
    },
    UntilTest(Iteration),
    UntilNext(Iteration),
    FormValue {
        site: NodeId,
        name: String,
        args: Vec<NodeId>,
        values: Vec<Value>,
        index: usize,
    },
    Refine(NodeId, Vec<NodeId>, Value),
    Refined(NodeId, Vec<NodeId>, Value),
    Atomic(Atomic),
    PredicateEnd(Atomic, bool),
    /// Begin evaluating a function's declared signature in its own lexical environment; the flag
    /// also asks whether the function is provably effect-free.
    SignatureOf(NodeId, Arc<Function>, bool),
    /// A declared type has been evaluated; `found` holds the ones before it, parameters then result.
    SignatureSlot(Arc<Function>, Vec<Value>, bool),
    AdvanceChild,
}

/// Owned iteration progress; continuations cannot contain an unrelated request.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Iteration {
    pub(crate) site: NodeId,
    pub(crate) name: String,
    pub(crate) args: Vec<NodeId>,
    pub(crate) values: Vec<Value>,
    pub(crate) index: usize,
    pub(crate) output: Vec<Value>,
    pub(crate) state: Value,
    pub(crate) count: usize,
}

/// A pure host operation can request a predicate. Completed answers are part of its continuation.
/// Replaying the deterministic host computation never re-executes a completed Helix predicate.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Atomic {
    pub(crate) site: NodeId,
    pub(crate) nodes: Vec<NodeId>,
    pub(crate) operation: Operation,
    pub(crate) answers: Vec<Result<Value, String>>,
    pub(crate) cause: Option<Value>,
    pub(crate) predicate_failed: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Operation {
    Builtin(String, Vec<Value>),
    Violations(Value, Value),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Limits {
    pub max_depth: usize,
    pub max_iterations: usize,
    pub max_work: usize,
    pub max_values: usize,
    pub max_value_size: usize,
    pub max_eval_depth: usize,
}


/// Derived acceleration only: allocation identities never enter observable state.
/// It covers every evaluated row, so lookups never scan the evidence.
#[derive(Clone, Debug, Default)]
pub(crate) struct EvidenceIndex {
    /// Row by program allocation and node; the program keeps the allocation live.
    pub(crate) nodes: HashMap<(usize, NodeId), (usize, Arc<Program>), NodeHash>,
    /// Row by observable source location.
    pub(crate) locations: HashMap<Location, usize>,
    /// Projected units of each row.
    pub(crate) units: Vec<usize>,
    /// Row overhead of each node refused since the last new row.
    pub(crate) absent: HashMap<(usize, NodeId), (usize, Arc<Program>), NodeHash>,
}
impl PartialEq for EvidenceIndex {
    fn eq(&self, _: &Self) -> bool { true }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Evaluator {
    pub program: Arc<Program>,
    pub environment: Vec<Scope>,
    pub(crate) memo: Memo,
    pub(crate) active: Active,
    pub(crate) requests: Vec<Request>,
    pub(crate) answer: Option<Outcome>,
    pub(crate) depth: usize,
    pub(crate) limits: Limits,
    pub(crate) type_time: bool,
    pub(crate) inherited_type_time: bool,
    pub(crate) pending_effect: Option<(NodeId, EffectRequest)>,
    pub(crate) effects: List,
    /// Values that outermost type-time regions read from outside themselves, by region.
    pub(crate) type_inputs: List,
    /// Bounded successful annotation evidence; ordinary values remain unwrapped.
    pub(crate) annotations: List,
    pub(crate) evaluated: List,
    pub(crate) evaluated_index: EvidenceIndex,
    pub(crate) evaluated_units: usize,
    pub(crate) evaluated_truncated: bool,
    pub(crate) annotation_units: usize,
    pub(crate) annotations_truncated: bool,
    pub(crate) region: Option<Region>,
    /// Frames created so far; see `Scope::born`.
    pub(crate) scopes: usize,
    pub(crate) effects_allowed: bool,
    pub(crate) signal: Option<Value>,
    pub(crate) remaining_work: usize,
    pub(crate) remaining_values: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    /// Resolved YAML scalar value; presentation style has no semantic identity.
    Scalar {
        value: Yaml,
    },
    Seq(Vec<NodeId>),
    Map(Vec<(String, NodeId)>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub(crate) kind: Kind,
    pub(crate) parent: Option<NodeId>,
    /// Index of this node among its parent's children (0 for a root), so locating a node costs its depth.
    pub(crate) slot: usize,
    pub(crate) span: Span,
}

/// A graph's memo of pure functions of its nodes. Its contents are typed by `graph/derived.rs`,
/// which alone fills and reads it, so the model need not depend on the graph algorithms.
/// Lazily built; reset by every mutation. Clones start empty; equality and debug output
/// ignore it.
#[derive(Default)]
pub(crate) struct Derived(OnceLock<(TypeId, Box<dyn Any + Send + Sync>)>);

impl Derived {
    pub(crate) fn reset(&mut self) {
        self.0.take();
    }

    /// The memo, built by `init` on first use. Every reader asks for the same type `T`.
    pub(crate) fn get_or_init<T: Any + Send + Sync>(&self, init: impl FnOnce() -> T) -> &T {
        let (stored, memo) = self.0.get_or_init(|| (TypeId::of::<T>(), Box::new(init())));
        assert!(*stored == TypeId::of::<T>(), "one memo type per graph");
        // SAFETY: `stored` is the `TypeId` of the boxed value, recorded when it was created and
        // checked just above, so the box holds a `T`. This is `downcast_ref` without its
        // dynamic `type_id` call, which measured about 3% of instructions on call-heavy
        // speed workloads because every graph query reads the memo.
        unsafe { &*(memo.as_ref() as *const (dyn Any + Send + Sync) as *const T) }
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

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Graph {
    pub(crate) nodes: Vec<Node>,
    /// Imported files by the root of the subtree they were grafted as.
    pub(crate) sources: HashMap<NodeId, String>,
    /// Memoized pure functions of the nodes above; see `graph/derived.rs`.
    pub(crate) derived: Derived,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct HelixError {
    /// Stable machine-readable category; the full list is in `LANGUAGE.md`.
    pub kind: String,
    pub(crate) phase: Option<&'static str>,
    pub message: String,
    /// Advisory correction derived from authoritative sources (builtins, lexical scope, std
    /// exports, syntax rules); it never changes the kind, message or blame.
    pub(crate) hint: Option<String>,
    /// The imported file the error lies in; absent for the program itself. `path`, `line` and
    /// `column` are relative to that file.
    pub file: Option<String>,
    pub(crate) reference: Option<Vec<Segment>>,
    pub span: Span,
    /// Plain-value payload attached by user code via `raise`.
    pub data: Option<Value>,
    /// Call sites ordered from the innermost invocation outward.
    pub(crate) calls: Vec<Value>,
    /// Complete original error supplied to a map-form re-raise.
    pub(crate) cause: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Modules {
    pub(crate) linked: HashMap<NodeId, NodeId>,
    pub(crate) policies: HashMap<String, NodeId>,
    pub(crate) roots: HashSet<NodeId>,
    pub(crate) visible_roots: HashSet<NodeId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ready,
    Running,
    Finished,
    Error,
    Signaled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vm {
    pub(crate) promises: Vec<Value>,
    pub(crate) evaluator: Option<Arc<Evaluator>>,
    pub(crate) source_file: Option<PathBuf>,
    pub(crate) status: Status,
    pub(crate) result: Option<Value>,
    pub(crate) error: Option<HelixError>,
    pub(crate) checking: bool,
    pub(crate) errors: Vec<HelixError>,
}

/// The language name of `v`'s type.
pub(crate) fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Integer(_) => "integer",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Boolean(_) => "boolean",
        Value::Array(_) => "list",
        Value::Hash(_) => "map",
        Value::Null => "null",
        Value::Machine(_) => "vm",
        Value::Function(_) => "function",
    }
}

pub(crate) fn string(text: &str) -> Value {
    Value::String(text.into())
}

/// An explicit host request. IDs are local to an immutable machine branch, not global deduplication keys.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectRequest {
    pub id: u64,
    pub operation: String,
    pub payload: Yaml,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_depth: 200,
            max_iterations: 100_000,
            max_work: 2_000_000,
            max_values: 128_000_000,
            max_value_size: crate::model::MAX_VALUE_SIZE,
            max_eval_depth: 512,
        }
    }
}

/// An ordinary embedded Helix function implementing a builtin's pure policy.
pub(crate) struct PolicyCall {
    pub function: &'static str,
    pub args: Vec<Value>,
}
