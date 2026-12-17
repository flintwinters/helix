//! Versioned executable snapshots, separate from lossy inspection documents.
use crate::model::*;
use serde_json::Value as J;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
mod codec;
mod graph;
mod state;
mod yaml;
pub(crate) mod validate;
use codec::{field, keys, Decoder, Encoder, Object, MAX_OBJECTS, R};
pub(crate) use codec::MAX_BYTES;
const VERSION: u64 = 5;

impl Vm {
    /// Save complete execution state without executing it or opening imports.
    pub fn snapshot(&self) -> Result<String, String> {
        let text = crate::emit::document(&to_yaml(&self.snapshot_tree()?)?);
        if text.len() > MAX_BYTES {
            return Err("snapshot exceeds byte budget".into());
        }
        Ok(text)
    }
    /// The snapshot document as a value tree, for embedding in larger durable documents.
    pub(crate) fn snapshot_tree(&self) -> Result<J, String> {
        let mut e = Encoder {
            program: None,
            caller: None,
            objects: BTreeMap::new(),
            identities: HashMap::new(),
            depth: 0,
            units: 0,
        };
        let machine = e.v(&Arc::new(self.clone()))?;
        let doc = serde_json::json!({"format":"helix-execution", "version":VERSION,
            "runtime":env!("CARGO_PKG_VERSION"), "machine":machine, "objects":e.objects});
        if doc.to_string().len() > MAX_BYTES {
            return Err("snapshot exceeds byte budget".into());
        }
        Ok(doc)
    }
    /// Restore a validated snapshot. This never grants permission to perform effects.
    pub fn restore(snapshot: &str) -> Result<Self, String> {
        Self::restore_tree(parse(snapshot)?)
    }
    /// Restore from a snapshot document already parsed into a value tree.
    pub(crate) fn restore_tree(doc: J) -> Result<Self, String> {
        Self::restore_with_programs(doc).map(|(vm, _)| vm)
    }
    /// Restore and also return every linked program the snapshot embeds: all code the machine,
    /// its captured functions and nested machines can ever evaluate.
    pub(crate) fn restore_with_programs(mut doc: J) -> Result<(Self, Vec<Arc<Program>>), String> {
        keys(
            &doc,
            &["format", "version", "runtime", "machine", "objects"],
        )?;
        if field(&doc, "format")?.as_str() != Some("helix-execution")
            || !matches!(field(&doc, "version")?.as_u64(), Some(1..=VERSION))
        {
            return Err("unsupported execution snapshot format/version".into());
        }
        if field(&doc, "runtime")?.as_str() != Some(env!("CARGO_PKG_VERSION")) {
            return Err("unsupported snapshot runtime version".into());
        }
        let version = doc["version"].as_u64().unwrap_or(VERSION);
        if version == 1 {
            let objects = doc["objects"].as_object_mut().ok_or("expected objects map")?;
            for row in objects.values_mut() {
                let kind = row["kind"].as_str().unwrap_or("").to_owned();
                if let Some(value) = row["value"].as_object_mut() {
                    let additions: &[(&str, J)] = match kind.as_str() {
                        "machine" => &[("promises", serde_json::json!([]))],
                        "evaluator" => &[("evaluated", serde_json::json!([])), ("evaluated_units", serde_json::json!(0)), ("evaluated_truncated", serde_json::json!(false))],
                        _ => &[],
                    };
                    for (key, value_to_add) in additions {
                        if value.contains_key(*key) { return Err("version 1 snapshot contains version 2 fields".into()); }
                        value.insert((*key).into(), value_to_add.clone());
                    }
                }
            }
        }
        if version < 3 {
            add_error_hints(&mut doc["objects"])?;
        }
        if version < 4 {
            drop_error_paths(&mut doc["objects"]);
        }
        if version < 5 {
            reject_shared_bindings(&doc["objects"])?;
        }
        let objects = field(&doc, "objects")?
            .as_object()
            .ok_or("expected objects map")?;
        if objects.len() > MAX_OBJECTS {
            return Err("too many snapshot objects".into());
        }
        let mut d = Decoder {
            program: None,
            caller: None,
            objects: objects
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
            completed: HashMap::new(),
            loading: Default::default(),
            references: HashMap::new(),
            depth: 0,
            units: 0,
        };
        let machine: Arc<Vm> = d.v(field(&doc, "machine")?)?;
        machine.verify_promises()?;
        let programs = d.completed.into_values()
            .filter_map(|object| match object { Object::Program(p) => Some(p), _ => None }).collect();
        Ok(((*machine).clone(), programs))
    }
}

