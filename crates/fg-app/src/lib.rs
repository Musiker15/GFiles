//! The app, called `GFiles`: Files' window (`fg_shell`) around Glint's engine, started and measured here.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod app;
pub mod bench;

#[cfg(test)]
mod tests;
