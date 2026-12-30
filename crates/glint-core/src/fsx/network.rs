//! Whether a path is on another computer, and the folders a server shares.

use super::sort::sort_entries;
use super::{Entry, Error};
use crate::remote::smb;
use glint_index::query::Excludes;
use glint_model::entries::attr::HIDDEN;
use glint_model::paths::{into_text, server_alone};
use glint_win::volumes::{DriveType, drive_type};
use std::io;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

/// The folders on this PC in which an app shows what is on another computer.
static SHOWN_IN: Folders = Folders::new();
/// The folders on this PC in which an app shows what is encrypted on the disk.
static LOCKED: Folders = Folders::new();

/// Some folders, in lower case and without a `\` at the end.
struct Folders(RwLock<Vec<String>>);

impl Folders {
    const fn new() -> Self {
        Self(RwLock::new(Vec::new()))
    }

    fn set(&self, folders: &[String]) {
        let folders = folders
            .iter()
            .map(|folder| folder.trim_end_matches('\\').to_lowercase());
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = folders.collect();
    }

    fn any(&self) -> bool {
        !self.0.read().unwrap_or_else(PoisonError::into_inner).is_empty()
    }

    /// Whether `path` is one of them, or in one.
    fn have(&self, path: &str) -> bool {
        let folders = self.0.read().unwrap_or_else(PoisonError::into_inner);
        if folders.is_empty() {
            return false;
        }
        let path = path.to_lowercase();
        let is_in = |folder: &String| {
            let rest = path.strip_prefix(folder.as_str());
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
        };
        folders.iter().any(is_in)
    }
}

/// Held by a test as long as it sets one of the two lists: they are one for all tests.
#[cfg(test)]
pub(crate) static SET_BY_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Says that what is in `folders` on this PC is really on another computer: an app put it there.
pub fn set_remote_folders(folders: &[String]) {
    SHOWN_IN.set(folders);
}

/// Says that what is in `folders` is encrypted on the disk: an app shows it there.
pub fn set_locked_folders(folders: &[String]) {
    LOCKED.set(folders);
}

/// Whether a folder of [`set_locked_folders`] is open now.
#[must_use]
pub fn any_locked_folder() -> bool {
    LOCKED.any()
}

/// Whether `path` is one of the folders of [`set_locked_folders`], or in one. Nothing about what is there may be kept
/// on the disk, no name and no picture.
#[must_use]
pub fn in_locked_folder(path: &Path) -> bool {
    // The lossy text of a name that isn't valid Unicode still begins with the folder it is in.
    LOCKED.have(&into_text(path.to_path_buf()))
}

/// Whether `path` is one of the folders of [`set_remote_folders`], or in one.
#[must_use]
pub fn in_remote_folder(path: &str) -> bool {
    // What is encrypted on the disk is used like that too: it has no Recycle Bin.
    SHOWN_IN.have(path) || LOCKED.have(path)
}

/// On a network share or a mapped network drive: that computer decides who may open what.
#[must_use]
pub fn on_other_computer(path: &str) -> bool {
    if in_remote_folder(path) {
        return true;
    }
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    path.get(..3)
        .is_some_and(|root| drive_type(Path::new(root)) == DriveType::Remote)
}

/// The folders `server` shares, as File Explorer lists them; its administrative ones (C$, ADMIN$) are
/// marked hidden, and show with hidden files.
///
/// # Errors
///
/// When Windows can't list the server's shares.
pub(super) fn shares(server: &str) -> io::Result<Vec<Entry>> {
    Ok(glint_win::network::shares(server)?
        .into_iter()
        .map(|share| Entry {
            name: share.name,
            dir: true,
            attrs: if share.hidden { HIDDEN } else { 0 },
            ..Entry::default()
        })
        .collect())
}

/// What the server that `path` names on its own (`\\nas`) shares, each with its path and in the list's order: the hidden
/// ones only when asked, and none with a name that `exclude` leaves out. The server is signed in to first. None for any
/// other path.
///
/// # Errors
///
/// When Windows doesn't sign in to the server, or can't list what it shares.
pub(crate) fn shares_at(path: &str, hidden: bool, exclude: &[String]) -> Option<Result<Vec<Entry>, Error>> {
    server_alone(path)?;
    let read = || {
        // Reached by another name of the server, its shares are at that name.
        let path = smb::ensure(path)?.unwrap_or_else(|| path.to_owned());
        let mut shared = shares(smb::server_of(&path)).map_err(Error::Folder)?;
        let excludes = Excludes::new(exclude);
        shared.retain(|share| {
            (hidden || share.attrs & HIDDEN == 0) && !excludes.name(into_text(&share.name).as_bytes(), None)
        });
        sort_entries(&mut shared);
        for share in &mut shared {
            share.path = Some(Path::new(&path).join(&share.name));
        }
        Ok(shared)
    };
    Some(read())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;

    #[test]
    fn a_folder_that_shows_another_computer_counts_as_one_with_all_in_it() {
        let _alone = SET_BY_TESTS.lock().unwrap_or_else(PoisonError::into_inner);
        set_remote_folders(&[r"C:\GFiles tests\NAS\".into()]);
        for there in [r"c:\gfiles tests\nas", r"C:\GFiles tests\NAS\a\b.txt"] {
            assert!(on_other_computer(there), "{there}");
        }
        assert!(!in_remote_folder(r"C:\GFiles tests\NAS 2"));
        set_remote_folders(&[]);
        assert!(!in_remote_folder(r"C:\GFiles tests\NAS"));
    }

    #[test]
    fn a_name_that_is_no_text_is_in_its_locked_folder_too() {
        let _alone = SET_BY_TESTS.lock().unwrap_or_else(PoisonError::into_inner);
        set_locked_folders(&[r"C:\GFiles tests\safe".into()]);
        let odd = std::ffi::OsString::from_wide(&[0x61, 0xD800]);
        assert!(in_locked_folder(&Path::new(r"C:\GFiles tests\safe").join(&odd)));
        assert!(!in_locked_folder(&Path::new(r"C:\GFiles tests").join(&odd)));
        set_locked_folders(&[]);
    }
}
