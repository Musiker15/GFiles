//! What is in cells as text: to be copied, and to be read.

use crate::cell::real;
use crate::{Column, Key, Open, Refused, Table, Value, Which};
use glint_model::delimited::{Delimiter, push_record};
use glint_model::format::decimal_sign;
use std::collections::BTreeMap;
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

/// The cells of a `text` that was copied from a spreadsheet or a table: a line for each row, with tabs between the cells, and quotes
/// around one that has either in it.
#[must_use]
pub fn cells_of(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut letters = text.chars().peekable();
    // Quotes only count where a cell begins with them.
    let mut is_quoted = letters.next_if_eq(&'"').is_some();
    while let Some(letter) = letters.next() {
        let Some(row) = rows.last_mut() else { break };
        match letter {
            '"' if is_quoted => {
                if letters.next_if_eq(&'"').is_some() {
                    push(row, '"');
                } else {
                    is_quoted = false;
                }
            }
            _ if is_quoted => push(row, letter),
            '\t' => {
                row.push(String::new());
                is_quoted = letters.next_if_eq(&'"').is_some();
            }
            '\r' if letters.peek() == Some(&'\n') => {}
            '\r' | '\n' => {
                // The end of the last line begins no other.
                if letters.peek().is_some() {
                    rows.push(vec![String::new()]);
                    is_quoted = letters.next_if_eq(&'"').is_some();
                }
            }
            _ => push(row, letter),
        }
    }
    rows
}

fn push(row: &mut [String], letter: char) {
    if let Some(cell) = row.last_mut() {
        cell.push(letter);
    }
}

/// What someone means who types `text` into a cell of `column` that had `before` in it: a number where numbers belong, and otherwise
/// the text.
#[must_use]
pub fn typed(text: &str, column: &Column, before: &Value) -> Value {
    meant(text, column, before, false)
}

fn meant(text: &str, column: &Column, before: &Value, is_foreign: bool) -> Value {
    let was_number = matches!(before, Value::Integer(_) | Value::Real(_)) && !column.keeps_text();
    if column.is_for_numbers() || was_number {
        // Nothing is no number. Where there has to be one, the table says so when it is written.
        if text.trim().is_empty() {
            return Value::Null;
        }
        if let Some(number) = number(text.trim(), decimal_sign(), is_foreign) {
            return number;
        }
    }
    Value::Text(text.to_owned())
}

/// The number that `text` is, as SQL writes one or as people here do, with their `sign` before the decimals. `1.234` can be either
/// where that is a comma: one that `is_foreign` was copied from another program, which writes it as people here do.
fn number(text: &str, sign: &str, is_foreign: bool) -> Option<Value> {
    if let Ok(number) = text.parse() {
        return Some(Value::Integer(number));
    }
    if is_foreign && let Some(number) = local(text, sign) {
        return Some(number);
    }
    decimal(text).or_else(|| local(text, sign))
}

pub(crate) fn decimal(text: &str) -> Option<Value> {
    // Rust takes words for some numbers, which are only words to someone who types them.
    let has_digits = text.contains(|letter: char| letter.is_ascii_digit());
    let number = text.parse::<f64>().ok().filter(|number| number.is_finite());
    number.filter(|_| has_digits).map(Value::Real)
}

/// The number that `text` is with `sign` before the decimals, and perhaps with the other sign between its thousands.
pub(crate) fn local(text: &str, sign: &str) -> Option<Value> {
    let (point, between) = if sign == "," { (',', '.') } else { ('.', ',') };
    let (whole, decimals) = match text.split_once(point) {
        Some((whole, decimals)) => (whole, Some(decimals)),
        None => (text, None),
    };
    let are_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let mut groups = whole.strip_prefix(['+', '-']).unwrap_or(whole).split(between);
    let first = groups.next()?;
    let mut has_groups = false;
    for group in groups {
        if group.len() != 3 || !are_digits(group) {
            return None;
        }
        has_groups = true;
    }
    if !are_digits(first) || has_groups && (first.len() > 3 || first.starts_with('0')) {
        return None;
    }
    let whole = whole.replace(between, "");
    match decimals {
        Some(decimals) if are_digits(decimals) => decimal(&format!("{whole}.{decimals}")),
        Some(_) => None,
        None => whole.parse().ok().map(Value::Integer).or_else(|| decimal(&whole)),
    }
}

