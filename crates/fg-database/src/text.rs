//! What is in cells as text: to be copied, and to be read.

use crate::cell::real;
use crate::{Open, Refused, Table, Value, Which};
use glint_model::delimited::{Delimiter, push_record};
use std::fmt::Write as _;
use std::ops::ControlFlow;

/// `value` as text. NULL is nothing, and bytes are written as SQL has them.
#[must_use]
pub fn text_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Integer(value) => value.to_string(),
        Value::Real(value) => real(*value),
        Value::Text(text) => text.clone(),
        Value::Blob(bytes, _) => {
            let mut text = String::with_capacity(bytes.len() * 2 + 3);
            text.push_str("X'");
            for byte in bytes {
                // Writing into a text can't fail.
                let _ = write!(text, "{byte:02X}");
            }
            text.push('\'');
            text
        }
    }
}

/// Adds `cells` to `text` as a line that a spreadsheet takes apart into cells again.
pub fn tabbed<'a>(text: &mut String, cells: impl IntoIterator<Item = &'a str>) {
    if !text.is_empty() {
        text.push_str("\r\n");
    }
    push_record(text, cells, Delimiter::Tab);
}

impl Open {
    /// The rows of `table` that `which` says as text to be copied, with the names of the `columns` over them if they `have_names`. One
    /// cell alone is its text as it is.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn copied(&self, table: &Table, which: &Which, columns: &[usize], have_names: bool) -> Result<String, Refused> {
        let mut rows = Vec::new();
        self.whole(table, which, columns, |row| {
            rows.push(row.row().iter().map(text_of).collect::<Vec<_>>());
            ControlFlow::Continue(())
        })?;
        if let ([row], false) = (rows.as_slice(), have_names)
            && let [cell] = row.as_slice()
        {
            return Ok(cell.clone());
        }
        let mut text = String::new();
        if have_names {
            let names = columns.iter().filter_map(|at| table.columns.get(*at));
            tabbed(&mut text, names.map(|column| column.name.as_str()));
        }
        for row in &rows {
            tabbed(&mut text, row.iter().map(String::as_str));
        }
        Ok(text)
    }
}

/// `text`, if it is a list or an object in JSON, with a line for each part of it. Everything but the space between the parts stays as
/// it is, so that no number or name is another one after that.
#[must_use]
pub fn pretty(text: &str) -> Option<String> {
    let begins = text.trim_start();
    if !begins.starts_with(['{', '[']) || serde_json::from_str::<serde_json::Value>(text).is_err() {
        return None;
    }
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth = 0_usize;
    let (mut in_text, mut is_escaped) = (false, false);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if in_text {
            out.push(letter);
            in_text = is_escaped || letter != '"';
            is_escaped = !is_escaped && letter == '\\';
            continue;
        }
        match letter {
            ' ' | '\t' | '\r' | '\n' => {}
            '"' => {
                in_text = true;
                out.push(letter);
            }
            '{' | '[' => {
                out.push(letter);
                while letters.next_if(char::is_ascii_whitespace).is_some() {}
                if let Some(end) = letters.next_if(|next| matches!(next, '}' | ']')) {
                    out.push(end);
                } else {
                    depth += 1;
                    new_line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                new_line(&mut out, depth);
                out.push(letter);
            }
            ',' => {
                out.push(letter);
                new_line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            _ => out.push(letter),
        }
    }
    Some(out)
}

fn new_line(out: &mut String, depth: usize) {
    out.push('\n');
    out.push_str(&"  ".repeat(depth));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_gets_lines_and_nothing_else_changes() {
        let text = r#" {"a" : [1.0, 12345678901234567890,{ }], "b\"{,": "x: \\", "a":null}"#;
        let expected = "{\n  \"a\": [\n    1.0,\n    12345678901234567890,\n    {}\n  ],\n  \"b\\\"{,\": \"x: \\\\\",\n  \"a\": null\n}";
        assert_eq!(pretty(text).as_deref(), Some(expected));
        for other in ["{a: 1}", "12", "\"text\"", "[1,", ""] {
            assert_eq!(pretty(other), None, "{other}");
        }
    }

    #[test]
    fn values_are_written_as_sql_has_them() {
        let texts = [
            Value::Null,
            Value::Real(7.0),
            Value::Real(f64::INFINITY),
            Value::Blob(vec![0, 0xAB], 2),
        ];
        assert_eq!(
            texts.iter().map(text_of).collect::<Vec<_>>(),
            ["", "7.0", "9e999", "X'00AB'"]
        );
    }
}
