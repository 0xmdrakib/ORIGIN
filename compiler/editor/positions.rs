use crate::diagnostic::Span;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
    Utf32,
}
impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Utf16 => "utf-16",
            Self::Utf32 => "utf-32",
        }
    }
    fn width(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// LSP lines recognize CRLF, CR and LF. All stored spans remain UTF-8 bytes.
pub struct LineIndex<'a> {
    source: &'a str,
    lines: Vec<(usize, usize)>,
    // Cumulative byte/code-unit differences, only at non-ASCII scalar ends.
    wide: Vec<(usize, usize, usize)>,
}
impl<'a> LineIndex<'a> {
    pub fn new(source: &'a str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        let mut wide = Vec::new();
        let (mut utf16_extra, mut utf32_extra) = (0, 0);
        let mut chars = source.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            if !c.is_ascii() {
                utf16_extra += c.len_utf8() - c.len_utf16();
                utf32_extra += c.len_utf8() - 1;
                wide.push((at + c.len_utf8(), utf16_extra, utf32_extra));
            }
            if c == '\r' || c == '\n' {
                lines.push((start, at));
                start = at + 1;
                if c == '\r' && chars.peek().is_some_and(|(_, c)| *c == '\n') {
                    chars.next();
                    start += 1;
                }
            }
        }
        lines.push((start, source.len()));
        Self {
            source,
            lines,
            wide,
        }
    }
    fn units_at(&self, byte: usize, encoding: Encoding) -> usize {
        let index = self.wide.partition_point(|(end, _, _)| *end <= byte);
        let delta = index.checked_sub(1).map_or(0, |i| match encoding {
            Encoding::Utf8 => 0,
            Encoding::Utf16 => self.wide[i].1,
            Encoding::Utf32 => self.wide[i].2,
        });
        byte - delta
    }
    pub fn offset(&self, position: Position, encoding: Encoding) -> Result<usize, &'static str> {
        if position.line > i32::MAX as u32 || position.character > i32::MAX as u32 {
            return Err("position exceeds LSP uinteger range");
        }
        let &(start, end) = self
            .lines
            .get(position.line as usize)
            .ok_or("line is outside document")?;
        // LSP specifies clamping a character beyond the line's length.
        let target = self.units_at(start, encoding)
            + (position.character as usize)
                .min(self.units_at(end, encoding) - self.units_at(start, encoding));
        let index = self.wide.partition_point(|(end, utf16, utf32)| {
            end - match encoding {
                Encoding::Utf8 => 0,
                Encoding::Utf16 => *utf16,
                Encoding::Utf32 => *utf32,
            } <= target
        });
        let extra = index.checked_sub(1).map_or(0, |i| match encoding {
            Encoding::Utf8 => 0,
            Encoding::Utf16 => self.wide[i].1,
            Encoding::Utf32 => self.wide[i].2,
        });
        let byte = target + extra;
        if !self.source.is_char_boundary(byte) {
            return Err("position splits a Unicode scalar value");
        }
        Ok(byte)
    }
    pub fn position(&self, offset: usize, encoding: Encoding) -> Result<Position, &'static str> {
        if offset > self.source.len() || !self.source.is_char_boundary(offset) {
            return Err("offset is not a valid UTF-8 boundary");
        }
        let line = self
            .lines
            .partition_point(|(start, _)| *start <= offset)
            .saturating_sub(1);
        let (start, end) = self.lines[line];
        let character = self.units_at(offset.min(end), encoding) - self.units_at(start, encoding);
        Ok(Position {
            line: line as u32,
            character: character as u32,
        })
    }
    pub fn span(&self, range: Range, encoding: Encoding) -> Result<Span, &'static str> {
        let start = self.offset(range.start, encoding)?;
        let end = self.offset(range.end, encoding)?;
        if start > end {
            return Err("range is reversed");
        }
        Ok(Span::new(start, end))
    }
    pub fn range(&self, span: Span, encoding: Encoding) -> Range {
        Range {
            start: self
                .position(span.start, encoding)
                .expect("compiler start boundary"),
            end: self
                .position(span.end, encoding)
                .expect("compiler end boundary"),
        }
    }
    pub fn units(text: &str, encoding: Encoding) -> usize {
        text.chars().map(|c| encoding.width(c)).sum()
    }
}
