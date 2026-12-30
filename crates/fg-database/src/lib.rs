//! Databases of `SQLite` as the window for them shows and changes them. They are read and written by the `SQLite` that
//! Windows has.
//!
//! [`Session`] opens one on a thread of its own, which every question goes to. [`Open::catalog`] says what is in it. The rows
//! of a table are asked for in two steps, so that a table of millions opens as fast as a small one: [`Open::page`] finds which
//! rows there are, as their keys, and [`Open::cells`] reads those that are in view.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod catalog;
mod cell;
mod filter;
mod open;
mod rows;
mod session;
mod text;

pub use catalog::{Catalog, Column, Kind as TableKind, Table};
pub use cell::{Cell, Content, SHORT};
pub use filter::{Condition, Test};
pub use glint_win::sqlite::{Kind, Refused, Value};
pub use open::Open;
pub use rows::{Asked, Keys, PAGE, PAGE_WITHOUT_KEYS, Page, Which};
pub use session::{Answer, Session};
pub use text::{pretty, tabbed, text_of};

/// `name` as SQL names a table or a column by it, whatever is in it.
#[must_use]
pub fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(test)]
mod tests;
