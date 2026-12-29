//! Rules for the files of a folder: conditions, and what becomes of a file that meets them. It is moved, renamed or
//! goes to the Recycle Bin.
//!
//! Nothing here changes a file. [`files()`] lists a folder, [`Folder::chosen`] says which rule each file goes by, and
//! [`plan()`] what comes of it; the explorer carries that out as one step of Undo. [`Settling`] and [`Handled`] are for
//! rules that run by themselves: they leave alone what is still being written, and what someone took back.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod by_itself;
mod files;
mod limits;
mod plan;
mod rule;
mod saved;

pub use by_itself::{Handled, Known, QUIET, Settling, is_free};
pub use files::{File, files};
pub use limits::{Refused, refused, refused_target};
pub use plan::{Becomes, Chosen, Names, Step, Why, plan, still_there};
pub use rule::{Action, Age, Conditions, Folder, Kind, Rule, Size};
pub use saved::{AtThem, Saved, folder};

#[cfg(test)]
mod tests;