/// What `text` is in a cell of `column` that had `before` in it, if it was copied from a table. That has no other way to write NULL
/// than an empty cell, and writes bytes as SQL does. One that `is_foreign` comes from another program, which writes numbers as people
/// here do.
#[must_use]
pub fn pasted(text: &str, column: &Column, before: &Value, is_foreign: bool) -> Value {
    if text.is_empty() && !column.is_required {
        return Value::Null;
    }
    let bytes = if column.keeps_text() { None } else { bytes_of(text) };
    bytes.unwrap_or_else(|| meant(text, column, before, is_foreign))
}

/// The bytes that `text` writes as SQL has them.
pub(crate) fn bytes_of(text: &str) -> Option<Value> {
    let digits = text.strip_prefix("X'")?.strip_suffix('\'')?.as_bytes();
    if digits.len() % 2 != 0 {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok());
    let (pairs, _) = digits.as_chunks::<2>();
    let bytes: Option<Vec<u8>> = pairs
        .iter()
        .map(|[high, low]| Some(digit(*high)? * 16 + digit(*low)?))
        .collect();
    bytes.map(|bytes| {
        let length = bytes.len();
        Value::Blob(bytes, length)
    })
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
        Ok(written(table, &rows, columns, have_names))
    }

    /// What is in `columns` of the rows `lines` of `table`, with what is to become of them. `None` stands for what the table gives a
    /// new row by itself. A row that is gone is left out.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn lines(&self, table: &Table, lines: &[Line], columns: &[usize]) -> Result<Vec<Vec<Option<Value>>>, Refused> {
        let mut rows = Vec::with_capacity(lines.len());
        for line in lines {
            match line {
                Line::There(key, cells) => {
                    if let Some(row) = self.row(table, key, columns)? {
                        let row = columns.iter().zip(row);
                        rows.push(
                            row.map(|(at, value)| Some(cells.get(at).cloned().unwrap_or(value)))
                                .collect(),
                        );
                    }
                }
                Line::New(cells) => rows.push(columns.iter().map(|at| cells.get(at).cloned()).collect()),
            }
        }
        Ok(rows)
    }

    /// [`lines`](Self::lines) as text to be copied, as [`copied`](Self::copied) writes it.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn copied_lines(
        &self,
        table: &Table,
        lines: &[Line],
        columns: &[usize],
        have_names: bool,
    ) -> Result<String, Refused> {
        let rows = self.lines(table, lines, columns)?;
        let text = |value: &Option<Value>| value.as_ref().map(text_of).unwrap_or_default();
        let rows: Vec<Vec<String>> = rows.iter().map(|row| row.iter().map(text).collect()).collect();
        Ok(written(table, &rows, columns, have_names))
    }
}

/// A row with what is to become of its cells.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    There(Key, BTreeMap<usize, Value>),
    New(BTreeMap<usize, Value>),
}

