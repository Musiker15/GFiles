//! Starts that never got as far as a window. A folder whose files bring the app down would come back with the tabs at
//! every start, and the app would never open again. So a start is counted before the tabs come back, and the count is
//! gone once their first folder has been there for a while, or the app is ended as usual: after two starts that didn't
//! get there, the next one opens the home page, and the tabs are kept in a copy of the saved state.

use crate::NAME;
use std::path::{Path, PathBuf};

/// The count, beside `state.json`.
const COUNT: &str = "starting";
/// The copy of the saved state with the tabs that didn't come back.
const COPY: &str = "state.before-crash.json";
/// How many starts in a row may fail before the tabs are left out.
const FAILED: u32 = 2;

/// What a start brings back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Restore {
    /// Last time's tabs.
    Session,
    /// None of them. The saved state with them is kept at this path.
    HomePage(PathBuf),
}

/// Counts this start, in the app's data folder `dir`, and says what it brings back. Before `state.json` is written.
pub(crate) fn begin(dir: &Path) -> Restore {
    let count = dir.join(COUNT);
    let failed = std::fs::read_to_string(&count)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let copy = dir.join(COPY);
    if failed == FAILED
        && let Err(error) = std::fs::copy(dir.join("state.json"), &copy)
    {
        glint_core::crash::note(format_args!("{NAME} couldn't keep the last tabs: {error}"));
    }
    let counted =
        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&count, failed.saturating_add(1).to_string()));
    if let Err(error) = counted {
        glint_core::crash::note(format_args!("{NAME} couldn't count its start: {error}"));
    }
    if failed >= FAILED {
        Restore::HomePage(copy)
    } else {
        Restore::Session
    }
}

/// This start got there.
pub(crate) fn passed(dir: &Path) {
    let count = dir.join(COUNT);
    if let Err(error) = std::fs::remove_file(count)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        glint_core::crash::note(format_args!("{NAME} couldn't clear the count of its starts: {error}"));
    }
}
