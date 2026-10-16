//! Owned finite iteration state shared by the three control-flow engines.
use super::*;
pub(super) enum Elements {
    List(std::vec::IntoIter<Value>),
    Text { text: String, offset: usize },
}
pub(super) fn elements(value: Value, span: Span) -> Result<Elements, Signal> {
    match value {
        Value::List { elements, .. } => Ok(Elements::List(elements.into_iter())),
        Value::Text(text) => Ok(Elements::Text { text, offset: 0 }),
        _ => Err(invariant(span).into()),
    }
}
impl Iterator for Elements {
    type Item = Value;
    fn next(&mut self) -> Option<Value> {
        match self {
            Self::List(items) => items.next(),
            Self::Text { text, offset } => {
                let ch = text[*offset..].chars().next()?;
                *offset += ch.len_utf8();
                Some(Value::Text(ch.to_string()))
            }
        }
    }
}
