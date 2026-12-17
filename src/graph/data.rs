//! Data-only YAML conversion using the same syntax and emitter as persisted VM state.

use crate::value::Value;

use crate::emit;
use crate::model::{Graph, ROOT};

use crate::builtins::fault::Fault;

/// `yaml_parse`: strict YAML text to ordinary data through the program reader.
pub(crate) fn parse(text: &str) -> Result<Value, Fault> {
    let graph = Graph::parse_data(source(text)?).map_err(|error| {
        Fault::at(
            0,
            "parse",
            format!(
                "{} (YAML line {}, column {})",
                error.message, error.span.line, error.span.col
            ),
        )
    })?;
    Ok(graph.data(ROOT))
}

/// yaml-rust2 leaves BOM handling and printable-input validation to its caller.
/// Escaped controls remain valid: only literal characters in the source are checked.
fn source(text: &str) -> Result<&str, Fault> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let (mut line, mut column, mut carriage_return) = (1, 1, false);
    for ch in text.chars() {
        if !emit::is_printable(ch) {
            return Err(Fault::at(
                0,
                "parse",
                format!(
                    "non-printable character U+{:04X} (YAML line {line}, column {column})",
                    ch as u32
                ),
            ));
        }
        match ch {
            '\r' => {
                line += 1;
                column = 1;
            }
            '\n' => {
                if !carriage_return {
                    line += 1;
                }
                column = 1;
            }
            _ => column += 1,
        }
        carriage_return = ch == '\r';
    }
    Ok(text)
}
