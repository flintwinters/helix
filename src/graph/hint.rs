//! Correction hints for rejected names, derived only from authoritative sources: the builtin
//! registry, lexical scope and the standard library's exports. Hints are advisory; they never
//! change an error's kind, message or blame.

use crate::model::{Graph, NodeId};
use crate::model::HelixError;
use crate::value::nearest;
use crate::{builtins, library};

impl Graph {
    /// An `unbound` error for `name` written at `id`, naming the likely correction.
    pub(crate) fn unbound(&self, id: NodeId, name: &str, actor: bool) -> HelixError {
        let role = if actor { "actor" } else { "symbol" };
        self.error(id, "unbound", format!("unbound {role} `{name}`")).with_hint(self.unbound_hint(id, name, actor))
    }

    fn unbound_hint(&self, id: NodeId, name: &str, actor: bool) -> Option<String> {
        let (head, member) = match name.split_once('.') {
            Some((head, member)) => (head, Some(member)),
            None => (name, None),
        };
        if let Some(entry) = member.is_none().then(|| self.own_entry(id, head)).flatten() {
            return Some(format!(
                "this reference is inside the value of the field `{head}` at line {line}, which cannot read itself, and no enclosing scope declares `{head}`; rename the field or bind the outer value under another name",
                line = self.span(entry).line,
            ));
        }
        if let Some(function) = self.foreign_parameter(id, head) {
            return Some(format!(
                "`{head}` is a parameter of the function at line {line}, visible only inside that function's body; pass the value as an argument here or move this expression into that body",
                line = self.span(function).line,
            ));
        }
        let mut hints = Vec::new();
        if let (false, None, Some(found)) = (actor, member, builtins::descriptor(name)) {
            let params = parameters(found);
            hints.push(format!(
                "`{name}` is a builtin actor, not a value: call it as `!call [{name}, {signature}]`, or wrap it to pass it as a function: `!call [fn, [{list}], !call [{name}, {args}]]`",
                signature = found.signature,
                list = params.join(", "),
                args = params.iter().map(|p| format!("!ref {p}")).collect::<Vec<_>>().join(", "),
            ));
        }
        if member.is_some() && library::source(head).is_some() && self.lexical_site(id, head).is_none() {
            hints.push(format!("bind the module first: `{head}: !call [import, 'std:{head}']`"));
        } else if member.is_none() {
            let modules: Vec<_> = library::exports()
                .iter()
                .filter(|(_, exports)| exports.iter().any(|export| export == name))
                .map(|(module, _)| *module)
                .collect();
            if let Some(&module) = modules.first() {
                let usage = if actor { format!("!call [{module}.{name}, ...]") } else { format!("!ref {module}.{name}") };
                let also = match &modules[1..] {
                    [] => String::new(),
                    more => format!(" (also exported by {})", more.iter().map(|m| format!("std:{m}")).collect::<Vec<_>>().join(", ")),
                };
                hints.push(format!(
                    "`{name}` is exported by std:{module}{also}: bind `{module}: !call [import, 'std:{module}']` and write `{usage}`"
                ));
            }
        }
        if !hints.is_empty() {
            return Some(hints.join("; "));
        }
        let visible = self.visible_names(id);
        // Builtins are callable but not values; primitive types are values but not callable.
        let fixed: Vec<&str> = match (actor, member) {
            (true, None) => builtins::names().collect(),
            (false, None) => builtins::primitives().to_vec(),
            (_, Some(_)) => Vec::new(),
        };
        let candidates = visible.iter().map(String::as_str).chain(fixed);
        if let Some(nearest) = nearest(head, candidates) {
            let spelled = member.map_or_else(|| nearest.to_string(), |member| format!("{nearest}.{member}"));
            return Some(format!("did you mean `{spelled}`?"));
        }
        None
    }
}

impl Graph {
    /// The first `fn` in `id`'s file declaring the parameter `name`, which `id` cannot see.
    fn foreign_parameter(&self, id: NodeId, name: &str) -> Option<NodeId> {
        let top = |mut node: NodeId| {
            while let Some(parent) = self.parent(node) {
                node = parent;
            }
            node
        };
        let file = top(id);
        (0..self.nodes.len()).find(|&node| {
            self.form(node) == Some("fn")
                && self.parameters(node).is_ok_and(|params| params.iter().any(|(param, _)| param == name))
                && top(node) == file
        })
    }
}

/// A correction for the YAML syntax error `info` reported at byte `offset` of `src`.
pub(crate) fn yaml(src: &str, info: &str, offset: usize) -> Option<String> {
    if let Some((open, line, column)) = unclosed(src.get(..offset).unwrap_or(src)) {
        if info == "\"-\" is only valid inside a block" {
            return Some(format!(
                "the flow collection opened with `{open}` at line {line} column {column} cannot contain a block list. Use a bracketed list such as `!call [add, 1, 2]`, or write the enclosing collection in block style"
            ));
        }
        let close = if open == '[' { ']' } else { '}' };
        return Some(format!(
            "the `{open}` at line {line} column {column} is never closed; add `{close}` where the collection ends, or write it in block style"
        ));
    }
    if info.contains("tab") {
        return Some("indent with spaces; YAML forbids tab characters in indentation".into());
    }
    if info.contains("mapping values are not allowed") {
        return Some("a plain value cannot contain `: `; quote it (`key: \"a: b\"`) or move the nested mapping to its own indented line".into());
    }
    if info.contains("did not find expected key") || info.contains("could not find expected ':'") {
        return Some("align sibling keys at the same column using spaces, and indent a nested value deeper than its key".into());
    }
    None
}

/// The innermost flow bracket opened in `text` and never closed, with its line and column.
fn unclosed(text: &str) -> Option<(char, usize, usize)> {
    let (mut open, mut quote, mut comment) = (Vec::new(), None, false);
    let (mut line, mut column, mut previous, mut escaped) = (1, 0, '\n', false);
    for c in text.chars() {
        column += 1;
        match (quote, c) {
            // Quoted scalars may span lines; comments end with theirs.
            (_, '\n') => (line, column, comment) = (line + 1, 0, false),
            _ if comment => {}
            (Some('"'), '\\') if !escaped => { escaped = true; previous = c; continue }
            (Some(q), _) if c == q && !escaped => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"') if previous.is_whitespace() || "[{,:".contains(previous) => quote = Some(c),
            (None, '#') if previous.is_whitespace() => comment = true,
            (None, '[' | '{') => open.push((c, line, column)),
            (None, ']' | '}') => { open.pop(); }
            _ => {}
        }
        escaped = false;
        previous = c;
    }
    open.pop()
}

/// Parameter names for a builtin's required arguments, at least one: its signature's names when
/// they are plain identifiers, otherwise letters.
fn parameters(found: &builtins::Descriptor) -> Vec<String> {
    let count = found.arity.0.max(1);
    let named: Vec<_> = found.signature.split(", ").take(count).map(|p| p.trim_end_matches('[')).collect();
    if named.len() == count && named.iter().all(|p| p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
        return named.into_iter().map(String::from).collect();
    }
    (0..count).map(|i| char::from(b'a' + (i as u8 % 26)).to_string()).collect()
}
