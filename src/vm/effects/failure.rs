//! Shared host-boundary failures and payload bounds use the VM effect-reply contract.
use std::io::Read;
use yaml_rust2::Yaml;
pub(super) type Reply = Result<yaml_rust2::Yaml, Failure>;
pub(super) type Failure = (String, String);
pub(super) fn fault(kind: &str, message: &str) -> Failure { (kind.into(), message.into()) }
pub(super) fn io_fault(error: impl std::fmt::Display) -> Failure { fault("io", &error.to_string()) }

/// Byte ceiling on effect text in either direction: file, stdin/stdout and command stdin/output text,
/// HTTP request and response bodies, SQLite results and secret sources. Every such text reaches the
/// program inside one effect record, which must fit one runtime value, so larger text could only be
/// fetched and then discarded; the record's own overhead can still exceed the budget (`limit`).
pub(super) const LIMIT: usize = crate::model::MAX_VALUE_SIZE;
pub(super) fn oversized(what: &str) -> Failure {
    fault("resource", &format!("{what} exceeds the {LIMIT}-byte effect limit (the runtime value budget)"))
}

/// An operation whose optional host library was not compiled in; the fix is a build choice, never source.
#[cfg(any(not(feature = "http"), not(feature = "sqlite")))]
pub(super) fn unavailable(feature: &str, operation: &str) -> Failure {
    fault("effect", &format!("effect `{operation}` needs the `{feature}` library, which this build omits; rebuild with `--features {feature}`"))
}
pub(super) fn text(value: &Yaml) -> Result<&str, Failure> { value.as_str().ok_or_else(|| fault("type", "effect payload must be a string")) }
pub(super) fn read_text(reader: impl Read) -> Result<String, Failure> {
    let mut bytes = Vec::new();
    reader.take((LIMIT + 1) as u64).read_to_end(&mut bytes).map_err(io_fault)?;
    if bytes.len() > LIMIT { return Err(oversized("effect input")); }
    String::from_utf8(bytes).map_err(io_fault)
}
