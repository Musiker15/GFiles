//! One file copied with Windows' `CopyFileEx`, without progress for a small file and with it for a big one, and the
//! folder a copy goes into.

use super::limit::wait_for;
use super::{FileError, Job, JobState};
use glint_model::entries::attr::{HIDDEN, READONLY, SYSTEM};
use glint_model::num::nearest_f64;
use glint_win::files;
use std::io;
use std::num::NonZero;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;
use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;

/// How many threads copy `count` small files between drives that `at_once` files at a time suit: one for a few files, and
/// no more than the PC runs at once.
pub(crate) fn workers(count: usize, at_once: impl FnOnce() -> usize) -> usize {
    if count < 16 {
        return 1;
    }
    let most = std::thread::available_parallelism().map_or(4, NonZero::get).max(2);
    at_once().clamp(1, most)
}

/// How fast big files are copied, over the last second or so.
pub(super) struct Pace(Mutex<(Instant, u64)>);

impl Pace {
    /// From `now` on, with `done` bytes copied by then.
    pub(super) fn new(done: u64, now: Instant) -> Self {
        Pace(Mutex::new((now, done)))
    }

    /// The bytes a second, once a second has gone since it was asked last and answered. `done` are the bytes copied by
    /// `now`.
    pub(super) fn speed(&self, done: u64, now: Instant) -> Option<f64> {
        let mut window = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let seconds = now.saturating_duration_since(window.0).as_secs_f64();
        if seconds < 1.0 {
            return None;
        }
        let speed = nearest_f64(done.saturating_sub(window.1)) / seconds;
        *window = (now, done);
        Some(speed)
    }
}

/// Makes the folder `to` for a copy of the folder `from`, where it isn't there yet.
///
/// # Errors
///
/// When the folder can't be made.
pub(super) fn make_folder(from: &Path, to: &Path) -> io::Result<()> {
    if to.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to)?;
    look_like(from, to);
    Ok(())
}

/// Gives the folder `to`, a copy just made of the folder `from`, what File Explorer's copies keep of a folder: whether
/// it is hidden, and that it has an icon or a name of its own, which its being read-only or a system folder says.
pub(crate) fn look_like(from: &Path, to: &Path) {
    let kept = files::attributes(from).unwrap_or(0) & (HIDDEN | READONLY | SYSTEM);
    if kept != 0 {
        crate::fsx::tidy(files::set_attributes(to, kept));
    }
}

/// Whether a copy failed for want of the folder it goes to.
fn no_folder(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_PATH_NOT_FOUND.0.cast_signed())
}

/// Copies one small file with Windows' `CopyFileEx`, without progress (its streams, attributes and dates
/// go too; a link is copied as the link). Never over an item at `to`.
///
/// # Errors
///
/// When Windows can't copy the file.
pub(super) fn copy_plain(from: &Path, to: &Path) -> io::Result<()> {
    match files::copy_new(from, to) {
        Err(e) if no_folder(&e) => {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            files::copy_new(from, to)
        }
        result => result,
    }
}

/// Copies one file with Windows' `CopyFileEx` (its streams, attributes and dates go too; a link is copied
/// as the link). Never over an item at `to`. As it goes, the job hears how far it is, the copy waits for its turn when
/// there is a speed limit and while the job is paused, and it stops when the job is cancelled.
///
/// # Errors
///
/// [`FileError::Cancelled`] when the job was stopped; [`FileError::Copy`] when Windows can't copy the file.
pub(super) fn copy_file(
    from: &Path,
    to: &Path,
    job: &Job,
    done: &AtomicU64,
    base: u64,
    pace: &Pace,
) -> Result<(), FileError> {
    let paid = AtomicU64::new(0);
    let progress = |transferred: u64| {
        // The limit's wait ends when the job is stopped, which is seen below.
        wait_for(
            transferred.saturating_sub(paid.swap(transferred, Ordering::Relaxed)),
            job,
        );
        done.store(base + transferred, Ordering::Relaxed);
        let speed = pace.speed(base + transferred, Instant::now());
        job.set(|v| {
            v.bytes_done = base + transferred;
            v.speed = speed.unwrap_or(v.speed);
        });
        // Paused: the copy waits here, its files open, until it's resumed.
        if job.paused() {
            job.set(|v| v.state = JobState::Paused);
            if job.hold() {
                job.set(|v| v.state = JobState::Copying);
            }
        }
        if job.stop() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let mut result = files::copy_new_reporting(from, to, &progress);
    if let Err(ref e) = result
        && !job.stop()
        && no_folder(e)
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(FileError::Copy)?;
        }
        result = files::copy_new_reporting(from, to, &progress);
    }
    match result {
        Ok(()) => Ok(()),
        Err(_) if job.stop() => Err(FileError::Cancelled),
        Err(e) => Err(FileError::Copy(e)),
    }
}
