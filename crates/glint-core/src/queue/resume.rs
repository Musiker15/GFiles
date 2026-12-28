//! Copies that go on after GFiles was ended in the middle of them. Each job of the queue keeps a [`Log`] while it lives.
//! One that is found at the start belongs to a job that was cut off, which stands in the queue until it is told to go on
//! or to be given up.

use super::log::{Before, Begun, Copied, ENDING, Head, Log};
use super::names::is_same;
use super::place::is_rest;
use super::verify::same;
use super::{Error, FileError, Job, JobKind, JobState, JobView, Step, job, queue, start_ready, tell};
use crate::host::AppHandle;
use crate::host::async_runtime::spawn_blocking;
use glint_model::paths::into_text;
use glint_win::volumes::{VolumeOf, volume_of};
use std::collections::HashSet;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, UNIX_EPOCH};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};

/// Where the logs are. Until it is known no job has one.
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The file system of a folder with a password while it is open (`fg-locked`). The names in it are nobody's business, so
/// no log has them.
pub const LOCKED_FILE_SYSTEM: &str = "GFiles";

/// What the names of the file systems begin with that a server or a cloud is shown as. They get another serial number
/// each time, so nobody could tell later whether it is the same.
const SERVERS: &str = "FUSE";

/// Has every job from now on keep a log in `folder`.
pub fn queue_keep_logs(folder: PathBuf) {
    *FOLDER.lock().unwrap_or_else(PoisonError::into_inner) = Some(folder);
}

/// The volume that `path` is on, or would be on if it was there.
fn volume_at(path: &Path) -> Option<VolumeOf> {
    path.ancestors().find_map(|path| {
        let open = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(path)
            .ok()?;
        volume_of(&open).ok()
    })
}

/// The folders that a job takes from and copies to, each once.
fn places<'a>(sources: &'a [PathBuf], dest: &'a Path) -> Vec<&'a Path> {
    let mut seen = HashSet::new();
    sources
        .iter()
        .filter_map(|source| source.parent())
        .chain([dest])
        .filter(|place| seen.insert(*place))
        .collect()
}

/// Whether what is on `volume` may be written down, and found again by its serial number.
pub(super) fn can_be_logged(volume: &VolumeOf) -> bool {
    volume.file_system != LOCKED_FILE_SYSTEM && !volume.file_system.as_encoded_bytes().starts_with(SERVERS.as_bytes())
}

/// A log for a job, in the folder of the logs. None for one that has to do with a folder with a password or a server, and
/// where it can't be written: the job is done all the same.
pub(super) fn log_for(kind: JobKind, checks: (bool, bool), sources: &[PathBuf], dest: &Path) -> Option<Log> {
    let folder = FOLDER.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
    log_in(&folder, kind, checks, sources, dest)
}

/// [`log_for`] in `folder`.
pub(super) fn log_in(
    folder: &Path,
    kind: JobKind,
    checks: (bool, bool),
    sources: &[PathBuf],
    dest: &Path,
) -> Option<Log> {
    let mut known = Vec::new();
    for place in places(sources, dest) {
        let volume = volume_at(place).filter(can_be_logged)?;
        known.push((place.to_path_buf(), volume.serial));
    }
    Log::begin(folder, Head::new(kind, checks, sources, dest, &known)).ok()
}

/// Puts the jobs into the queue that were cut off, as their logs in `folder` tell. They wait to be told to go on. Another
/// GFiles that runs keeps its own.
pub async fn queue_restore(app: AppHandle, folder: PathBuf) {
    let restoring = spawn_blocking(move || {
        let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|ending| ending == ENDING))
            .collect();
        found.sort();
        for path in found {
            if let Some((log, before)) = Log::take(&path) {
                let job = interrupted(log, before);
                let mut queue = queue();
                queue.app.get_or_insert_with(|| app.clone());
                queue.next += 1;
                job.view().id = queue.next;
                queue.jobs.push(Arc::new(job));
            }
        }
        tell(true);
    });
    // One that can't be read is left for the next start.
    let _ = restoring.await;
}

