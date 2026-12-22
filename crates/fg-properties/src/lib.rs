//! What the properties window shows of files, folders and drives, and how it changes them. It has no window of its own:
//! every call here blocks, and is made off the UI thread.
//!
//! Nothing here reads the contents of a file that is only online, which would download it.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod change;
mod combined;
mod count;
mod drive;
mod overview;
mod subject;
mod window;

#[cfg(test)]
mod tests;

pub use change::{Flags, set_flags, unblock};
pub use combined::{Combined, combine};
pub use count::{Totals, count};
pub use drive::{format_dialog, set_label};
pub use overview::{About, COMPRESSED, DriveAbout, LinkKind, about, drive};
pub use subject::{Page, Subject, pages, subject};
pub use window::never_maximized;
