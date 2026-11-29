//! Strings, lists and maps. All operations are pure: they return a new value.
//! Strings index by character; maps have string keys and canonical key order.

use crate::value::Value;

use super::fault::Fault;
use super::value::equal;

pub(super) fn apply(actor: &str, args: &[Value]) -> Result<Value, Fault> {
    match actor {
        "list" => Ok(Value::Array(args.to_vec().into())),
        "dict" => dict(args),
        "len" => len(&args[0]),
        "concat" => concat(args),
        "text_split" => text_split(args),
        "text_join" => text_join(args),
        "text_repeat" => text_repeat(args),
        "text_starts_with" => text_starts_with(args),
        "slice" => slice(args),
        "get" => get(args),
        "set" => set(args),
        "append" => append(args),
        "keys" => keys(&args[0]),
        "values" => values(&args[0]),
        "duplicates" => duplicates(&args[0]),
        "has" => has(args),
        _ => unreachable!("`{actor}` is not a collection builtin"),
    }
}

/// A non-negative position as `usize`.
fn index(args: &[Value], at: usize) -> Result<usize, Fault> {
    match &args[at] {
        Value::Integer(i) => usize::try_from(*i).map_err(|_| Fault::at(at, "range", format!("index {i} is negative"))),
        other => Err(Fault::expected(at, "integer", other)),
    }
}

fn key(args: &[Value], at: usize) -> Result<&Value, Fault> {
    match &args[at] {
        key @ Value::String(_) => Ok(key),
        other => Err(Fault::expected(at, "string key", other)),
    }
}

fn len(value: &Value) -> Result<Value, Fault> {
    let n = match value {
        Value::String(s) => s.chars().count(),
        Value::Array(v) => v.len(),
        Value::Hash(h) => h.len(),
        other => return Err(Fault::expected(0, "string, list or map", other)),
    };
    Ok(Value::Integer(n as i64))
}

fn string(args: &[Value], at: usize) -> Result<&str, Fault> {
    match &args[at] {
        Value::String(text) => Ok(text),
        other => Err(Fault::expected(at, "string", other)),
    }
}

fn text_split(args: &[Value]) -> Result<Value, Fault> {
    let source = string(args, 0)?;
    let separator = string(args, 1)?;
    if separator.is_empty() {
        return Err(Fault::at(1, "range", "split separator must not be empty".into()));
    }
    if separator.chars().take(1025).count() > 1024 {
        return Err(Fault::at(1, "range", "split separator must be at most 1024 characters".into()));
    }
    let mut fields = Vec::new();
    for field in source.split(separator) {
        if fields.len() == crate::model::MAX_NODES - 1 {
            return Err(Fault::whole("limit", format!("value exceeds {} nodes", crate::model::MAX_NODES)));
        }
        fields.push(Value::String(field.to_owned()));
    }
    Ok(Value::Array(fields.into()))
}

fn text_join(args: &[Value]) -> Result<Value, Fault> {
    let Value::Array(parts) = &args[0] else {
        return Err(Fault::expected(0, "list of strings", &args[0]));
    };
    let separator = string(args, 1)?;
    let limit = crate::model::MAX_VALUE_SIZE;
    let mut joined = String::new();
    for (index, part) in parts.iter().enumerate() {
        let Value::String(part) = part else {
            return Err(Fault::expected(0, "list of strings", &args[0]));
        };
        let prefix = if index == 0 { "" } else { separator };
        if joined.len() + prefix.len() + part.len() >= limit {
            return Err(Fault::whole("limit", format!("value exceeds {limit} units")));
        }
        joined.push_str(prefix);
        joined.push_str(part);
    }
    Ok(Value::String(joined))
}

fn text_repeat(args: &[Value]) -> Result<Value, Fault> {
    let text = string(args, 0)?;
    let count = index(args, 1)?;
    let limit = crate::model::MAX_VALUE_SIZE;
    if text.len().checked_mul(count).is_none_or(|size| size >= limit) {
        return Err(Fault::whole("limit", format!("value exceeds {limit} units")));
    }
    Ok(Value::String(text.repeat(count)))
}

