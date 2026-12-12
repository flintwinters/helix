//! The written type notation of builtin `types` and type annotations: a name, an application
//! such as `list_of(string)`, other source text, or the query wildcard `_`. `read` turns builtin
//! notation into checker types through the authoritative descriptor parser.
use super::construct::descriptor as describe;
use super::ty::Ty;
use crate::model::string as s;
use crate::value::Value;
use std::fmt;

/// A type annotation as written: a name, an application such as `list_of(string)`, other source
/// text, or the query wildcard `_`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Written {
    Any,
    Name(String),
    App(String, Vec<Written>),
    Source(String),
}


impl Written {
    /// `list_of(string)`, `string` or `_`; arguments are separated by commas.
    pub(crate) fn parse(text: &str) -> Result<Written, String> {
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        let ty = Self::parse_at(&chars, &mut at)?;
        match chars.get(at..).filter(|rest| !rest.is_empty()) {
            None => Ok(ty),
            Some(rest) => Err(format!("unexpected `{}` after the type", rest.iter().collect::<String>())),
        }
    }

    fn parse_at(chars: &[char], at: &mut usize) -> Result<Written, String> {
        let skip = |at: &mut usize| while chars.get(*at).is_some_and(|c| c.is_whitespace()) { *at += 1 };
        skip(at);
        let start = *at;
        while chars.get(*at).is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | ':')) {
            *at += 1;
        }
        let name: String = chars[start..*at].iter().collect();
        if name.is_empty() {
            return Err("expected a type name".into());
        }
        skip(at);
        if chars.get(*at) != Some(&'(') {
            return Ok(if name == "_" { Written::Any } else { Written::Name(name) });
        }
        *at += 1;
        let mut args = Vec::new();
        loop {
            args.push(Self::parse_at(chars, at)?);
            skip(at);
            match chars.get(*at) {
                Some(',') => *at += 1,
                Some(')') => {
                    *at += 1;
                    return Ok(Written::App(name, args));
                }
                _ => return Err(format!("`{name}(` is not closed; separate arguments with `,` and end with `)`")),
            }
        }
    }
}

impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Written::Any => f.write_str("_"),
            Written::Name(name) | Written::Source(name) => f.write_str(name),
            Written::App(head, args) => {
                write!(f, "{head}(")?;
                for (i, arg) in args.iter().enumerate() {
                    write!(f, "{}{arg}", if i == 0 { "" } else { ", " })?;
                }
                f.write_str(")")
            }
        }
    }
}

/// The descriptor of a constructor whose arguments are all types, as std/type_descriptor.yaml
/// builds it; annotations and builtin prototypes share it and supply argument `i` their own way.
/// `None` when `head` is no such constructor at this arity, or an argument has no descriptor.
pub(crate) fn structural(head: &str, count: usize, mut arg: impl FnMut(usize) -> Option<Value>) -> Option<Value> {
    let mut all = || (0..count).map(&mut arg).collect::<Option<Vec<_>>>().map(|args| Value::Array(args.into()));
    Some(match (head, count) {
        ("list_of", 1) => describe("list", [("of", arg(0)?)]),
        ("map_of", 1) => describe("map", [("of", arg(0)?)]),
        ("map_of", 2) => describe("map", [("of", arg(0)?), ("keys", arg(1)?)]),
        ("optional", 1) => describe("optional", [("of", arg(0)?)]),
        ("union", 1..) => describe("union", [("of", all()?)]),
        ("intersection", 1..) => describe("intersection", [("of", all()?)]),
        ("tuple_of", _) => describe("tuple", [("of", all()?)]),
        _ => return None,
    })
}

/// The checker type a builtin's written type denotes; `None` when the text is not notation.
pub(crate) fn read(text: &str) -> Option<Ty> {
    Written::parse(text).ok().and_then(|written| Ty::parse(&descriptor(&written)).ok())
}

fn descriptor(written: &Written) -> Value {
    match written {
        Written::Name(name) if name == "number" => describe("union", [("of", Value::Array(vec![s("integer"), s("float")].into()))]),
        // Type descriptors are ordinary values of several shapes.
        Written::Name(name) if name == "type" => s("any"),
        Written::Name(name) => s(name),
        Written::Any => s("any"),
        Written::App(head, args) => structural(head, args.len(), |i| Some(descriptor(&args[i])))
            .unwrap_or_else(|| panic!("builtin type `{written}` has no type descriptor")),
        other => panic!("builtin type `{other}` has no type descriptor"),
    }
}
