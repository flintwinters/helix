//! Types, shapes and realization: the builtins that treat types as values. `ty` is the algebra
//! (parse, check, subtype, literal coverage), `promise` the descriptor queries, `construct` the
//! constructors and reflection, `shape` parent merging, and
//! `machine` comparison of a realized shape with observed state.

mod shape;
mod construct;
mod machine;
pub(crate) mod promise;
mod ty;
mod notation;
mod policy;
pub(crate) use notation::{read, structural, Written};
pub(crate) use policy::PolicyCall;

use crate::value::Value;

use super::fault::Fault;
pub use construct::refine;
pub(crate) use construct::{descriptor as describe, function_type};
pub(crate) use ty::{Field, Ty};
pub use ty::{is_primitive, primitives, violations, Ask, Pred, Violation};

pub(super) fn apply(actor: &str, args: &[Value], pred: &mut Pred) -> Result<Value, Fault> {
    match actor {
        "promise" | "with_promise" => construct::promise(actor, args),
        "shape" | "extend" | "from_parents" | "realize" | "open_fields" | "constrain" => shape::apply(actor, args, pred),
        "drift" | "converge" => unreachable!("machine policy is scheduled by the evaluator"),
        _ => construct::apply(actor, args, pred),
    }
}

pub(super) fn prepare(actor: &str, args: &[Value], pred: &mut Pred) -> Result<Option<PolicyCall>, Fault> {
    match actor {
        "drift" | "converge" => machine::prepare(actor, args).map(Some),
        _ => construct::prepare(actor, args, pred),
    }
}
