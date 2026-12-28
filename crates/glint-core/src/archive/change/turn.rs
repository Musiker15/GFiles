//! One change to an archive at a time. Each writes a whole new archive from the one it read, so of two at once the later
//! one would lose what the other did, or fail once all its work is done.

use super::super::Failure;
use super::super::add::settled;
use super::super::compress::Error as CompressError;
use glint_model::paths::into_text;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, LazyLock, Mutex, PoisonError};
use std::time::Duration;

/// The archives that are being changed, by their real path in lowercase.
static CHANGING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Mutex::default);
static ONE_IS_DONE: Condvar = Condvar::new();

/// Being the one that changes an archive, until it is dropped.
pub(super) struct Turn(String);

impl Turn {
    /// Waits until nobody else changes `archive`.
    ///
    /// # Errors
    ///
    /// When there is no such file, or `cancel` is set while waiting.
    pub(super) fn wait(archive: &Path, cancel: &AtomicBool) -> Result<Turn, super::super::Error> {
        let real = settled(|| fs::canonicalize(archive)).map_err(Failure::from)?;
        let key = into_text(&real).to_lowercase();
        let mut changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        while !changing.insert(key.clone()) {
            if cancel.load(Ordering::Relaxed) {
                return Err(CompressError::Cancelled.into());
            }
            // Not only until it is told, as nobody tells of a cancel.
            let waited = ONE_IS_DONE.wait_timeout(changing, Duration::from_millis(50));
            changing = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        Ok(Turn(key))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        CHANGING.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
        ONE_IS_DONE.notify_all();
    }
}
