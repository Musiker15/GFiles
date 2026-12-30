//! GFiles' command line. `gfiles` in a terminal (crates/fg-console) starts `GFiles.exe --cli …`, which answers here: it
//! prints to its standard output and ends with a code, and never shows a window of its own.
//!
//! What is open in GFiles is known by the processes of its windows. Each of them answers on a pipe ([`pipe`]) that only
//! programs of the same account can open. The words are English everywhere, so that scripts get the same on every PC.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod args;
mod help;
pub mod pipe;
mod run;
mod talk;

pub use run::{Home, asked, run};
pub use talk::{Answer, Ask, Name, Pane, State, Tab, Whose, Window};

#[cfg(test)]
mod tests;
