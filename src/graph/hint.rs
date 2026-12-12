//! Correction hints for rejected YAML documents. Hints are advisory; they never change an
//! error's kind, message or blame. Hints for unbound names live in `link::unbound`.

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

