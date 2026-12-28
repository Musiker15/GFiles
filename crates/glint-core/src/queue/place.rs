//! Where a file's copy is written. A big one, and one that replaces a file, is made under another name first, and gets
//! its own only once it is whole (and checked). So a copy that fails or is stopped leaves the file that was there, and
//! one cut off by a crash is never taken for the file.

use super::names::clear;
use super::{FileError, exact};
use glint_model::entries::attr::READONLY;
use glint_model::paths::into_text;
use glint_win::files::{attributes, move_no_replace, move_replacing, set_attributes};
use glint_win::security::inheritance::take_rights;
use glint_win::text::exact_path;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What ends the name of a copy that isn't whole yet.
const ENDING: &str = "copying";

/// Whether `path` is named as a copy that isn't whole yet.
pub(super) fn is_rest(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == ENDING)
}

/// A copy made beside its place, deleted when it is dropped before it took that.
pub(super) struct Beside {
    at: PathBuf,
    placed: bool,
}

impl Beside {
    /// A name in the folder of `to` that nothing has.
    pub(super) fn of(to: &Path) -> Beside {
        /// The longest that a name can be: in UTF-16 units for Windows, but in bytes on many a server.
        const LONGEST: usize = 255;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let ending = format!(".{}-{number}.{ENDING}", std::process::id());
            let mut name = to.file_name().unwrap_or_default().to_os_string();
            if into_text(&name).len() + ending.len() > LONGEST {
                name = OsString::from("file");
            }
            name.push(ending);
            let at = to.with_file_name(name);
            if exact::symlink_metadata(&at).is_err() {
                return Beside { at, placed: false };
            }
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.at
    }

    /// Gives the copy its name `to`, which nothing has.
    ///
    /// # Errors
    ///
    /// When something has the name by now, or Windows can't rename the copy, which goes then.
    pub(super) fn settle(mut self, to: &Path) -> Result<(), FileError> {
        wait_until_free(&self.at);
        move_no_replace(&self.at, to).map_err(FileError::Copy)?;
        self.placed = true;
        Ok(())
    }

    /// Puts the copy in the place of the file at `to`, with the rights of that file.
    ///
    /// # Errors
    ///
    /// When the file is in use, or Windows won't let it be replaced. It stays then, and the copy goes.
    pub(super) fn replace(mut self, to: &Path) -> Result<(), FileError> {
        if exact::symlink_metadata(to).is_err() {
            // It has gone by now.
            return self.settle(to);
        }
        wait_until_free(&self.at);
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

/// Waits until no program holds the copy at `path` in a way that keeps it from being renamed or deleted, as a virus
/// scanner may that looks at each new file. For some seconds at most.
fn wait_until_free(path: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
    use windows::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_REPARSE_POINT};
    const LONGEST: Duration = Duration::from_secs(5);
    let start = Instant::now();
    let held = || {
        std::fs::File::options()
            .access_mode(DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(exact_path(path))
            .is_err_and(|e| e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0.cast_signed()))
    };
    while held() && start.elapsed() < LONGEST {
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        // A copy that Windows stopped or couldn't make is gone already.
        if !self.placed && exact::symlink_metadata(&self.at).is_ok() {
            clear(&self.at, READONLY);
            wait_until_free(&self.at);
            crate::fsx::tidy(exact::remove_file(&self.at));
        }
    }
}
