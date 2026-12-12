//! Calls of top-level functions over the pure subset (`Graph::lowerable`) complete in one
//! transition, recursion included. The walk visits exactly the nodes the stepwise engine visits,
//! in its order, against local copies of the budgets, and logs the evidence rows and memo entries
//! it would write. Only a walk that completes applies its totals and log, so the machine at the
//! next transition boundary is the one stepwise evaluation reaches there and exports as the same
//! YAML. A walk that meets an error, a limit, or a dynamic mismatch changes nothing: the stepwise
//! engine evaluates the node and owns every error and trace.
use super::fast::disabled;
use crate::builtins::{self, Evaluation, Form};
use crate::graph::{Site};
use crate::graph::syntax::{Syntax};
use crate::model::{Evaluator, Function, Graph, NodeHash, NodeId, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// An evidence row, and a memo entry for nodes outside every function. A node that finishes
/// repeatedly with one-unit scalars keeps its first and last value: once the row exists, each
/// such write only replaces the row's value (`refresh_flat_row`), so the writes between change
/// nothing observable.
struct Write {
    node: NodeId,
    value: Value,
    last: Option<Value>,
    memo: bool,
}

/// A value that refreshes an existing row in place.
fn flat(value: &Value) -> bool {
    matches!(value, Value::Null | Value::Boolean(_) | Value::Integer(_) | Value::Float(_))
}

struct Walk<'e> {
    ev: &'e Evaluator,
    graph: &'e Graph,
    work: usize,
    values: usize,
    /// Nodes open in `Evaluator::active` at this point of the stepwise evaluation.
    open: usize,
    /// Call-frame depth, as `Evaluator::depth`.
    depth: usize,
    /// Frames created by this walk; inside one, only its own parameters are visible.
    frames: Vec<(NodeId, Vec<Value>)>,
    scopes: usize,
    memo: HashMap<NodeId, Value>,
    log: Vec<Write>,
    /// The entry in `log` that a flat value for a node extends.
    open_rows: HashMap<NodeId, usize, NodeHash>,
}

impl Evaluator {
    /// Evaluate the call at `id` directly. `true` means the answer is set and nothing was pushed.
    /// `evaluate` has charged the node's visit and found no memo entry.
    pub(super) fn lowered_region(&mut self, id: NodeId) -> bool {
        if self.region.is_some() || self.type_time || self.inherited_type_time || disabled()
            || !self.graph().lowerable(id)
        {
            return false;
        }
        let key = (id, if self.in_function(id) { self.depth } else { 0 });
        if self.active.contains(&key) {
            return false;
        }
        let program = self.program.clone();
        let mut walk = Walk {
            ev: self,
            graph: &program.graph,
            work: self.remaining_work,
            values: self.remaining_values,
            open: self.active.len(),
            depth: self.depth,
            frames: Vec::new(),
            scopes: 0,
            memo: HashMap::new(),
            log: Vec::new(),
            open_rows: HashMap::default(),
        };
        let Some(value) = walk.node(id) else { return false };
        let Walk { work, values, scopes, log, .. } = walk;
        self.remaining_work = work;
        self.remaining_values = values;
        self.scopes += scopes;
        for Write { node, value, last, memo } in log {
            self.note_evaluated(node, &value);
            let value = match last {
                Some(last) => {
                    self.note_evaluated(node, &last);
                    last
                }
                None => value,
            };
            if memo {
                self.memo.insert(node, value);
            }
        }
        self.finish(value);
        true
    }
}

