//! What quick search finds beside files: programs, Windows' settings, the browsers' bookmarks, and results of sums.
//! Nothing here draws or runs on its own: the shell asks from a thread that may wait.

// A test panics when it fails.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod bookmarks;
pub mod calculator;
pub mod matching;
pub mod started;
