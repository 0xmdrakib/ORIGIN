//! Source-preserving layout for the current grammar. No filesystem mutation.
use crate::diagnostic::{Diagnostic, Span};
use crate::lexer::{self, Token, TokenKind as K};
use crate::{check_source_size, parser, protocol};
use serde::Serialize;

const SIZE_LIMIT: usize = 1_048_576;

#[derive(Debug, Serialize)]
pub struct FormatPreview {
    pub schema_version: String,
    pub base_source: String,
    pub formatted_source: String,
    pub changed: bool,
    pub validation: String,
}

/// Formats syntactically valid source, including files with unresolved imports
/// or type errors. Relexes/reparses and checks normalized tokens and comments.
pub fn format(source: &str) -> Result<FormatPreview, Diagnostic> {
    check_source_size(source)?;
    let original_tokens = lexer::lex(source)?;
    let (tokens, type_angles) = parser::format_tokens(source, &original_tokens)?;
    let mut writer = Writer {
        output: String::new(),
    };
    let mut block_depth = 0usize;
    let mut continuation_depth = 0usize;
    let mut previous: Option<&Token> = None;
    let mut previous_code: Option<K> = None;
    let mut after = Gap::None;
    let mut pending_line = false;
    for token in &tokens {
        let kind = token.kind;
        if kind == K::Eof {
            break;
        }
        if kind == K::Comment {
            let inline =
                previous.is_some_and(|p| !source[p.span.end..token.span.start].contains('\n'));
            writer.emit(
                if inline { Gap::Space } else { Gap::Line },
                block_depth + continuation_depth,
                spelling(source, token),
                token.span,
            )?;
            previous = Some(token);
            pending_line = true;
            continue;
        }
        let angle = type_angles.contains(&token.span.start);
        let unary = kind == K::Bang || (kind == K::Minus && !previous_code.is_some_and(ends_value));
        let empty_block = kind == K::RightBrace && previous.is_some_and(|p| p.kind == K::LeftBrace);
        match kind {
            K::RightBrace => block_depth -= 1,
            K::RightParen | K::RightBracket => continuation_depth -= 1,
            K::Greater if angle => continuation_depth -= 1,
            _ => {}
        }
        let same_line_else = matches!(kind, K::Else | K::FatArrow)
            && previous.is_some_and(|p| p.kind == K::RightBrace);
        let gap = if empty_block
            || (kind == K::Comma && previous.is_some_and(|p| p.kind == K::RightBrace))
        {
            Gap::None
        } else if same_line_else {
            Gap::Space
        } else if pending_line || kind == K::RightBrace {
            Gap::Line
        } else {
            match kind {
                K::RightParen
                | K::RightBracket
                | K::Comma
                | K::Colon
                | K::Semicolon
                | K::Dot
                | K::DoubleColon => Gap::None,
                K::Question => Gap::None,
                K::Less | K::Greater if angle => Gap::None,
                K::LeftParen
                    if previous_code == Some(K::Identifier)
                        || previous.is_some_and(|p| {
                            p.kind == K::Greater && type_angles.contains(&p.span.start)
                        }) =>
                {
                    Gap::None
                }
                K::LeftBracket if previous_code.is_some_and(ends_value) => Gap::None,
                K::LeftBrace => Gap::Space,
                k if binary(k) && !unary => Gap::Space,
                _ => after,
            }
        };
        writer.emit(
            gap,
            block_depth + continuation_depth,
            spelling(source, token),
            token.span,
        )?;
        match kind {
            K::LeftBrace => block_depth += 1,
            K::LeftParen | K::LeftBracket => continuation_depth += 1,
            K::Less if angle => continuation_depth += 1,
            _ => {}
        }
        pending_line = matches!(kind, K::LeftBrace | K::RightBrace | K::Semicolon)
            || (kind == K::Comma && continuation_depth == 0 && block_depth > 0);
        after = if unary
            || matches!(
                kind,
                K::LeftParen | K::LeftBracket | K::Dot | K::DoubleColon | K::Question
            )
            || (kind == K::Less && angle)
        {
            Gap::None
        } else {
            Gap::Space
        };
        previous = Some(token);
        previous_code = Some(kind);
    }
    if !writer.output.is_empty() {
        writer.append("\n", Span::new(source.len(), source.len()))?;
    }
    let formatted_source = writer.output;
    let formatted_tokens = lexer::lex(&formatted_source).map_err(invariant)?;
    let (checked, _) =
        parser::format_tokens(&formatted_source, &formatted_tokens).map_err(invariant)?;
    let before: Vec<_> = tokens
        .iter()
        .map(|t| (t.kind, spelling(source, t)))
        .collect();
    let after: Vec<_> = checked
        .iter()
        .map(|t| (t.kind, spelling(&formatted_source, t)))
        .collect();
    if before != after {
        return Err(invariant(Diagnostic::new(
            "E0699",
            "token sequence changed",
            Span::new(0, 0),
        )));
    }
    Ok(FormatPreview {
        schema_version: protocol::FORMAT_SCHEMA.into(),
        changed: source != formatted_source,
        base_source: source.into(),
        formatted_source,
        validation: "reparsed, normalized_tokens_and_comments_preserved".into(),
    })
}

fn spelling<'a>(source: &'a str, token: &Token) -> &'a str {
    let text = &source[token.span.start..token.span.end];
    if token.kind == K::Comment {
        text.trim_end_matches('\r')
    } else {
        text
    }
}

fn ends_value(kind: K) -> bool {
    matches!(
        kind,
        K::Identifier
            | K::Integer
            | K::String
            | K::True
            | K::False
            | K::RightParen
            | K::RightBracket
            | K::Question
    )
}
fn binary(kind: K) -> bool {
    matches!(
        kind,
        K::Plus
            | K::Minus
            | K::Star
            | K::Slash
            | K::Percent
            | K::AndAnd
            | K::OrOr
            | K::Equal
            | K::EqualEqual
            | K::BangEqual
            | K::Less
            | K::LessEqual
            | K::Greater
            | K::GreaterEqual
            | K::Arrow
            | K::FatArrow
    )
}
fn invariant(error: Diagnostic) -> Diagnostic {
    Diagnostic::new(
        "E0699",
        format!("formatter validation failed: {}", error.message),
        Span::new(0, 0),
    )
}

#[derive(Clone, Copy)]
enum Gap {
    None,
    Space,
    Line,
}
struct Writer {
    output: String,
}
impl Writer {
    fn append(&mut self, text: &str, span: Span) -> Result<(), Diagnostic> {
        if text.len() > SIZE_LIMIT - self.output.len() {
            return Err(Diagnostic::new(
                "E0600",
                "formatted source exceeds size limit (1 MiB)",
                span,
            ));
        }
        self.output.push_str(text);
        Ok(())
    }
    fn emit(&mut self, gap: Gap, indent: usize, text: &str, span: Span) -> Result<(), Diagnostic> {
        if !self.output.is_empty() {
            match gap {
                Gap::None => {}
                Gap::Space => self.append(" ", span)?,
                Gap::Line => {
                    self.append("\n", span)?;
                    self.append(&"    ".repeat(indent), span)?;
                }
            }
        }
        self.append(text, span)
    }
}
