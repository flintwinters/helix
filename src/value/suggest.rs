//! Correction hints for absent members and misspelled names, derived only from the values and
//! candidates at hand. Hints are advisory; they never change an error's kind, message or blame.

use crate::graph::syntax;
use crate::model::{Hash, Value};

/// The member names of a map value, or the type name of anything else.
pub(crate) fn members_of(value: &Value) -> Result<Vec<String>, &'static str> {
    match value {
        Value::Hash(map) => Ok(keys(map)),
        other => Err(other.type_name()),
    }
}

/// Why selecting `member` below `written`, whose members are `found`, failed.
pub(crate) fn missing_member(written: &str, found: Result<Vec<String>, &str>, member: &str) -> String {
    let keys = match found {
        Ok(keys) => keys,
        Err(type_name) => return format!("`{written}` is {}, not a map, so it has no member `{member}`", article(type_name)),
    };
    match nearest(member, keys.iter().map(String::as_str)) {
        Some(nearest) => format!("`{written}` has no member `{member}`; did you mean `{written}.{nearest}`?"),
        None => format!("`{written}` has no member `{member}`; {}", members(written, &keys)),
    }
}

/// A correction for reading the absent `key` from `map` with `get`.
pub(crate) fn missing_key(map: &Hash, key: &str) -> String {
    let keys = keys(map);
    let tolerate = "pass a default as the third argument to tolerate absence";
    match nearest(key, keys.iter().map(String::as_str)) {
        Some(nearest) => format!("did you mean `{nearest}`? Otherwise {tolerate}"),
        None => format!("{}; {tolerate}", members("the map", &keys)),
    }
}

/// Why a call head written as `written` that evaluated to the non-function `value` cannot be called.
pub(crate) fn not_callable(written: Option<&str>, value: &Value) -> Option<String> {
    let (Some(written), Value::Hash(map)) = (written, value) else {
        return None;
    };
    let keys = keys(map);
    let function = keys.iter().find(|key| {
        matches!(map.get(&Value::String(key.as_str().into())), Some(Value::Function(_)))
    });
    let correction = function.map_or_else(
        || "select a function as the call actor".to_string(),
        |key| format!("call one of its function members as `{}`", syntax::spell_call(&format!("{written}.{key}"), "...")),
    );
    Some(format!("`{written}` is a map; {correction}; {}", members(written, &keys)))
}

fn keys(map: &Hash) -> Vec<String> {
    map.keys().filter_map(|key| match key {
        Value::String(key) => Some(key.to_string()),
        _ => None,
    }).collect()
}

/// A bounded listing of a map's members.
fn members(written: &str, keys: &[String]) -> String {
    const SHOWN: usize = 12;
    match keys.len() {
        0 => format!("`{written}` is empty"),
        n if n <= SHOWN => format!("members: {}", keys.join(", ")),
        n => format!("members: {}, … ({} more)", keys[..SHOWN].join(", "), n - SHOWN),
    }
}

fn article(noun: &str) -> String {
    let an = noun.starts_with(['a', 'e', 'i', 'o', 'u']);
    format!("{} {noun}", if an { "an" } else { "a" })
}

/// The closest candidate within a third of the name's length, first one on ties.
pub(crate) fn nearest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let limit = (name.chars().count() / 3).max(1);
    candidates
        .into_iter()
        .filter(|candidate| *candidate != name)
        .map(|candidate| (distance(name, candidate), candidate))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, candidate)| candidate)
}

/// Edit distance over characters where an adjacent transposition counts as one edit
/// (optimal string alignment), so `prot` is one edit from `port`.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}
