//! files-glint: a window in Files' layout and colors, around Glint's views and engine. Stage 0 is a spike: what
//! stays is the start (`app`), the identifier and the theme; the layout (`shell`) is thrown away later.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod app;
pub mod bench;
pub mod shell;

#[cfg(test)]
mod tests;
