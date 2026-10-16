use crate::diagnostic::{Diagnostic, Span};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Whitespace,
    Comment,
    Identifier,
    Integer,
    String,
    Fn,
    Record,
    Enum,
    Opaque,
    Resource,
    Using,
    Match,
    Import,
    As,
    Let,
    Var,
    If,
    Else,
    While,
    For,
    In,
    Break,
    Continue,
    Return,
    True,
    False,
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Comma,
    Colon,
    DoubleColon,
    Semicolon,
    Dot,
    Question,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    Bang,
    Equal,
    EqualEqual,
    BangEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Arrow,
    FatArrow,
    Eof,
}

#[derive(Debug, Clone, Serialize)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

/// Invalid regions have no token kind; their exact source bytes remain available.
#[derive(Debug, Clone, Serialize)]
pub struct RecoveryToken {
    pub kind: Option<TokenKind>,
    pub span: Span,
}

pub(crate) struct LexicalRecovery {
    pub tokens: Vec<RecoveryToken>,
    pub diagnostics: Vec<Diagnostic>,
    pub truncated: bool,
}

pub fn keyword(text: &str) -> Option<TokenKind> {
    Some(match text {
        "fn" => TokenKind::Fn,
        "record" => TokenKind::Record,
        "enum" => TokenKind::Enum,
        "opaque" => TokenKind::Opaque,
        "resource" => TokenKind::Resource,
        "using" => TokenKind::Using,
        "match" => TokenKind::Match,
        "import" => TokenKind::Import,
        "as" => TokenKind::As,
        "let" => TokenKind::Let,
        "var" => TokenKind::Var,
        "if" => TokenKind::If,
        "else" => TokenKind::Else,
        "while" => TokenKind::While,
        "for" => TokenKind::For,
        "in" => TokenKind::In,
        "break" => TokenKind::Break,
        "continue" => TokenKind::Continue,
        "return" => TokenKind::Return,
        "true" => TokenKind::True,
        "false" => TokenKind::False,
        _ => return None,
    })
}

pub fn is_identifier(text: &str) -> bool {
    if text.len() > crate::analysis::IDENTIFIER_BYTES {
        return false;
    }
    let mut bytes = text.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && keyword(text).is_none()
}

/// Retains trivia; concatenating token slices reconstructs the exact input.
pub fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    lex_limited(source, crate::analysis::TOKEN_LIMIT)
}
pub(crate) fn lex_limited(source: &str, limit: usize) -> Result<Vec<Token>, Diagnostic> {
    crate::check_source_size(source)?;
    scan(source, false, limit).map(|result| {
        result
            .tokens
            .into_iter()
            .map(|token| Token {
                kind: token.kind.expect("strict lexing has no invalid regions"),
                span: token.span,
            })
            .collect()
    })
}

pub(crate) fn recover(source: &str) -> LexicalRecovery {
    scan(source, true, crate::analysis::TOKEN_LIMIT)
        .expect("recovering scan records lexical errors")
}

