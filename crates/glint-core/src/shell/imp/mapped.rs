//! Shares with a drive letter.

use super::super::Error;
use super::drives::letter_of;
use crate::watch::{self, FolderWatcher};
use glint_win::network::{self, Mapping};
use glint_win::window::Hwnd;
use std::io;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_DEVICE_IN_USE, ERROR_OPEN_FILES, WIN32_ERROR};

/// Gives a share its letter. Whether it has it: not when the person closed Windows' question for the account.
///
/// # Errors
///
/// When Windows doesn't connect it, with its reason.
pub(crate) fn map_drive(owner: isize, mapping: &Mapping) -> Result<bool, Error> {
    // Windows' question belongs over the window.
    let owner = (owner != 0).then(|| Hwnd::from_raw(owner));
    match network::map_drive(owner, mapping) {
        Ok(()) => Ok(true),
        Err(error) if is(&error, ERROR_CANCELLED) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Takes the letter off the share at `root`, which is `Z:\` or the like, with no folder of this app's open there.
///
/// # Errors
///
/// [`Error::StillCopying`] and [`Error::StillOpen`] when it is in use, and otherwise what Windows says.
pub(crate) fn unmap_drive(root: &Path, watcher: Option<&FolderWatcher>) -> Result<(), Error> {
    let letter = char::from(letter_of(root).ok_or(Error::NotADrive)?);
    let root = format!("{letter}:\\");
    if crate::queue::is_at(Path::new(&root)) {
        return Err(Error::StillCopying);
    }
    let _freed = crate::host::previews::release(std::slice::from_ref(&root));
    let take = || network::unmap_drive(letter);
    let taken = match watcher {
        Some(watcher) => watch::without(watcher, &root, take),
        None => take(),
    };
    taken.map_err(|error| {
        if is(&error, ERROR_OPEN_FILES) || is(&error, ERROR_DEVICE_IN_USE) {
            Error::StillOpen
        } else {
            error.into()
        }
    })
}

fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(code.0.cast_signed())
}
