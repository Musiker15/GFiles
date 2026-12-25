//! The open folders with a password as the sidebar shows them. The window that opens them says here which there are.

use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use std::path::PathBuf;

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

/// Shows these.
pub fn show(all: Vec<Open>, cx: &mut App) {
    if open(cx) != all {
        cx.set_global(Locked(all));
    }
}
