//! What the box for SQL suggests while someone writes: the tables, their columns, and the words of SQL.

use fg_database::{Table, at_cursor, is_in_text, names_in, statements};
use gpui_kit::component::input::{CompletionProvider, Rope, RopeExt as _};
use gpui_kit::{App, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit, Range as LineRange,
    TextEdit,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Arc;

/// In a longer text nothing is suggested, as all of it is looked at for each letter.
const LONGEST: usize = 1 << 20;
/// So many are suggested at once.
const MOST: usize = 30;

/// The words of SQL that begin or join parts of a statement, and the functions used most.
const WORDS: &[&str] = &[
    "ADD",
    "ALL",
    "ALTER",
    "AND",
    "AS",
    "ASC",
    "AVG",
    "BETWEEN",
    "BY",
    "CASE",
    "CAST",
    "COALESCE",
    "COLUMN",
    "COUNT",
    "CREATE",
    "CROSS",
    "DATE",
    "DATETIME",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DISTINCT",
    "DROP",
    "ELSE",
    "END",
    "EXCEPT",
    "EXISTS",
    "EXPLAIN",
    "FOREIGN",
    "FROM",
    "GROUP",
    "HAVING",
    "IFNULL",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTERSECT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LENGTH",
    "LIKE",
    "LIMIT",
    "LOWER",
    "MAX",
    "MIN",
    "NOT",
    "NULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "PRAGMA",
    "PRIMARY",
    "REFERENCES",
    "RENAME",
    "REPLACE",
    "RETURNING",
    "ROUND",
    "SELECT",
    "SET",
    "STRFTIME",
    "SUBSTR",
    "SUM",
    "TABLE",
    "THEN",
    "TRIM",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "UPPER",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WITH",
    "WITHOUT",
];

/// The tables whose names are suggested.
#[derive(Default)]
pub(super) struct Words(RefCell<Vec<Arc<Table>>>);

/// Something that is suggested.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Suggested {
    /// What it is called.
    pub(super) name: String,
    /// What is written, with quotes where the name needs them.
    pub(super) text: String,
    pub(super) kind: CompletionItemKind,
    /// The type of a column.
    pub(super) detail: String,
}

/// Whether `letter` is part of a name that isn't in quotes.
fn is_of_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

/// `name` as it is written in SQL.
fn written(name: &str) -> String {
    let is_plain = name.chars().all(is_of_name)
        && !name.starts_with(|first: char| first.is_numeric())
        && !name.is_empty()
        && !WORDS.iter().any(|word| word.eq_ignore_ascii_case(name));
    if is_plain {
        name.to_owned()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

impl Words {
    pub(super) fn set(&self, tables: Vec<Arc<Table>>) {
        self.0.replace(tables);
    }

    /// What can stand at `at` in `sql`, and how many bytes before it are the beginning of that.
    pub(super) fn at(&self, sql: &str, at: usize) -> (Vec<Suggested>, usize) {
        if sql.len() > LONGEST {
            return (Vec::new(), 0);
        }
        // What is named in another statement says nothing of this one.
        let now = at_cursor(&statements(sql), at).filter(|now| now.start <= at && at <= now.end);
        let (sql, at) = match now {
            Some(now) => (sql.get(now.clone()).unwrap_or_default(), at - now.start),
            None => (sql, at),
        };
        let before = sql.get(..at).unwrap_or_default();
        let length: usize = before
            .chars()
            .rev()
            .take_while(|letter| is_of_name(*letter))
            .map(char::len_utf8)
            .sum();
        let (rest, begun) = before.split_at(before.len() - length);
        if begun.starts_with(|first: char| first.is_numeric()) || is_in_text(sql, at) {
            return (Vec::new(), length);
        }
        let of = rest.strip_suffix('.').map(|rest| {
            let length: usize = rest
                .chars()
                .rev()
                .take_while(|letter| is_of_name(*letter))
                .map(char::len_utf8)
                .sum();
            rest.get(rest.len() - length..).unwrap_or_default()
        });
        if begun.is_empty() && of.is_none() {
            return (Vec::new(), length);
        }
        let tables = self.0.borrow();
        let names = names_in(sql);
        let mut all = Vec::new();
        let columns = |table: &Table, all: &mut Vec<Suggested>| {
            all.extend(table.columns.iter().map(|column| Suggested {
                name: column.name.clone(),
                text: written(&column.name),
                kind: CompletionItemKind::FIELD,
                detail: column.declared.clone(),
            }));
        };
        if let Some(of) = of {
            if let Some(table) = table_of(&tables, &names, of) {
                columns(table, &mut all);
            }
        } else {
            let is_named = |table: &&Arc<Table>| names.iter().any(|name| name.eq_ignore_ascii_case(&table.name));
            for table in tables.iter().filter(is_named) {
                columns(table, &mut all);
            }
            all.extend(tables.iter().map(|table| Suggested {
                name: table.name.clone(),
                text: written(&table.name),
                kind: CompletionItemKind::CLASS,
                detail: String::new(),
            }));
            all.extend(WORDS.iter().map(|word| Suggested {
                name: (*word).to_owned(),
                text: (*word).to_owned(),
                kind: CompletionItemKind::KEYWORD,
                detail: String::new(),
            }));
        }
        let begins = begun.to_lowercase();
        // Someone who has written all of it wants a new line from Enter, and no suggestion.
        if all.iter().any(|one| one.name.to_lowercase() == begins) {
            return (Vec::new(), length);
        }
        let mut seen = HashSet::new();
        all.retain(|one| one.name.to_lowercase().starts_with(&begins) && seen.insert(one.name.to_lowercase()));
        all.truncate(MOST);
        (all, length)
    }
}

/// The table that `called` stands for in a statement with these `names`: its own, or one it was given with `AS` or without.
fn table_of<'a>(tables: &'a [Arc<Table>], names: &[String], called: &str) -> Option<&'a Arc<Table>> {
    let find = |name: &str| tables.iter().find(|table| table.name.eq_ignore_ascii_case(name));
    find(called).or_else(|| {
        let at = names
            .iter()
            .enumerate()
            .filter(|(_, name)| name.eq_ignore_ascii_case(called));
        let mut at = at;
        at.find_map(|(at, _)| {
            let before = names.get(at.checked_sub(1)?)?;
            let name = if before.eq_ignore_ascii_case("AS") {
                names.get(at.checked_sub(2)?)?
            } else {
                before
            };
            find(name)
        })
    })
}

impl CompletionProvider for Words {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<gpui_kit::Result<CompletionResponse>> {
        let (all, length) = self.at(&text.to_string(), offset);
        let range = LineRange {
            start: text.offset_to_position(offset - length),
            end: text.offset_to_position(offset),
        };
        let items = all.into_iter().map(|one| CompletionItem {
            label: one.name,
            kind: Some(one.kind),
            detail: Some(one.detail).filter(|detail| !detail.is_empty()),
            text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                range,
                new_text: one.text,
            })),
            ..CompletionItem::default()
        });
        Task::ready(Ok(CompletionResponse::Array(items.collect())))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        let mut letters = new_text.chars();
        letters.next().is_some_and(|letter| is_of_name(letter) || letter == '.') && letters.next().is_none()
    }
}
