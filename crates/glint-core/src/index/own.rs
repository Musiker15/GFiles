//! A portable copy's own index of the drives, for a PC where no installed copy has turned the service on. A process
//! beside this one reads them with the account's rights and ends with it: nothing is installed, nobody is asked, and
//! nothing stays on the PC. What it read is in memory only, unless it is to be kept beside the portable copy.

use super::{BundledError, bundled};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::portable;
use crate::said;
use glint_index::client;
use glint_model::english;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the index may take to end. One that is kept is saved first, maybe on a slow stick.
const ENDS_WITHIN: Duration = Duration::from_secs(60);

/// How long a new one may take until it answers, which it does before it has read a drive.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/// Whether there is to be one, and whether it is kept for the next start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// It reads the drives while this copy runs.
    pub on: bool,
    /// What it read is saved beside this copy, with the names of the files on the drives.
    pub keep: bool,
}

/// Why the index couldn't be started or ended.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Its program isn't there.
    #[error(transparent)]
    NoProgram(#[from] BundledError),
    /// The one before is still saving what it read.
    #[error("{}", said(english!("The index is still being saved. Try again in a moment."), &[]))]
    Busy,
    /// The program couldn't be started, or what was kept couldn't be deleted.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The task was cancelled or panicked.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Whether this copy may have an index of its own. Any other than a portable one turns on the service.
#[must_use]
pub fn can_run() -> bool {
    portable::is_portable()
}

/// Whether what answers now is such an index, and not the service.
pub(crate) fn answers() -> bool {
    client::own::is_running() && client::status().is_ok_and(|status| status.own)
}

/// Where a kept index is.
fn folder() -> Option<PathBuf> {
    portable::own_data().map(|data| data.join("index"))
}

/// The changes asked for, counted.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// What was done last. Process-wide, as there is one index for all windows.
static DONE: Mutex<Wanted> = Mutex::new(Wanted { on: false, keep: false });

/// Starts or ends the index as `wanted` says, and deletes what was kept once it isn't to be kept any more. When
/// several changes come at once, the last one counts. In a copy that isn't portable it does nothing.
///
/// # Errors
///
/// When the program isn't there or can't be started, when the index before is still being saved, and when what it kept
/// can't be deleted.
pub async fn set(wanted: Wanted) -> Result<(), Error> {
    let Some(folder) = folder() else {
        return Ok(());
    };
    let turn = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    spawn_blocking(move || {
        let mut done = DONE.lock().unwrap_or_else(PoisonError::into_inner);
        let is_so = *done == wanted && wanted.on == client::own::is_running() && (wanted.on || !folder.exists());
        // What is kept belongs to the one that has the folder, when this copy is open twice.
        let ours = !portable::held_elsewhere();
        if ASKED.load(Ordering::SeqCst) != turn || is_so {
            return Ok(());
        }
        if !client::own::stop(ENDS_WITHIN) {
            return Err(Error::Busy);
        }
        done.on = false;
        if ours && !(wanted.on && wanted.keep) {
            match std::fs::remove_dir_all(&folder) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        // The service of an installed copy knows more, and is there anyway.
        if wanted.on && client::status().is_err() {
            client::own::start(&bundled()?, (ours && wanted.keep).then_some(folder.as_path()))?;
            let started = Instant::now();
            while started.elapsed() < ANSWERS_WITHIN && client::status().is_err() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        *done = wanted;
        Ok(())
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::block_on;
    use crate::portable::testing::as_portable;

    #[test]
    fn what_was_kept_goes_once_nothing_is_to_be_kept() {
        let copy = crate::testing::Scratch::new("own-index");
        assert!(!can_run(), "an installed copy has the service");
        let _pretended = as_portable(copy.path());
        assert!(can_run());
        let kept = folder().unwrap();
        assert!(kept.starts_with(copy.path()), "beside the copy, and nowhere on the PC");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("1.idx"), "names").unwrap();
        // Also when the start before ended without having deleted it, and nothing else has changed.
        block_on(set(Wanted { on: false, keep: true })).unwrap();
        assert!(!kept.exists());
        std::fs::create_dir_all(&kept).unwrap();
        block_on(set(Wanted::default())).unwrap();
        assert!(!kept.exists());
        block_on(set(Wanted::default())).unwrap();
    }
}
