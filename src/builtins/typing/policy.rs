//! The call a policy builtin hands the evaluator in place of a result.
use crate::model::Value;

/// An ordinary embedded Helix function implementing a builtin's pure policy.
pub(crate) struct PolicyCall {
    pub function: &'static str,
    pub args: Vec<Value>,
}
