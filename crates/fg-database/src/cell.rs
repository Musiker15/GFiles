//! What is in a cell, as far as a table shows it.

use crate::Value;
use std::borrow::Cow;

/// So many characters of a text are read for the table. The rest is read once the cell is looked at.
pub const SHORT: usize = 500;

/// What is in a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Null,
    Integer(i64),
    Real(f64),
    /// A text, or its first [`SHORT`] characters.
    Text(String),
    /// So many bytes.
    Blob(usize),
}

/// A cell of a table.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub content: Content,
    /// Whether that is all of it. Of bytes there is only the number.
    pub is_whole: bool,
}

impl Cell {
    /// The cell with what [`asked`] gives for it: its type, and what is in it.
    pub(crate) fn of(kind: &Value, value: Value) -> Self {
        let is_blob = matches!(kind, Value::Text(kind) if kind == "blob");
        let (content, is_whole) = match value {
            Value::Null => (Content::Null, true),
            Value::Integer(length) if is_blob => (Content::Blob(usize::try_from(length).unwrap_or_default()), false),
            Value::Integer(value) => (Content::Integer(value), true),
            Value::Real(value) => (Content::Real(value), true),
            Value::Text(mut text) => match text.char_indices().nth(SHORT) {
                Some((end, _)) => {
                    text.truncate(end);
                    (Content::Text(text), false)
                }
                None => (Content::Text(text), true),
            },
            Value::Blob(_, length) => (Content::Blob(length), false),
        };
        Self { content, is_whole }
    }

    /// The value, if all of it was read.
    #[must_use]
    pub fn value(&self) -> Option<Value> {
        match &self.content {
            _ if !self.is_whole => None,
            Content::Null => Some(Value::Null),
            Content::Integer(value) => Some(Value::Integer(*value)),
            Content::Real(value) => Some(Value::Real(*value)),
            Content::Text(text) => Some(Value::Text(text.clone())),
            Content::Blob(_) => None,
        }
    }

    /// Whether it was read from a cell that has `value` in it.
    pub(crate) fn is_of(&self, value: &Value) -> bool {
        match (&self.content, value) {
            (Content::Null, Value::Null) => true,
            (Content::Integer(one), Value::Integer(two)) => one == two,
            (Content::Real(one), Value::Real(two)) => one.to_bits() == two.to_bits(),
            // `SQLite` reads a text for the table only up to a zero in it.
            (Content::Text(one), Value::Text(two)) if self.is_whole => {
                two.split('\0').next() == Some(one) || one == two
            }
            (Content::Text(one), Value::Text(two)) => two.starts_with(one.as_str()),
            (Content::Blob(one), Value::Blob(_, two)) => one == two,
            _ => false,
        }
    }

    /// It as text, as far as it was read. NULL and bytes have none.
    #[must_use]
    pub fn text(&self) -> Option<Cow<'_, str>> {
        match &self.content {
            Content::Null | Content::Blob(_) => None,
            Content::Integer(value) => Some(value.to_string().into()),
            Content::Real(value) => Some(real(*value).into()),
            Content::Text(text) => Some(text.as_str().into()),
        }
    }
}

/// `value` as `SQLite` writes it: with a point, so that it isn't taken for a whole number.
#[must_use]
pub(crate) fn real(value: f64) -> String {
    let written = format!("{value:?}");
    match written.as_str() {
        "inf" => "9e999".into(),
        "-inf" => "-9e999".into(),
        _ => written,
    }
}

/// How the column `name`, quoted, is asked for: its type, and what is in it. The bytes of a picture or a file aren't read, and
/// of a text only the beginning goes on from `SQLite`.
pub(crate) fn asked(name: &str) -> String {
    let more = SHORT + 1;
    format!(
        "typeof({name}), CASE typeof({name}) WHEN 'blob' THEN length({name}) WHEN 'text' THEN substr({name}, 1, {more}) \
         ELSE {name} END"
    )
}