fn scan(source: &str, recovering: bool, limit: usize) -> Result<LexicalRecovery, Diagnostic> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut tokens = Vec::new();
    let mut diagnostics = Vec::new();
    let mut truncated = false;
    if limit == 0 {
        return Err(Diagnostic::new(
            "E0008",
            "token budget exhausted",
            Span::new(0, 0),
        ));
    }
    while i < bytes.len() {
        if tokens.len() >= limit.saturating_sub(1) {
            let error = Diagnostic::new(
                "E0008",
                format!("source exceeds available token budget ({limit} including trivia/EOF)"),
                Span::new(i, bytes.len()),
            );
            if !recovering {
                return Err(error);
            }
            if diagnostics.len() < crate::diagnostic::DIAGNOSTIC_LIMIT {
                diagnostics.push(error);
            }
            truncated = true;
            let suffix_start = tokens
                .pop()
                .map_or(i, |token: RecoveryToken| token.span.start);
            tokens.push(RecoveryToken {
                kind: None,
                span: Span::new(suffix_start, bytes.len()),
            });
            i = bytes.len();
            break;
        }
        let start = i;
        let result = (|| {
            let kind = match bytes[i] {
                b'?' => {
                    i += 1;
                    TokenKind::Question
                }
                b' ' | b'\t' | b'\r' | b'\n' => {
                    i += 1;
                    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
                        i += 1;
                    }
                    TokenKind::Whitespace
                }
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    TokenKind::Comment
                }
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                    i += 1;
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                    {
                        i += 1;
                    }
                    if i - start > crate::analysis::IDENTIFIER_BYTES {
                        return Err(Diagnostic::new(
                            "E0007",
                            "identifier exceeds limit (256 bytes)",
                            Span::new(start, i),
                        ));
                    }
                    keyword(&source[start..i]).unwrap_or(TokenKind::Identifier)
                }
                b'0'..=b'9' => {
                    i += 1;
                    while i < bytes.len() && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                    TokenKind::Integer
                }
                b'"' => {
                    i += 1;
                    let mut closed = false;
                    while i < bytes.len() {
                        // An editor can resume at the next line after an unclosed string.
                        // Strict lexing retains its original first-error behavior.
                        if recovering && matches!(bytes[i], b'\r' | b'\n') {
                            break;
                        }
                        if bytes[i] == b'"' {
                            i += 1;
                            closed = true;
                            break;
                        }
                        if bytes[i] == b'\\' {
                            i += 1;
                        }
                        if recovering && bytes.get(i).is_some_and(|b| matches!(b, b'\r' | b'\n')) {
                            break;
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                    }
                    if !closed {
                        return Err(Diagnostic::new(
                            "E0002",
                            "unterminated text literal",
                            Span::new(start, i),
                        ));
                    }
                    let _: String = serde_json::from_str(&source[start..i]).map_err(|e| {
                        Diagnostic::new(
                            "E0003",
                            format!("invalid text literal: {e}"),
                            Span::new(start, i),
                        )
                    })?;
                    TokenKind::String
                }
                byte => {
                    i += 1;
                    match byte {
                        b'(' => TokenKind::LeftParen,
                        b')' => TokenKind::RightParen,
                        b'{' => TokenKind::LeftBrace,
                        b'}' => TokenKind::RightBrace,
                        b'[' => TokenKind::LeftBracket,
                        b']' => TokenKind::RightBracket,
                        b',' => TokenKind::Comma,
                        b':' if bytes.get(i) == Some(&b':') => {
                            i += 1;
                            TokenKind::DoubleColon
                        }
                        b':' => TokenKind::Colon,
                        b';' => TokenKind::Semicolon,
                        b'.' => TokenKind::Dot,
                        b'+' => TokenKind::Plus,
                        b'*' => TokenKind::Star,
                        b'/' => TokenKind::Slash,
                        b'%' => TokenKind::Percent,
                        b'&' if bytes.get(i) == Some(&b'&') => {
                            i += 1;
                            TokenKind::AndAnd
                        }
                        b'|' if bytes.get(i) == Some(&b'|') => {
                            i += 1;
                            TokenKind::OrOr
                        }
                        b'-' if bytes.get(i) == Some(&b'>') => {
                            i += 1;
                            TokenKind::Arrow
                        }
                        b'-' => TokenKind::Minus,
                        b'=' if bytes.get(i) == Some(&b'>') => {
                            i += 1;
                            TokenKind::FatArrow
                        }
                        b'!' if bytes.get(i) == Some(&b'=') => {
                            i += 1;
                            TokenKind::BangEqual
                        }
                        b'!' => TokenKind::Bang,
                        b'=' if bytes.get(i) == Some(&b'=') => {
                            i += 1;
                            TokenKind::EqualEqual
                        }
                        b'=' => TokenKind::Equal,
                        b'<' if bytes.get(i) == Some(&b'=') => {
                            i += 1;
                            TokenKind::LessEqual
                        }
                        b'<' => TokenKind::Less,
                        b'>' if bytes.get(i) == Some(&b'=') => {
                            i += 1;
                            TokenKind::GreaterEqual
                        }
                        b'>' => TokenKind::Greater,
                        _ => {
                            let ch = source[start..].chars().next().expect("nonempty suffix");
                            i = start + ch.len_utf8();
                            return Err(Diagnostic::new(
                                "E0001",
                                format!("unexpected character {ch:?}"),
                                Span::new(start, start + ch.len_utf8()),
                            ));
                        }
                    }
                }
            };
            Ok(kind)
        })();
        let kind = match result {
            Ok(kind) => Some(kind),
            Err(error) if recovering => {
                if diagnostics.len() < crate::diagnostic::DIAGNOSTIC_LIMIT {
                    diagnostics.push(error);
                } else {
                    truncated = true;
                }
                None
            }
            Err(error) => return Err(error),
        };
        tokens.push(RecoveryToken {
            kind,
            span: Span::new(start, i),
        });
    }
    tokens.push(RecoveryToken {
        kind: Some(TokenKind::Eof),
        span: Span::new(i, i),
    });
    Ok(LexicalRecovery {
        tokens,
        diagnostics,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_character_operators_use_maximal_munch() {
        let tokens = lex("-> == != <= >= - = ! < >").unwrap();
        let kinds: Vec<_> = tokens
            .iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                TokenKind::Arrow,
                TokenKind::EqualEqual,
                TokenKind::BangEqual,
                TokenKind::LessEqual,
                TokenKind::GreaterEqual,
                TokenKind::Minus,
                TokenKind::Equal,
                TokenKind::Bang,
                TokenKind::Less,
                TokenKind::Greater,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn keywords_do_not_consume_identifier_prefixes() {
        let tokens = lex("fn fn_name true true_value").unwrap();
        let kinds: Vec<_> = tokens
            .iter()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                TokenKind::Fn,
                TokenKind::Identifier,
                TokenKind::True,
                TokenKind::Identifier,
                TokenKind::Eof
            ]
        );
    }

    #[test]
    fn unsupported_unicode_identifier_has_complete_utf8_span() {
        let error = lex("let β = 1;").unwrap_err();
        assert_eq!(error.span, Span::new(4, 6));
    }
}
