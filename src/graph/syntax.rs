//! The single boundary between YAML representation nodes and executable language forms.
//! Presentation style and mapping insertion order never select behavior.
use crate::model::{Graph, Kind, NodeId};
use yaml_rust2::Yaml;

pub(crate) enum Syntax<'a> {
    Scalar(&'a Yaml),
    Sequence(&'a [NodeId]),
    Mapping(&'a [(String, NodeId)]),
    Call(&'a [NodeId]),
    Reference(&'a str),
    Literal(NodeId),
    Invalid(&'static str),
}

/// A node's syntactic class, cached per node by `derived.rs`. Payloads name the child node
/// whose kind the class was decided on, so `syntax` reads slices without repeating key tests.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    Scalar,
    Sequence,
    Mapping,
    /// The `!call` value: a nonempty sequence.
    Call(NodeId),
    /// The `!ref` value: a nonempty string scalar.
    Reference(NodeId),
    Literal(NodeId),
    Invalid(&'static str),
}

/// The three reserved singleton-map forms. Canonical spelling is the tag's (`!call`), which is what
/// tag normalization produces and what paths, inspection and emitted JSON show. The `$` spelling is
/// an accepted alias so JSON source (which cannot carry tags) and older saved states keep their
/// meaning; a map keeps whichever spelling it was written with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Form { Call, Ref, Literal }
impl Form {
    pub(crate) fn of(key: &str) -> Option<Self> {
        match key {
            "!call" | "$call" => Some(Self::Call),
            "!ref" | "$ref" => Some(Self::Ref),
            "!literal" | "$literal" => Some(Self::Literal),
            _ => None,
        }
    }
    /// The form a local tag suffix (`call`, `ref`, `literal`) names.
    pub(crate) fn from_tag(suffix: &str) -> Option<Self> {
        match suffix { "call" => Some(Self::Call), "ref" => Some(Self::Ref), "literal" => Some(Self::Literal), _ => None }
    }
    /// The local tag suffix (`call`, `ref`, `literal`) that writes this form.
    pub(crate) fn tag(self) -> &'static str {
        match self { Self::Call => "call", Self::Ref => "ref", Self::Literal => "literal" }
    }
    /// The map key tag normalization writes.
    pub(crate) fn key(self) -> &'static str {
        match self { Self::Call => "!call", Self::Ref => "!ref", Self::Literal => "!literal" }
    }
}

/// Whether `name` can be written as an actor tag: `!add [1, 2]` is `!call [add, 1, 2]`.
/// The reserved form names stay forms, and the spelling must survive as a YAML tag suffix
/// unchanged as a string (never `true` or `null`), so the formatter and the parser agree on exactly which names this covers.
/// The canonical spelling of a call to the named actor with already-spelled `arguments`.
pub(crate) fn spell_call(name: &str, arguments: &str) -> String {
    match (actor_tag(name), arguments.is_empty()) {
        (true, _) => format!("!{name} [{arguments}]"),
        (false, true) => format!("!call [{name}]"),
        (false, false) => format!("!call [{name}, {arguments}]"),
    }
}

pub(crate) fn actor_tag(name: &str) -> bool {
    Form::from_tag(name).is_none()
        && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && !name.ends_with('.')
        && matches!(infer(name), Yaml::String(_))
}

impl Graph {
    pub(crate) fn syntax(&self, id: NodeId) -> Syntax<'_> {
        match (self.class(id), self.kind(id)) {
            (Class::Scalar, Kind::Scalar { value }) => Syntax::Scalar(value),
            (Class::Sequence, Kind::Seq(items)) => Syntax::Sequence(items),
            (Class::Mapping, Kind::Map(entries)) => Syntax::Mapping(entries),
            (Class::Call(value), _) => match self.kind(value) {
                Kind::Seq(items) => Syntax::Call(items),
                _ => unreachable!("a `!call` class names a sequence"),
            },
            (Class::Reference(value), _) => match self.kind(value) {
                Kind::Scalar { value: Yaml::String(name) } => Syntax::Reference(name),
                _ => unreachable!("a `!ref` class names a string"),
            },
            (Class::Literal(value), _) => Syntax::Literal(value),
            (Class::Invalid(message), _) => Syntax::Invalid(message),
            _ => unreachable!("a node's class is decided from its kind"),
        }
    }

    /// Uncached classification; `derived.rs` memoizes it per node.
    pub(crate) fn classify(&self, id: NodeId) -> Class {
        match self.kind(id) {
            Kind::Scalar { .. } => Class::Scalar,
            Kind::Seq(_) => Class::Sequence,
            Kind::Map(entries) => {
                if let [(key, value)] = entries.as_slice() {
                    match Form::of(key) {
                        Some(Form::Call) => {
                            return match self.kind(*value) {
                                Kind::Seq(items) if !items.is_empty() => Class::Call(*value),
                                _ => Class::Invalid("!call requires a nonempty sequence"),
                            };
                        }
                        Some(Form::Ref) => {
                            return match self.kind(*value) {
                                Kind::Scalar {
                                    value: Yaml::String(name),
                                    ..
                                } if !name.is_empty() => Class::Reference(*value),
                                _ => Class::Invalid("!ref requires a nonempty string"),
                            };
                        }
                        Some(Form::Literal) => return Class::Literal(*value),
                        None => {}
                    }
                }
                Class::Mapping
            }
        }
    }

    pub(crate) fn call(&self, id: NodeId) -> Option<&[NodeId]> {
        match self.syntax(id) {
            Syntax::Call(items) => Some(items),
            _ => None,
        }
    }

    /// The semantic parent skips the sequence carrying a call's operands.
    pub(crate) fn lexical_parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.parent(id)?;
        if let Some(wrapper) = self.parent(parent) {
            // A call wrapper has exactly one child, its operand sequence.
            if self.call(wrapper).is_some() {
                return Some(wrapper);
            }
        }
        Some(parent)
    }
}

/// YAML 1.2 core-schema inference for plain scalars (floats are kept verbatim as `Real`).
pub(crate) fn infer(text: &str) -> Yaml {
    match text {
        "" | "~" | "null" | "Null" | "NULL" => Yaml::Null,
        "true" | "True" | "TRUE" => Yaml::Boolean(true),
        "false" | "False" | "FALSE" => Yaml::Boolean(false),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" | "-.inf" | "-.Inf" | "-.INF"
        | ".nan" | ".NaN" | ".NAN" => Yaml::BadValue,
        _ => {
            if let Some(digits) = text.strip_prefix("0x")
                && !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_hexdigit()) {
                    return i64::from_str_radix(digits, 16)
                        .map(Yaml::Integer)
                        .unwrap_or(Yaml::BadValue);
                }
            if let Some(digits) = text.strip_prefix("0o")
                && !digits.is_empty() && digits.bytes().all(|c| (b'0'..=b'7').contains(&c)) {
                    return i64::from_str_radix(digits, 8)
                        .map(Yaml::Integer)
                        .unwrap_or(Yaml::BadValue);
                }
            let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
            if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
                return text
                    .parse::<i64>()
                    .map(Yaml::Integer)
                    .unwrap_or(Yaml::BadValue);
            }
            if let Ok(value) = text.parse::<f64>()
                && text.bytes().any(|b| b.is_ascii_digit()) {
                    return if value.is_finite() {
                        Yaml::Real(text.to_string())
                    } else {
                        Yaml::BadValue
                    };
                }
            Yaml::String(text.to_string())
        }
    }
}
