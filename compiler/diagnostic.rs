use serde::Serialize;

/// Recovery is finite even for heavily damaged input.
pub(crate) const DIAGNOSTIC_LIMIT: usize = 100;

/// Half-open UTF-8 byte range in one immutable source snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub span: Span,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(code: &str, message: impl Into<String>, span: Span) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            span,
            help: None,
        }
    }

    pub fn help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

/// Human columns count Unicode scalar values; protocol ranges remain byte based.
pub fn position(source: &str, offset: usize) -> (usize, usize) {
    let mut offset = offset.min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

pub fn render(source: &str, path: &str, error: &Diagnostic) -> String {
    let (line, column) = position(source, error.span.start);
    let context = source
        .split('\n')
        .nth(line - 1)
        .unwrap_or("")
        .trim_end_matches('\r');
    let mut result = format!(
        "{path}:{line}:{column}: error[{}]: {}\n  {context}\n  {}^",
        error.code,
        error.message,
        " ".repeat(column - 1)
    );
    if let Some(help) = &error.help {
        result.push_str(&format!("\n  help: {help}"));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_handle_eof_crlf_and_multibyte_scalars() {
        assert_eq!(position("a\r\nβ", 5), (2, 2));
        assert_eq!(position("", 0), (1, 1));
        assert_eq!(position("β", 1), (1, 1));
        assert_eq!(position("one\n", 4), (2, 1));
    }
}