/// The job that `log` is of, as it stands in the queue before it goes on.
pub(super) fn interrupted(log: Log, before: Before) -> Job {
    let (sources, dest) = (before.head.sources(), before.head.dest());
    let (files, bytes) = before.settled.unwrap_or_default();
    let done: u64 = before.done.values().map(|copied| copied.was.0).sum();
    let view = JobView {
        kind: before.head.kind(),
        sources: sources.iter().map(into_text).collect(),
        dest: into_text(&dest),
        verify: before.head.verify,
        taken_over: before.head.taken_over,
        state: JobState::Interrupted,
        files,
        files_done: (before.done.len() as u64).min(files),
        bytes,
        bytes_done: done.min(bytes),
        ..JobView::default()
    };
    let always = before.always;
    let mut job = Job::new(view, sources, dest);
    job.log = Some(log);
    *job.always.get_mut().unwrap_or_else(PoisonError::into_inner) = always;
    *job.before.get_mut().unwrap_or_else(PoisonError::into_inner) = Some(before);
    job
}

/// Has the job `id`, which was cut off, go on.
///
/// # Errors
///
/// When there is no job with that id, or a drive of it isn't there or is another one than it was. The job waits on then.
pub async fn queue_continue(id: u64) -> Result<(), Error> {
    spawn_blocking(move || {
        let job = job(id)?;
        if let Err(error) = is_reachable(&job) {
            job.view().trouble = Some(error.to_string());
            tell(true);
            return Err(error);
        }
        {
            let mut queue = queue();
            let mut view = job.view();
            if view.state != JobState::Interrupted {
                return Ok(());
            }
            view.state = JobState::Waiting;
            view.trouble = None;
            queue.waiting.push_back(id);
        }
        start_ready();
        tell(true);
        Ok(())
    })
    .await?
}

/// Whether `job`, which was cut off, can go on where it was.
///
/// # Errors
///
/// When a share can't be reached, a drive isn't there or is another one, or the folder it copies into is gone.
fn is_reachable(job: &Job) -> Result<(), Error> {
    let texts: Vec<String> = job.sources.iter().chain([&job.dest]).map(into_text).collect();
    crate::remote::smb::ensure_all(texts.iter().map(String::as_str))?;
    same_places(job)?;
    if job.dest.is_dir() {
        Ok(())
    } else {
        Err(Error::NotAFolder(into_text(&job.dest)))
    }
}

/// Whether the drives of `job`, which was cut off, are those it was on.
///
/// # Errors
///
/// When one isn't there, or is another.
pub(super) fn same_places(job: &Job) -> Result<(), Error> {
    let before = job.before.lock().unwrap_or_else(PoisonError::into_inner);
    for (place, serial) in before.iter().flat_map(|before| before.head.places()) {
        match volume_at(&place) {
            None => return Err(Error::DriveGone(into_text(place))),
            Some(volume) if volume.serial != serial => return Err(Error::OtherDrive(into_text(place))),
            Some(_) => {}
        }
    }
    Ok(())
}

/// Gives up the job `id`, which was cut off: what it copied stays, and the rest of a file half-copied goes, where its
/// drive is there.
///
/// # Errors
///
/// When there is no job with that id.
pub async fn queue_discard(id: u64) -> Result<(), Error> {
    spawn_blocking(move || {
        let job = job(id)?;
        {
            let mut view = job.view();
            if view.state != JobState::Interrupted {
                return Ok(());
            }
            // From now on it can't be told to go on.
            view.state = JobState::Cancelled;
        }
        queue().jobs.retain(|other| !Arc::ptr_eq(other, &job));
        give_up(&job);
        tell(true);
        Ok(())
    })
    .await?
}

/// Takes away what a job that was cut off left half-copied, and its log.
pub(super) fn give_up(job: &Job) {
    if same_places(job).is_ok() {
        let before = job.before.lock().unwrap_or_else(PoisonError::into_inner);
        for (from, begun) in before.iter().flat_map(|before| &before.begun) {
            clear_rest(from, begun, &job.dest);
        }
    }
    if let Some(log) = &job.log {
        log.end();
    }
}

/// How long after it was said that a copy begins its file can have been made.
const SOON: Duration = Duration::from_secs(10);

