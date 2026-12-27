//! Where a file's copy is written. One that replaces a file is made beside it first, and takes its place only once it
//! is whole (and checked), so a copy that fails or is stopped leaves the file that was there.

use super::FileError;
use super::names::clear;
use glint_model::entries::attr::READONLY;
use glint_win::files::{attributes, move_no_replace, move_replacing, set_attributes};
use glint_win::security::inheritance::take_rights;
use std::ffi::OsString;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// What ends the name of a copy that isn't whole yet.
const ENDING: &str = "copying";

/// A copy made beside the file it is to replace, deleted when it is dropped before it took its place.
pub(super) struct Beside {
    at: PathBuf,
    placed: bool,
}

impl Beside {
    /// A name in the folder of `to` that nothing has.
    pub(super) fn of(to: &Path) -> Beside {
        /// The longest that a name can be, in UTF-16 units.
        const LONGEST: usize = 255;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let ending = format!(".{}-{number}.{ENDING}", std::process::id());
            let mut name = to.file_name().unwrap_or_default().to_os_string();
            if name.encode_wide().count() + ending.len() > LONGEST {
                name = OsString::from("file");
            }
            name.push(ending);
            let at = to.with_file_name(name);
            if std::fs::symlink_metadata(&at).is_err() {
                return Beside { at, placed: false };
            }
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.at
    }

    /// Puts the copy in the place of the file at `to`, with the rights of that file.
    ///
    /// # Errors
    ///
    /// When the file is in use, or Windows won't let it be replaced. It stays then, and the copy goes.
    pub(super) fn replace(mut self, to: &Path) -> Result<(), FileError> {
        if std::fs::symlink_metadata(to).is_err() {
            // It has gone by now.
            move_no_replace(&self.at, to).map_err(FileError::Copy)?;
            self.placed = true;
            return Ok(());
        }
        take_rights(to, &self.at).map_err(FileError::Rights)?;
        // Windows replaces no file that is read-only.
        let before = attributes(to).map_err(FileError::Copy)?;
        clear(to, READONLY);
        if let Err(error) = move_replacing(&self.at, to) {
            if before & READONLY != 0 {
                crate::fsx::tidy(set_attributes(to, before));
            }
            return Err(FileError::Copy(error));
        }
        self.placed = true;
        Ok(())
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        // A copy that Windows stopped or couldn't make is gone already.
        if !self.placed && std::fs::symlink_metadata(&self.at).is_ok() {
            clear(&self.at, READONLY);
            crate::fsx::tidy(std::fs::remove_file(&self.at));
        }
    }
}