fn text_starts_with(args: &[Value]) -> Result<Value, Fault> {
    let text = string(args, 0)?;
    let prefix = string(args, 1)?;
    let start = if args.len() == 3 { index(args, 2)? } else { 0 };
    let tail = if text.is_ascii() {
        text.get(start..)
    } else {
        text.char_indices().map(|(offset, _)| offset)
            .chain(std::iter::once(text.len()))
            .nth(start)
            .map(|offset| &text[offset..])
    };
    Ok(Value::Boolean(tail.is_some_and(|tail| tail.starts_with(prefix))))
}

/// All arguments must be strings, or all lists.
fn concat(args: &[Value]) -> Result<Value, Fault> {
    match &args[0] {
        Value::String(_) => {
            let mut out = String::new();
            for (i, arg) in args.iter().enumerate() {
                match arg {
                    Value::String(s) => out.push_str(s),
                    other => return Err(Fault::expected(i, "string", other)),
                }
            }
            Ok(Value::String(out))
        }
        Value::Array(_) => {
            let mut out = Vec::new();
            for (i, arg) in args.iter().enumerate() {
                match arg {
                    Value::Array(v) => out.extend(v.iter().cloned()),
                    other => return Err(Fault::expected(i, "list", other)),
                }
            }
            Ok(Value::Array(out.into()))
        }
        other => Err(Fault::expected(0, "string or list", other)),
    }
}

/// `[slice, x, start, end]`: the half-open range `start..end`.
fn slice(args: &[Value]) -> Result<Value, Fault> {
    let bounds = |len: usize| {
        let (start, end) = (index(args, 1)?, index(args, 2)?);
        if start <= end && end <= len {
            Ok((start, end))
        } else {
            let fault = Fault::at(if end > len { 2 } else { 1 }, "range", format!("slice {start}..{end} is out of range for length {len}"));
            let hint = if start > end {
                "the start index must be at or before the end index"
            } else if matches!(&args[0], Value::String(_)) {
                "guard the range with len; to test a literal prefix at an offset use `!call [text_starts_with, text, prefix, start]`"
            } else {
                "guard the range with len; for up to n list elements use `helix std list.take`"
            };
            Err(fault.with_hint(hint.into()))
        }
    };
    match &args[0] {
        Value::String(s)=>{
            if s.is_ascii() {let (start,end)=bounds(s.len())?;return Ok(Value::String(s[start..end].to_owned()));}
            let (start,end)=bounds(s.chars().count())?;
            let mut offsets=s.char_indices().map(|(byte,_)|byte).chain(std::iter::once(s.len()));
            let first=offsets.nth(start).expect("validated character boundary");
            let last=if start==end {first} else {offsets.nth(end-start-1).expect("validated character boundary")};
            Ok(Value::String(s[first..last].to_owned()))
        }
        Value::Array(v) => {
            let (start, end) = bounds(v.len())?;
            Ok(Value::Array(v[start..end].to_vec().into()))
        }
        other => Err(Fault::expected(0, "string or list", other)),
    }
}

/// `[get, x, key]` or `[get, x, key, default]`; without a default a missing entry is a `missing` error.
fn get(args: &[Value]) -> Result<Value, Fault> {
    let found = match &args[0] {
        Value::Array(v) => v.get(index(args, 1)?),
        Value::Hash(h) => h.get(key(args, 1)?),
        other => return Err(Fault::expected(0, "list or map", other)),
    };
    match (found, args.get(2)) {
        (Some(value), _) => Ok(value.clone()),
        (None, Some(default)) => Ok(default.clone()),
        (None, None) => Err(match (&args[0], &args[1]) {
            (Value::Hash(map), Value::String(k)) => Fault::at(1, "missing", format!("map has no key `{k}`"))
                .with_hint(crate::graph::missing_key(map, k)),
            (Value::Array(v), Value::Integer(i)) => Fault::at(1, "missing", format!("index {i} is out of range for a list of length {}", v.len()))
                .with_hint("pass a default as the third argument to tolerate absence".into()),
            _ => Fault::at(1, "missing", "no such entry".to_string()),
        }),
    }
}