impl Walk<'_> {
    /// The stepwise `evaluate` of a node: one unit of work, then the node.
    fn visit(&mut self, id: NodeId) -> Option<Value> {
        self.work = self.work.checked_sub(1)?;
        if self.open >= self.ev.limits.max_eval_depth {
            return None;
        }
        self.node(id)
    }

    fn node(&mut self, id: NodeId) -> Option<Value> {
        if let Syntax::Reference(name) = self.graph.syntax(id) {
            let value = self.parameter(id, name)?;
            self.charge(&value)?;
            return Some(value);
        }
        let local = !self.graph.enclosing_functions(id).is_empty();
        if !local && let Some(value) = self.remembered(id) {
            self.charge(&value)?;
            return Some(value);
        }
        self.open += 1;
        let value = match self.graph.syntax(id) {
            Syntax::Scalar(yaml) => Value::from_yaml(yaml),
            Syntax::Call(items) => self.call(id, items)?,
            _ => return None,
        };
        self.open -= 1;
        self.finish(id, &value, local)?;
        Some(value)
    }

    fn remembered(&self, id: NodeId) -> Option<Value> {
        self.memo.get(&id).or_else(|| self.ev.memo.get(&id)).cloned()
    }

    /// The stepwise `Finish`: the value's charge, its evidence row, and its memo entry.
    fn finish(&mut self, id: NodeId, value: &Value, local: bool) -> Option<()> {
        self.charge(value)?;
        if !local {
            self.memo.insert(id, value.clone());
        }
        if !flat(value) {
            self.open_rows.remove(&id);
        } else if let Some(&entry) = self.open_rows.get(&id) {
            self.log[entry].last = Some(value.clone());
            return Some(());
        } else {
            self.open_rows.insert(id, self.log.len());
        }
        self.log.push(Write { node: id, value: value.clone(), last: None, memo: !local });
        Some(())
    }

    fn charge(&mut self, value: &Value) -> Option<()> {
        let measure = value.measure();
        if !self.ev.admissible(&measure) {
            return None;
        }
        self.values = self.values.checked_sub(measure.units)?;
        Some(())
    }

    /// A parameter of the function whose frame is innermost: this walk's callee, or the
    /// evaluator's environment at the region's root.
    fn parameter(&self, id: NodeId, name: &str) -> Option<Value> {
        let Some(Site::Parameter(function, index)) = self.graph.lexical_site(id, name) else { return None };
        match self.frames.last() {
            Some((owner, args)) => (*owner == function).then(|| args[index].clone()),
            None => self.ev.environment.iter().rev().find(|scope| scope.function == function)
                .map(|scope| scope.args[index].clone()),
        }
    }

    fn call(&mut self, id: NodeId, items: &[NodeId]) -> Option<Value> {
        let operands = &items[1..];
        let Some(descriptor) = self.graph.builtin_call(id) else { return self.apply(id, items) };
        match descriptor.evaluation {
            Evaluation::Form(Form::If) => {
                let condition = self.visit(operands[0])?;
                let chosen = if builtins::boolean(&condition, 0).ok()? { 1 } else { 2 };
                self.visit(operands[chosen])
            }
            _ => {
                let mut values = Vec::with_capacity(operands.len());
                for &operand in operands {
                    values.push(self.visit(operand)?);
                }
                let mut never = |_: builtins::typing::Ask| Err("pending answer".to_string());
                super::atomic::apply_builtin(descriptor.name, &values, &mut never).ok()
            }
        }
    }

    /// The actor form `!call [name, arguments...]`: the function's node is read (and memoized)
    /// as a value, the arguments are evaluated in the caller's frame, then the body in the callee's.
    fn apply(&mut self, id: NodeId, items: &[NodeId]) -> Option<Value> {
        let name = self.graph.identifier(items[0])?;
        let Some(Site::Entry(function)) = self.graph.lexical_site(id, name) else { return None };
        self.function(function)?;
        let mut args = Vec::with_capacity(items.len() - 1);
        for &operand in &items[1..] {
            args.push(self.visit(operand)?);
        }
        if self.depth >= self.ev.limits.max_depth {
            return None;
        }
        self.depth += 1;
        self.scopes += 1;
        self.frames.push((function, args));
        let body = self.graph.call(function)?[2];
        let value = self.visit(body);
        self.frames.pop();
        self.depth -= 1;
        value
    }

    /// Evaluating a top-level `fn` node: its closure, which captures nothing.
    fn function(&mut self, node: NodeId) -> Option<Value> {
        self.work = self.work.checked_sub(1)?;
        if self.open >= self.ev.limits.max_eval_depth {
            return None;
        }
        if let Some(value) = self.remembered(node) {
            self.charge(&value)?;
            return matches!(&value, Value::Function(found) if found.node == node).then_some(value);
        }
        let value = Value::Function(Arc::new(Function {
            program: self.ev.program.clone(),
            node,
            environment: Vec::new(),
        }));
        self.finish(node, &value, false)?;
        Some(value)
    }
}