/// `rows` as text to be copied. One cell alone is its text as it is.
fn written(table: &Table, rows: &[Vec<String>], columns: &[usize], have_names: bool) -> String {
    if let ([row], false) = (rows, have_names)
        && let [cell] = row.as_slice()
    {
        return cell.clone();
    }
    let mut text = String::new();
    if have_names {
        let names = columns.iter().filter_map(|at| table.columns.get(*at));
        tabbed(&mut text, names.map(|column| column.name.as_str()));
    }
    for row in rows {
        tabbed(&mut text, row.iter().map(String::as_str));
    }
    text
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
    fn what_a_spreadsheet_copies_is_taken_apart() {
        let text = "a\tb \"c\"\r\n\"two\nlines\t\"\"x\"\"\"\t\r\n\r\nlast\r\n";
        assert_eq!(
            cells_of(text),
            [
                vec!["a", "b \"c\""],
                vec!["two\nlines\t\"x\"", ""],
                vec![""],
                vec!["last"]
            ]
        );
        assert_eq!(cells_of(""), [[""]]);
        assert_eq!(cells_of("one"), [["one"]]);
        assert_eq!(cells_of("a\nb"), [["a"], ["b"]]);
    }

    #[test]
    fn what_is_typed_is_a_number_where_numbers_belong() {
        let column = |declared: &str| Column {
            name: "c".into(),
            declared: declared.into(),
            is_required: false,
            default: None,
            key: None,
            is_generated: false,
        };
        let text = |text: &str| Value::Text(text.into());
        for (written, declared, before, expected) in [
            ("12", "INTEGER", Value::Null, Value::Integer(12)),
            (" -1.5 ", "REAL", Value::Null, Value::Real(-1.5)),
            ("1,5", "REAL", Value::Null, text("1,5")),
            ("inf", "REAL", Value::Null, text("inf")),
            ("", "INTEGER", Value::Integer(1), Value::Null),
            ("", "TEXT", Value::Null, text("")),
            ("007", "TEXT", Value::Integer(1), text("007")),
            ("12", "", Value::Integer(1), Value::Integer(12)),
            ("12", "", text("x"), text("12")),
            ("12", "BLOB", Value::Null, text("12")),
        ] {
            assert_eq!(
                typed(written, &column(declared), &before),
                expected,
                "{written} in {declared}"
            );
        }
    }

    #[test]
    fn numbers_are_read_as_they_are_written_here() {
        for (written, sign, expected) in [
            ("1,5", ",", Some(Value::Real(1.5))),
            ("-1.234.567,25", ",", Some(Value::Real(-1_234_567.25))),
            ("1.5", ",", Some(Value::Real(1.5))),
            ("1.234", ",", Some(Value::Real(1.234))),
            ("1.234.567", ",", Some(Value::Integer(1_234_567))),
            ("1,234", ".", Some(Value::Integer(1234))),
            ("1,234.5", ".", Some(Value::Real(1234.5))),
            ("1.234.567", ".", None),
            ("1,5", ".", None),
            ("1.23,5", ",", None),
            ("1234.567,5", ",", None),
            ("1,2,3", ",", None),
            (",5", ",", None),
            ("1,", ",", None),
            ("1,-5", ",", None),
        ] {
            assert_eq!(number(written, sign, false), expected, "{written} with {sign}");
        }
        // Another program writes it as people here do, and not as SQL does.
        for (written, sign, expected) in [
            ("1.234", ",", Value::Integer(1234)),
            ("-12.345.678", ",", Value::Integer(-12_345_678)),
            ("0.123", ",", Value::Real(0.123)),
            ("1.23", ",", Value::Real(1.23)),
            ("1234.567", ",", Value::Real(1234.567)),
            ("1.234", ".", Value::Real(1.234)),
        ] {
            assert_eq!(number(written, sign, true), Some(expected), "{written} with {sign}");
        }
    }

    #[test]
    fn what_was_copied_from_a_table_comes_back() {
        let column = |declared: &str, is_required| Column {
            name: "c".into(),
            declared: declared.into(),
            is_required,
            default: None,
            key: None,
            is_generated: false,
        };
        let text = |text: &str| Value::Text(text.into());
        for (written, declared, is_required, expected) in [
            ("", "TEXT", false, Value::Null),
            ("", "TEXT", true, text("")),
            ("", "INT", true, Value::Null),
            ("X'00FF'", "BLOB", false, Value::Blob(vec![0, 255], 2)),
            ("X''", "", false, Value::Blob(vec![], 0)),
            ("X'00FF'", "TEXT", false, text("X'00FF'")),
            ("X'0'", "BLOB", false, text("X'0'")),
            ("X'\u{e4}'", "BLOB", false, text("X'\u{e4}'")),
            ("7", "INT", false, Value::Integer(7)),
        ] {
            let value = pasted(written, &column(declared, is_required), &Value::Null, false);
            assert_eq!(value, expected, "{written} in {declared}");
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