/// `[set, x, key, value]`: replaces an existing list index or inserts/replaces a map key.
fn set(args: &[Value]) -> Result<Value, Fault> {
    match &args[0] {
        Value::Array(v) => {
            let at = index(args, 1)?;
            let mut out = v.clone();
            *out.get_mut(at).ok_or_else(|| Fault::at(1, "range", format!("index {at} is out of range for length {}", v.len())))? = args[2].clone();
            Ok(Value::Array(out.into()))
        }
        Value::Hash(h) => {
            // Replacing an existing key keeps its position; `insert` alone would move it to the end.
            let mut out = h.clone();
            let k = key(args, 1)?;
            match out.get_mut(k) {
                Some(slot) => *slot = args[2].clone(),
                None => drop(out.insert(k.clone(), args[2].clone())),
            }
            Ok(Value::Hash(out))
        }
        other => Err(Fault::expected(0, "list or map", other)),
    }
}

fn append(args: &[Value]) -> Result<Value, Fault> {
    match &args[0] {
        Value::Array(v) => Ok(Value::Array(v.iter().chain(&args[1..]).cloned().collect())),
        other => Err(Fault::expected(0, "list", other)),
    }
}

fn keys(value: &Value) -> Result<Value, Fault> {
    match value {
        Value::Hash(h) => Ok(Value::Array(h.keys().cloned().collect())),
        other => Err(Fault::expected(0, "map", other)),
    }
}

/// Map: key present. List: element present (by `eq`). String: substring present.
fn has(args: &[Value]) -> Result<Value, Fault> {
    let found = match (&args[0], &args[1]) {
        (Value::Hash(h), key @ Value::String(_)) => h.contains_key(key),
        (Value::Hash(_), other) => return Err(Fault::expected(1, "string key", other)),
        (Value::Array(v), needle) => v.iter().any(|element| equal(element, needle)),
        (Value::String(s), Value::String(needle)) => s.contains(needle.as_str()),
        (Value::String(_), other) => return Err(Fault::expected(1, "string", other)),
        (other, _) => return Err(Fault::expected(0, "string, list or map", other)),
    };
    Ok(Value::Boolean(found))
}

fn values(value: &Value) -> Result<Value, Fault> {
    match value {
        Value::Hash(h) => Ok(Value::Array(h.values().cloned().collect())),
        other => Err(Fault::expected(0, "map", other)),
    }
}

/// Each element that occurs more than once (by `eq`), listed once, in order of first repetition.
fn duplicates(value: &Value) -> Result<Value, Fault> {
    let Value::Array(items) = value else { return Err(Fault::expected(0, "list", value)) };
    let mut repeated: Vec<Value> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if items[..i].iter().any(|earlier| equal(earlier, item)) && !repeated.iter().any(|seen| equal(seen, item)) {
            repeated.push(item.clone());
        }
    }
    Ok(Value::Array(repeated.into()))
}

/// `[dict, key, value, key, value, ...]`: a map whose keys and values are evaluated expressions.
fn dict(args: &[Value]) -> Result<Value, Fault> {
    if args.len() % 2 != 0 {
        return Err(Fault::whole("arity", "`dict` takes alternating keys and values".into()));
    }
    let mut out = crate::value::Hash::new();
    for (i, pair) in args.chunks_exact(2).enumerate() {
        let key = key(args, 2 * i)?;
        out.insert(key.clone(), pair[1].clone());
    }
    Ok(Value::Hash(out))
}
