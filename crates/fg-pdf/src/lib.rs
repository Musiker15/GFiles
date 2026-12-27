//! Tools for PDFs on this PC: several as one, pages in another order, turned, taken out or as files of their own, less
//! room, and a password. Nothing is sent anywhere, and no file is changed: each tool makes new ones beside it.
//!
//! A PDF comes from anywhere, so none is read in the program itself. A process of its own (`worker`) gets the bytes and
//! gives back those of the new files; it has the right to write nothing and a limit for its memory. What it says is
//! put in its place by `glint_core::actions`, which never writes over anything.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod apart;
mod combine;
mod document;
mod fields;
mod objects;
mod pages;
mod places;
mod run;
mod smaller;
mod structure;
mod trouble;
mod wire;
mod worker;

#[cfg(test)]
mod tests;

pub use pages::Page;
pub use run::{Error, Source, Task, look, look_with, make, make_with, plain, plain_with};
pub use smaller::Level;
pub use trouble::What;
pub use wire::{Facts, Work};
pub use worker::worker;
