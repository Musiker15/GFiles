//! Git repositories, with the `git` that is installed: how someone signs in, their hooks and their filters are then the
//! ones they set up for it, and nothing of that is kept here. It has no window, and every call that starts `git` blocks.
//!
//! Looking at a repository runs nothing that the repository brings along ([`Git::reading`]). What someone asks for
//! ([`Git::doing`]) runs as it does in a console.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod act;
mod names;
mod read;
mod repo;
mod run;
mod settings;

#[cfg(test)]
mod tests;

pub use act::{Changes, Clone, Moved};
pub use names::{address, is_branch_name, name_of_address};
pub use read::{Branch, Change, Commit, Commits, Status};
pub use repo::{Head, Repo, Underway};
pub use run::{Error, Git, Progress};
