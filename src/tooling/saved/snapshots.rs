//! Disk execution checkpoints. Ordinary recovery and inspection keep their own formats.
use crate::{Status, Vm};
use std::{path::Path, process::ExitCode};

// Independent CLI input contracts; neither is a machine snapshot format limit.
const MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_OUTCOME_BYTES: u64 = 32 * 1024 * 1024;

/// `effects`, when saving, attaches a promise permitting only those operations (comma-separated;
/// empty forbids all), which admission, restoration and every transition then enforce.
pub fn command(path: &str, restoring: bool, steps: Option<usize>, effects: Option<&str>) -> ExitCode {
    let result = (|| -> Result<Vm, String> {
        let limit = if restoring { crate::snapshot::MAX_BYTES as u64 } else { MAX_SOURCE_BYTES };
        let input = crate::tooling::stream::read_bounded(path, limit)?;
        let mut vm = if restoring {
            Vm::restore(&input)?
        } else if path == "-" {
            Vm::load(&input)
        } else {
            Vm::load_file(&input, Path::new(path))
        };
        if let Some(effects) = effects {
            vm = vm.with_promise(super::dependencies::promise(effects))?;
        }
        if let Some(steps) = steps {
            if steps > super::recovery::MAX_STEPS {
                return Err("snapshot transition count exceeds execution budget".into());
            }
            for _ in 0..steps {
                if !matches!(vm.status(), Status::Ready | Status::Running) {
                    break;
                }
                vm = vm.step();
            }
        } else {
            vm.run();
        }
        Ok(vm)
    })();
    match result {
        Ok(vm) => {
            if steps.is_some() {
                match vm.snapshot() {
                    Ok(text) => print!("{text}"),
                    Err(e) => return error(&e),
                }
            } else {
                print!("{}", vm.state_string());
            }
            if vm.status() == Status::Error
                || (steps.is_none() && vm.status() != Status::Finished)
            {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => error(&e),
    }
}
fn error(message: &str) -> ExitCode {
    super::recovery::error("snapshot", message)
}

/// Record an independently observed outcome; no effect is performed here.
pub fn reconcile(path: &str, outcome_path: &str) -> ExitCode {
    let result = (|| -> Result<(), String> {
        let text = crate::tooling::stream::read_bounded(outcome_path, MAX_OUTCOME_BYTES)?;
        let graph = crate::model::Graph::parse_data(&text).map_err(|e| e.message)?;
        let data = graph
            .data(0)
            .plain_yaml()
            .ok_or("outcome must be ordinary data")?;
        let request = &data["request"];
        let expected = crate::EffectRequest {
            id: request["id"]
                .as_i64()
                .filter(|id| *id > 0)
                .ok_or("expected positive request id")? as u64,
            operation: request["operation"]
                .as_str()
                .ok_or("expected request operation")?
                .into(),
            payload: request["payload"].clone(),
        };
        if matches!(expected.payload, yaml_rust2::Yaml::BadValue) {
            return Err("missing request payload".into());
        }
        let outcome = &data["outcome"];
        if outcome.as_hash().is_none_or(|h| h.len() != 1) {
            return Err("outcome requires exactly one ok or error field".into());
        }
        let reply = if !matches!(outcome["ok"], yaml_rust2::Yaml::BadValue) {
            Ok(outcome["ok"].clone())
        } else {
            Err((
                outcome["error"]["kind"]
                    .as_str()
                    .ok_or("expected error kind")?
                    .into(),
                outcome["error"]["message"]
                    .as_str()
                    .ok_or("expected error message")?
                    .into(),
            ))
        };
        crate::vm::effects::durable::Checkpoint::reconcile(Path::new(path), &expected, reply)
    })();
    match result {
        Ok(()) => {
            crate::tooling::stream::print_report(&serde_json::json!({"status":"reconciled"}));
            ExitCode::SUCCESS
        }
        Err(e) => error(&e),
    }
}

/// Read-only operational view; inspection neither resumes nor reconciles effects.
pub fn checkpoint(path: &str) -> ExitCode {
    match crate::vm::effects::durable::Checkpoint::inspect(Path::new(path)) {
        Ok(report) => {
            print!("{}", crate::emit::document(&report));
            ExitCode::SUCCESS
        }
        Err(message) => error(&message),
    }
}

/// Explicit acknowledgement of independently established target quiescence.
pub fn target_release(path: &str) -> ExitCode {
    match crate::vm::effects::locks::TargetGuard::acknowledge(Path::new(path)) {
        Ok(()) => { println!("status: released"); ExitCode::SUCCESS }
        Err(message) => error(&message),
    }
}
