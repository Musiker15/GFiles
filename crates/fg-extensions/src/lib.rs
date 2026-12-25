//! Extensions: folders with a manifest and JavaScript that add commands and previews.
//!
//! The JavaScript runs in a process of its own, this program started again ([`worker()`]). That process has no way to files,
//! the network or the clipboard: for each it asks the program that started it, which looks at what the person allowed
//! ([`run()`]). It runs at low integrity too, with a limit to its memory, and can start no program.
//!
//! How to write one is in `docs/extensions.md`.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod github;
mod installed;
mod manifest;
mod net;
mod package;
mod reach;
mod run;
#[cfg(test)]
mod tests;
mod wire;
mod worker;

pub use github::Address;
pub use installed::{Agreed, Installed, Store, Wrong};
pub use manifest::{Command, Manifest, On, Preview, Reads, Rights, Text};
pub use package::Ready;
pub use run::{Item, Job, Outcome, Part, run, run_with};
pub use worker::worker;

use std::io;

/// Why an extension can't be read, installed or run.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// There is no `extension.json`.
    #[error("there is no extension.json in it")]
    NoManifest,
    /// Something in the manifest is wrong, as this says.
    #[error("extension.json: {0}")]
    Manifest(String),
    /// It has more files, or larger ones, than an extension may.
    #[error("it is too large")]
    TooLarge,
    /// The zip can't be read.
    #[error("the zip is damaged")]
    Zip,
    /// It isn't the address of a repository on GitHub.
    #[error("that isn't an address of a repository on GitHub")]
    NotGitHub,
    /// There is nothing at the address.
    #[error("there is nothing at this address")]
    NotThere,
    /// The network, or what answered.
    #[error("{0}")]
    Network(String),
    /// It took too long, or did more than its process may, and was ended.
    #[error("the extension stopped answering")]
    Stopped,
    /// More is selected than an extension can be told.
    #[error("too much is selected")]
    TooMany,
    /// The person ended it.
    #[error("stopped")]
    Cancelled,
    /// What the extension threw.
    #[error("{0}")]
    Threw(String),
    /// Windows.
    #[error(transparent)]
    Io(#[from] io::Error),
}
