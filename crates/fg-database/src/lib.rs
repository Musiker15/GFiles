//! Databases of `SQLite` as the window for them shows and changes them. They are read and written by the `SQLite` that
//! Windows has.
//!
//! [`Session`] opens one on a thread of its own, which every question goes to. [`Open::catalog`] says what is in it. The rows
//! of a table are asked for in two steps, so that a table of millions opens as fast as a small one: [`Open::page`] finds which
//! rows there are, as their keys, and [`Open::cells`] reads those that are in view.
//!
//! What is changed is gathered in [`Changes`], which knows nothing of the database. [`Open::write`] writes all of it or nothing.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod alter;
mod catalog;
mod cell;
mod change;
mod definition;
mod export;
mod filter;
mod import;
mod open;
mod rows;
mod script;
mod session;
mod sql;
mod structure;
mod text;
mod write;

pub use alter::{Alter, NewColumn, NotAltered};
pub use catalog::{Catalog, Column, Kind as TableKind, Table};
pub use cell::{Cell, Content, SHORT};
pub use change::{Change, Changes, Key, RowChange, RowId, Set, TableChanges, is_same};
pub use definition::{Anew, default_of, shown_default};
pub use export::{Format, NotExported};
pub use filter::{Condition, Test};
pub use glint_win::sqlite::{Kind, Refused, Value};
pub use import::{Field, Import, Imported, NotImported, Preview, Taken, preview};
pub use open::Open;
pub use rows::{Asked, Keys, PAGE, PAGE_WITHOUT_KEYS, Page, Which};
pub use script::{Danger, at_cursor, dangers, is_in_text, names_in, statements};
pub use session::{Answer, Session, Stopper};
pub use sql::{MOST_ROWS, NotRun, Outcome, Rows};
pub use structure::{Index, Link, Structure, Trigger};
pub use text::{Line, cells_of, pasted, pretty, tabbed, text_of, typed};
pub use write::{Conflict, How, NotWritten};

/// `name` as SQL names a table or a column by it, whatever is in it.
#[must_use]
pub fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests;
