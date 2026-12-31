//! Whether the product that an installer package (`.msi`) installs is there already: only then its menu offers to repair and to
//! uninstall it.

use super::system::{self, System};
use glint_core::host::async_runtime::spawn_blocking;
use glint_kit::kit::prelude::*;
use glint_model::entries::{FileEntry, is_online_only};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// How long a menu waits for the answer. On a drive of this PC it takes a few milliseconds.
const WAITS: Duration = Duration::from_millis(80);

/// A package, and which state of its file was read.
type Read = (PathBuf, u64, i64);

/// What a package that was read says of its product's code.
type Known = (Read, Option<String>);

/// The code of the product that the package read last installs, if it has one. Only the file is remembered: whether that is
/// installed can change while it lies there.
#[derive(Clone, Default)]
struct Last(Arc<Mutex<Option<Known>>>);

impl Global for Last {}

/// Whether what the package `entry` installs is installed. `None` when that isn't known in time, or would download the file
/// first.
pub(super) fn is_installed(entry: &FileEntry, cx: &App) -> Option<bool> {
    if is_online_only(entry) {
        return None;
    }
    let last = cx.try_global::<Last>().cloned().unwrap_or_default();
    let system = system::system(cx);
    let read = (entry.path.clone(), entry.size, entry.modified);
    let (says, answer) = mpsc::channel();
    drop(spawn_blocking(move || {
        says.send(ask(&last, read, system.as_ref())).ok();
    }));
    answer.recv_timeout(WAITS).ok()
}

/// As [`is_installed`], for as long as it takes.
fn ask(last: &Last, read: Read, system: &dyn System) -> bool {
    let kept = || last.0.lock().unwrap_or_else(PoisonError::into_inner);
    let known = kept()
        .as_ref()
        .filter(|(of, _)| *of == read)
        .map(|(_, code)| code.clone());
    let code = known.unwrap_or_else(|| {
        let code = system.product_code(&read.0);
        *kept() = Some((read, code.clone()));
        code
    });
    code.is_some_and(|code| system.is_installed(&code))
}

pub(super) fn init(cx: &mut App) {
    cx.set_global(Last::default());
}