/// Deletes what is left of the copy of `from` that was `begun`, somewhere in `dest`. One that was made under another name
/// is known by that. One that had its own name from the start goes only when it was made as the copy began, and isn't
/// what `from` is.
pub(super) fn clear_rest(from: &Path, begun: &Begun, dest: &Path) {
    if let Some(beside) = &begun.beside {
        if is_rest(beside) && beside.starts_with(dest) {
            remove(beside);
        }
        return;
    }
    let Ok(found) = std::fs::symlink_metadata(&begun.to) else {
        return;
    };
    let said = UNIX_EPOCH + Duration::from_millis(u64::try_from(begun.at).unwrap_or(0));
    // FAT rounds the time to 10 ms.
    let near = found.created().is_ok_and(|made| {
        made.duration_since(said)
            .map_or_else(|early| early.duration() < Duration::from_millis(50), |late| late < SOON)
    });
    let whole = std::fs::symlink_metadata(from)
        .is_ok_and(|original| original.len() == found.len() && original.modified().ok() == found.modified().ok());
    if near && !whole && found.is_file() && begun.to.starts_with(dest) && !is_same(from, &begun.to) {
        remove(&begun.to);
    }
}

fn remove(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok() {
        super::names::clear_read_only(path);
        crate::fsx::tidy(std::fs::remove_file(path));
    }
}

/// What a job that goes on does with a file.
#[derive(Debug)]
pub(super) enum Known {
    /// Nothing is known of it: it is copied like any other.
    New,
    /// It isn't to be copied.
    Passed,
    /// It is copied, to `to`.
    Copied {
        to: PathBuf,
        replaced: bool,
        number: Option<u64>,
    },
    /// It is to go to `to`. What is there may be replaced when `replaces`.
    Goes {
        to: PathBuf,
        replaces: bool,
    },
    /// Its copy was changed since, and stays as it is.
    ChangedThere {
        to: PathBuf,
    },
    /// Whether its copy is whole can't be told.
    Unknown {
        to: PathBuf,
        why: FileError,
    },
    Stopped,
}

/// The two seconds that FAT rounds a date to, in ms.
const ROUNDED: u64 = 2_000;

/// What is known of `step`, now that the job goes on.
pub(super) fn known(before: &Before, step: &Step, job: &Job) -> Known {
    let there = |path: &Path| super::run::version(path);
    if let Some(copied) = before.done.get(&step.from) {
        return copied_before(copied, step, job);
    }
    if let Some(begun) = before.begun.get(&step.from) {
        // GFiles may have been ended just before it could say that the copy is whole.
        if there(&begun.to).is_some_and(|(size, _)| size == step.size) {
            match same(&step.from, &begun.to, job) {
                Ok(true) => {
                    let replaced = before
                        .named
                        .get(&step.from)
                        .is_some_and(|named| matches!(named, Some((_, replaces)) if *replaces));
                    return Known::Copied {
                        to: begun.to.clone(),
                        replaced,
                        number: None,
                    };
                }
                Err(FileError::Cancelled) => return Known::Stopped,
                Ok(false) | Err(_) => {}
            }
        }
        if there(&begun.to).is_none() {
            return Known::Goes {
                to: begun.to.clone(),
                replaces: false,
            };
        }
    }
    match before.named.get(&step.from) {
        None => Known::New,
        Some(None) => Known::Passed,
        Some(Some((to, replaces))) => Known::Goes {
            to: to.clone(),
            replaces: *replaces,
        },
    }
}

/// What to do with a file that was copied before.
fn copied_before(copied: &Copied, step: &Step, job: &Job) -> Known {
    let to = copied.to.clone();
    let Some((size, modified)) = super::run::version(&copied.to) else {
        return Known::Goes { to, replaces: false };
    };
    let unchanged = (step.size, step.modified) == copied.was;
    let as_made = size == copied.was.0 && modified.abs_diff(copied.was.1) <= ROUNDED;
    let whole = Known::Copied {
        to: to.clone(),
        replaced: copied.replaced,
        number: copied.number,
    };
    match (unchanged, as_made) {
        (true, true) if !copied.in_doubt => whole,
        (true, _) => match same(&step.from, &copied.to, job) {
            Ok(true) => whole,
            // Windows lost some of it.
            Ok(false) if as_made => Known::Goes { to, replaces: true },
            Ok(false) => Known::ChangedThere { to },
            Err(FileError::Cancelled) => Known::Stopped,
            Err(why) => Known::Unknown { to, why },
        },
        (false, true) => Known::Goes { to, replaces: true },
        (false, false) => Known::ChangedThere { to },
    }
}
