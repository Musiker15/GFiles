//! The window for a database of `SQLite`: its tables at the start, the rows of the one shown beside them, and what is in the cell
//! that is looked at. It is read by `fg-database`, on threads of its own.

mod cell;
mod edits;
mod filter;
mod forms;
mod grid;
mod jobs;
mod rows;
mod save;
mod sql;
mod structure;
mod transfer;
mod window;

pub use edits::has_unsaved;
pub use save::sweep_copies;
pub use window::DatabaseWindow;

#[cfg(test)]
pub(crate) use jobs::write_whole;
#[cfg(test)]
pub(crate) use rows::Rows;
#[cfg(test)]
pub(crate) use sql::SqlView;

use fg_database::{Kind, Refused};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use std::path::{Path, PathBuf};

/// What the window asks of the app it is part of.
pub trait Host {
    /// Has the user say where a file called `name` is to be saved. `None` where they don't.
    fn save_as(&self, name: &str, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>>;

    /// Has the user choose a file whose rows are read into a table. `None` where they don't.
    fn open_rows(&self, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>>;

    /// The folder in which a copy of a database is kept before it is written to. `None` where there is none.
    fn copies(&self) -> Option<PathBuf>;

    /// Whether the file at `path` is on another computer.
    fn is_remote(&self, path: &Path) -> bool;

    /// What was run on the database at `path` before, the last first.
    fn history(&self, path: &Path) -> Vec<String>;

    /// Keeps `history` as what was run on the database at `path`. Nothing is kept if it is empty.
    fn keep_history(&self, path: &Path, history: Vec<String>, cx: &mut App);

    /// The names of the programs that have the file at `path` open.
    fn holders(&self, path: &Path, cx: &mut App) -> Task<Vec<String>>;
}

/// Why it couldn't be, to be read by people.
fn why(refused: &Refused) -> SharedString {
    match refused.kind {
        Kind::Missing => t!("Windows has no SQLite here."),
        Kind::Locked => t!("Another program has the database locked."),
        Kind::Stopped => t!("It was stopped."),
        Kind::ReadOnly => t!("The database can't be written to."),
        Kind::CannotOpen => t!("The file can't be opened."),
        Kind::NoDatabase => t!("This is no SQLite database, or it is encrypted."),
        Kind::Damaged => t!("The database is damaged."),
        Kind::Full => t!("The drive is full."),
        Kind::Rule | Kind::Other => refused.says.clone().into(),
    }
}
