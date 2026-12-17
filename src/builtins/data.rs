//! Data interchange actors share string-input and ordinary-data output boundaries.
use super::fault::Fault;
use crate::{emit, value::Value};

mod csv;
mod json;

pub(super) fn apply(actor: &str, value: &Value) -> Result<Value, Fault> {
    match actor {
        "yaml_dump" | "json_dump" => {
            let data = value
                .plain_yaml()
                .ok_or_else(|| Fault::expected(0, "ordinary data", value))?;
            if actor == "yaml_dump" {
                Ok(Value::String(emit::document(&data).into()))
            } else {
                emit::json_document(&data)
                    .map(|text| Value::String(text.into()))
                    .map_err(|message| Fault::at(0, "type", message.into()))
            }
        }
        _ => {
            let Value::String(text) = value else {
                return Err(Fault::expected(0, "string", value));
            };
            match actor {
                "json_parse" => json::parse(text),
                "csv_parse" => csv::parse(text),
                _ => unreachable!("data conversion actor"),
            }
        }
    }
}
