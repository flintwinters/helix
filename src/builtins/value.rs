//! Value inspection shared by every builtin family: type names, numeric views and equality.

use crate::value::{Value};

/// Structural equality; numbers compare by value across `int` and `float`.
pub(super) fn equal(a: &Value, b: &Value) -> bool {
    a == b
}

pub(super) fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Float(value) => Some(*value),
        _ => None,
    }
}

/// The type of `v` with a bounded excerpt of it, for expected-versus-actual messages.
pub(crate) fn described(v: &Value) -> String {
    match v {
        Value::Null | Value::Function(_) | Value::Machine(_) => v.type_name().into(),
        other => format!("{} {}", other.type_name(), crate::emit::excerpt(other, 60)),
    }
}

/// Runtime functions are a distinct variant; data can never forge one by its list shape.
pub fn is_function(value: &Value) -> bool {
    matches!(value, Value::Function(_))
}
