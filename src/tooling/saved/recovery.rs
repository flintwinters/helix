//! Shared CLI limits and diagnostics for executable recovery commands.
use std::process::ExitCode;

pub(super) const MAX_STEPS: usize = 2_000_000;

pub(super) fn error(kind: &str, message: &str) -> ExitCode {
    crate::tooling::stream::print_report(&serde_json::json!({"status":"error","errors":[{"kind":kind,"message":message}]}));
    ExitCode::FAILURE
}
