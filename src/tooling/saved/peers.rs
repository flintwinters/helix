//! CLI formation and restoration of one coordinated promised system.
use crate::{PromisedSystem, Vm, model::Graph};
use std::{collections::BTreeMap, path::Path, process::ExitCode};
use yaml_rust2::Yaml;

use super::recovery::MAX_STEPS;

// The manifest is source input, independently bounded from the saved system format.
const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;

fn load(input: &str, path: &str) -> Result<PromisedSystem, String> {
    let graph = Graph::parse_data(input).map_err(|error| error.message)?;
    let data = graph.data(0).plain_yaml().ok_or("system manifest must be ordinary data")?;
    if data.as_hash().is_none_or(|fields| fields.len() != 1) {
        return Err("system manifest requires exactly participants".into());
    }
    let participants = data["participants"].as_hash().ok_or("participants must map names to source strings")?;
    let promise = Yaml::Hash([
        (Yaml::String("type".into()), Yaml::String("promise".into())),
        (Yaml::String("name".into()), Yaml::String("reversible".into())),
        (Yaml::String("requires".into()), Yaml::Array(vec![Yaml::String("reversible".into())])),
    ].into_iter().collect());
    let mut machines = BTreeMap::new();
    for (name, source) in participants {
        let name = name.as_str().ok_or("participant names must be strings")?;
        let source = source.as_str().ok_or("participant sources must be strings")?;
        let machine = if path == "-" { Vm::load(source) } else { Vm::load_file(source, Path::new(path)) };
        machines.insert(name.to_owned(), machine.with_promise(promise.clone())?);
    }
    PromisedSystem::new(machines)
}

pub fn command(path: &str, restoring: bool, steps: Option<usize>) -> ExitCode {
    let result = (|| -> Result<(PromisedSystem, bool), String> {
        let count = steps.unwrap_or(MAX_STEPS);
        if count > MAX_STEPS { return Err("system transition count exceeds execution budget".into()); }
        let limit = if restoring { crate::vm::peers::MAX_SYSTEM_BYTES as u64 } else { MAX_MANIFEST_BYTES };
        let input = crate::tooling::stream::read_bounded(path, limit)?;
        let mut system = if restoring { PromisedSystem::restore(&input)? } else { load(&input, path)? };
        let mut stopped = false;
        for _ in 0..count {
            match system.advance()? {
                Some(next) => system = next,
                None => { stopped = true; break; }
            }
        }
        Ok((system, stopped))
    })();
    match result {
        Ok((system, stopped)) => {
            if steps.is_some() {
                match system.snapshot() {
                    Ok(snapshot) => {
                        print!("{snapshot}");
                        if system.state()["status"].as_str() == Some("error") { ExitCode::FAILURE }
                        else { ExitCode::SUCCESS }
                    }
                    Err(error) => failure(&error),
                }
            } else {
                let mut state = system.state();
                if !stopped && !system.finished()
                    && let Yaml::Hash(fields) = &mut state {
                        fields.insert(Yaml::String("status".into()), Yaml::String("budget_exhausted".into()));
                    }
                print!("{}", crate::yaml_document(&state));
                if system.finished() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
            }
        }
        Err(error) => failure(&error),
    }
}
fn failure(message: &str) -> ExitCode {
    super::recovery::error("promised_system", message)
}
