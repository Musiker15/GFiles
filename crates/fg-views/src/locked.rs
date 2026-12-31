//! The open folders with a password as the sidebar shows them. The window that opens them says here which there are.

use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use std::path::{Path, PathBuf};

/// An open one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// Where it is, encrypted.
    pub folder: PathBuf,
    /// What it is called.
    pub name: String,
    /// Where it is while it is open.
    pub place: Location,
}

/// What someone wants of an open one, which is the folder it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Locks it.
    Lock(PathBuf),
    /// Gives it another password.
    Password(PathBuf),
    /// Makes an ordinary folder of it.
    Unprotect(PathBuf),
}

/// All of them, in every window of the app.
#[derive(Default)]
pub(crate) struct Locked(Vec<Open>);

impl Global for Locked {}

/// Those that are open.
#[must_use]
pub fn open(cx: &App) -> &[Open] {
    cx.try_global::<Locked>().map_or(&[], |all| &all.0)
}

/// Whether the file at `path` is in one that is open.
pub(crate) fn is_in_one(path: &Path, cx: &App) -> bool {
    open(cx).iter().any(|open| {
        let place = open.place.to_path_buf();
        let mut parts = path.components();
        !place.as_os_str().is_empty()
            && place.components().all(|part| {
                parts
                    .next()
                    .is_some_and(|of| of.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
            })
    })
}

/// Shows these.
pub fn show(all: Vec<Open>, cx: &mut App) {
    if open(cx) != all {
        cx.set_global(Locked(all));
    }
}