/// Parse snapshot text into its value tree within the byte budget, without validating it.
pub(crate) fn parse(snapshot: &str) -> R<J> {
    if snapshot.len() > MAX_BYTES {
        return Err("snapshot exceeds byte budget".into());
    }
    // JSON is a YAML subset; the strict JSON parser is simply the fast path.
    match serde_json::from_str(snapshot) {
        Ok(doc) => Ok(doc),
        Err(_) => yaml::parse(snapshot),
    }
}

/// The snapshot tree is built as JSON values; YAML is its canonical text spelling.
/// Version 3 added `hint` to error records. Earlier errors are exactly the ten-field records
/// below; they gain an absent hint, and a pre-3 record that already has one is rejected.
fn add_error_hints(j: &mut J) -> R<()> {
    const FIELDS: [&str; 10] =
        ["kind", "phase", "message", "file", "path", "reference", "span", "data", "calls", "cause"];
    match j {
        J::Object(map) => {
            if map.contains_key("hint") && FIELDS.iter().all(|f| map.contains_key(*f)) {
                return Err("version 1-2 snapshot contains version 3 error hint".into());
            }
            for value in map.values_mut() {
                add_error_hints(value)?;
            }
            if map.len() == FIELDS.len() && FIELDS.iter().all(|f| map.contains_key(*f)) {
                map.insert("hint".into(), J::Null);
            }
        }
        J::Array(items) => {
            for item in items {
                add_error_hints(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}
/// Version 4 removed the slash-joined `path` from error records; `reference` is the exact
/// location. Earlier records (already carrying `hint`) lose the redundant string.
fn drop_error_paths(j: &mut J) {
    const FIELDS: [&str; 11] =
        ["kind", "phase", "message", "hint", "file", "path", "reference", "span", "data", "calls", "cause"];
    match j {
        J::Object(map) => {
            for value in map.values_mut() {
                drop_error_paths(value);
            }
            if map.len() == FIELDS.len() && FIELDS.iter().all(|f| map.contains_key(*f)) {
                map.remove("path");
            }
        }
        J::Array(items) => items.iter_mut().for_each(drop_error_paths),
        _ => {}
    }
}
/// Version 5 added shared lazy bindings as `ShareBinding` and `SharedBodyEnd` continuations.
/// Earlier evaluators keep plain `BodyEnd`, which still decodes; a pre-5 document naming
/// either new continuation is rejected.
fn reject_shared_bindings(objects: &J) -> R<()> {
    let requests = objects.as_object().into_iter().flat_map(|rows| rows.values())
        .filter(|row| row["kind"] == "evaluator")
        .filter_map(|row| row["value"]["requests"].as_array()).flatten();
    for request in requests {
        if matches!(request["kind"].as_str(), Some("ShareBinding" | "SharedBodyEnd")) {
            return Err("version 1-4 snapshot contains version 5 shared binding".into());
        }
    }
    Ok(())
}
fn to_yaml(j: &J) -> R<yaml_rust2::Yaml> {
    use yaml_rust2::Yaml;
    Ok(match j {
        J::Null => Yaml::Null,
        J::Bool(b) => Yaml::Boolean(*b),
        J::Number(n) => n.as_i64().map(Yaml::Integer).ok_or("snapshot integer exceeds 64 bits")?,
        J::String(s) => Yaml::String(s.clone()),
        J::Array(items) => Yaml::Array(items.iter().map(to_yaml).collect::<R<_>>()?),
        J::Object(map) => Yaml::Hash(
            map.iter()
                .map(|(k, v)| Ok((Yaml::String(k.clone()), to_yaml(v)?)))
                .collect::<R<_>>()?,
        ),
    })
}

