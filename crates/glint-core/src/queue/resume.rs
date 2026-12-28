//! Copies that go on after GFiles was ended in the middle of them. Each job of the queue keeps a [`Log`] while it lives.
//! One that is found at the start belongs to a job that was cut off, which stands in the queue until it is told to go on
//! or to be given up.

use super::drives::drives_of;
use super::log::{Before, Begun, Copied, ENDING, Head, Log};
use super::names::{is_same, key};
use super::place::is_rest;
use super::run::version;
use super::verify::{is_half, same};
use super::{
    Control, Error, FileError, Job, JobKind, JobState, JobView, Step, exact, finish, job, queue, start_ready, tell,
};
use crate::host::AppHandle;
use crate::host::async_runtime::spawn_blocking;
use glint_model::entries::attr::REPARSE_POINT;
use glint_model::paths::into_text;
use glint_win::text::exact_path;
use glint_win::volumes::{VolumeOf, volume_of};
use std::collections::HashSet;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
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
pub(super) fn volume_at(path: &Path) -> Option<VolumeOf> {
    path.ancestors().find_map(|path| {
        let open = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(exact_path(path))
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

/// Whether one of `sources` is there twice, or is in another. The log tells files apart by where they come from.
fn overlap(sources: &[PathBuf]) -> bool {
    let all: HashSet<String> = sources.iter().map(|source| key(source)).collect();
    all.len() < sources.len()
        || sources
            .iter()
            .flat_map(|source| source.ancestors().skip(1))
            .any(|outer| all.contains(&key(outer)))
}

/// A log for a job, in the folder of the logs. None for one that has to do with a folder with a password or a server, for
/// one with an item in another, and where it can't be written: the job is done all the same.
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
    let shown_as_folder = |path: &PathBuf| crate::fsx::in_remote_folder(&into_text(path));
    if overlap(sources) || sources.iter().any(shown_as_folder) || crate::fsx::in_remote_folder(&into_text(dest)) {
        return None;
    }
    // What an item leads to counts as well. It isn't a place of the job: a move takes the item away.
    let leads_on = |path: &&PathBuf| crate::fsx::stat(path).is_some_and(|found| found.attrs & REPARSE_POINT != 0);
    if !sources
        .iter()
        .filter(leads_on)
        .all(|source| volume_at(source).is_none_or(|volume| can_be_logged(&volume)))
    {
        return None;
    }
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
        let mut found: Vec<PathBuf> = exact::read_dir(&folder)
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
    let mut view = JobView {
        kind: before.head.kind(),
        sources: sources.iter().map(into_text).collect(),
        dest: into_text(&dest),
        verify: before.head.verify,
        taken_over: before.head.taken_over,
        state: JobState::Interrupted,
        ..JobView::default()
    };
    show_progress(&mut view, &before);
    let always = before.always;
    let mut job = Job::new(view, sources, dest);
    job.log = Some(log);
    *job.always.get_mut().unwrap_or_else(PoisonError::into_inner) = always;
    *job.before.get_mut().unwrap_or_else(PoisonError::into_inner) = Some(before);
    job
}

/// Has `view` say how far the job had got `before`.
fn show_progress(view: &mut JobView, before: &Before) {
    let (files, bytes) = before.settled.unwrap_or_default();
    let done: u64 = before.done.values().map(|copied| copied.was.0).sum();
    (view.files, view.files_done) = (files, (before.done.len() as u64).min(files));
    (view.bytes, view.bytes_done) = (bytes, done.min(bytes));
}

/// Has `job`, which can't be done now, wait to be told to go on, as one that was cut off does, and says `why`. One that
/// was cancelled meanwhile ends. False when it has no log: then it can't go on later.
pub(super) fn wait_on(job: &Job, why: String) -> bool {
    if job.log.as_ref().is_some_and(Log::is_kept) && job.stop() {
        finish(job, JobState::Cancelled);
        return true;
    }
    let Some(before) = job.log.as_ref().and_then(Log::look_back) else {
        return false;
    };
    *job.always.lock().unwrap_or_else(PoisonError::into_inner) = before.always;
    job.again().clear();
    job.set(|view| {
        show_progress(view, &before);
        view.state = JobState::Interrupted;
        view.trouble = Some(why);
        // All of it is found out again, and told then.
        view.errors.clear();
        view.made.clear();
        view.went.clear();
        view.stayed = false;
        (view.again, view.verified, view.speed) = (0, 0, 0.0);
        (view.current, view.conflict) = (None, None);
        *job.before.lock().unwrap_or_else(PoisonError::into_inner) = Some(before);
    });
    tell(true);
    true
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
        // A drive may have come since the start.
        *job.drives() = drives_of(job.sources.iter().chain([&job.dest]).map(PathBuf::as_path));
        {
            let mut queue = queue();
            let mut view = job.view();
            if view.state != JobState::Interrupted {
                return Ok(());
            }
            view.state = JobState::Waiting;
            view.trouble = None;
            drop(view);
            // What it was told as it stopped, to pause or to end, was for then.
            job.steer(|control| *control = Control::default());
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
pub(super) fn is_reachable(job: &Job) -> Result<(), Error> {
    let texts: Vec<String> = job.sources.iter().chain([&job.dest]).map(into_text).collect();
    crate::remote::smb::ensure_all(texts.iter().map(String::as_str))?;
    same_places(job)?;
    if exact::is_dir(&job.dest) {
        Ok(())
    } else {
        Err(Error::NotAFolder(into_text(&job.dest)))
    }
}

/// Whether the drives of `job` are those it was on as it began.
///
/// # Errors
///
/// When one isn't there, or is another.
pub(super) fn same_places(job: &Job) -> Result<(), Error> {
    for (place, serial) in job.log.iter().flat_map(Log::places) {
        match volume_at(place) {
            None => return Err(Error::DriveGone(into_text(place))),
            Some(volume) if volume.serial != *serial => return Err(Error::OtherDrive(into_text(place))),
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
            clear_beside(from, begun, &job.dest);
            clear_half(from, begun, job);
        }
    }
    if let Some(log) = &job.log {
        log.end();
    }
}

/// Deletes what is left of the copy of `from` that was `begun` under another name in `dest`. Without its original it stays:
/// it may be whole.
pub(super) fn clear_beside(from: &Path, begun: &Begun, dest: &Path) {
    if let Some(beside) = &begun.beside
        && is_rest(beside)
        && beside.starts_with(dest)
        && version(from).is_some()
    {
        remove(beside);
    }
}

/// Deletes what is left of the copy of `from` that `job` had `begun` under its own name. Only when nothing is in it that
/// the original doesn't have: somebody else may have put a file there, or gone on with the copy.
fn clear_half(from: &Path, begun: &Begun, job: &Job) {
    let is_file = exact::symlink_metadata(&begun.to).is_ok_and(|found| found.is_file());
    if begun.beside.is_none()
        && is_file
        && begun.to.starts_with(&job.dest)
        && !is_same(from, &begun.to)
        && is_half(from, &begun.to, job).is_ok_and(|half| half)
    {
        remove(&begun.to);
    }
}

fn remove(path: &Path) {
    if exact::symlink_metadata(path).is_ok() {
        super::names::clear_read_only(path);
        crate::fsx::tidy(exact::remove_file(path));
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
    /// It is to go to `to`, where something is that wasn't there as that was settled. No answer from before is for that.
    Asks {
        to: PathBuf,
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
    if let Some(copied) = before.done.get(&step.from) {
        return copied_before(copied, step, job);
    }
    let named = match before.named.get(&step.from) {
        Some(None) => return Known::Passed,
        Some(Some(place)) => Some(place),
        None => None,
    };
    let settled = before.settled.is_some();
    let to = match (before.begun.get(&step.from), named) {
        (Some(begun), _) => begun.to.clone(),
        (None, Some(place)) => place.to.clone(),
        (None, None) if settled => step.to.clone(),
        (None, None) => return Known::New,
    };
    let replaces = named.and_then(|place| place.replaces);
    let Some(there) = version(&to) else {
        return Known::Goes { to, replaces: false };
    };
    if replaces == Some(there) {
        // The file that it is to replace.
        return Known::Goes { to, replaces: true };
    }
    let is_file = exact::symlink_metadata(&to).is_ok_and(|found| found.is_file() || found.is_symlink());
    if !settled || !is_file {
        return Known::Asks { to };
    }
    if is_same(&step.from, &to) {
        return Known::New;
    }
    // The name was free, or another file had it. So this is the job's own work, whatever its log had time to say, or
    // somebody put it there since. What is in it tells.
    let as_made = there.0 == step.size && there.1.abs_diff(step.modified) <= ROUNDED;
    match look_at(step, &to, job) {
        Ok(Look::Same) if as_made => Known::Copied {
            to,
            replaced: replaces.is_some(),
            number: None,
        },
        // One without its date isn't finished either.
        Ok(Look::Same | Look::Half) => Known::Goes { to, replaces: true },
        Ok(Look::Other) => Known::Asks { to },
        Err(FileError::Cancelled) => Known::Stopped,
        Err(why) => Known::Unknown { to, why },
    }
}

/// What a file is that lies where a copy goes.
enum Look {
    Same,
    /// What is left of a copy that was cut off.
    Half,
    Other,
}

/// What the file at `to` is, seen beside the original of `step`.
///
/// # Errors
///
/// When either can't be read, or the job is stopped.
fn look_at(step: &Step, to: &Path, job: &Job) -> Result<Look, FileError> {
    let links = [&step.from, to].map(|path| exact::read_link(path).ok());
    if links != [None, None] {
        // A link is what it says. What it leads to isn't copied.
        let [original, copy] = links;
        return Ok(if original == copy { Look::Same } else { Look::Other });
    }
    if version(to).is_some_and(|(size, _)| size == step.size) && same(&step.from, to, job)? {
        return Ok(Look::Same);
    }
    Ok(if is_half(&step.from, to, job)? {
        Look::Half
    } else {
        Look::Other
    })
}

/// What to do with a file that was copied before.
fn copied_before(copied: &Copied, step: &Step, job: &Job) -> Known {
    let to = copied.to.clone();
    let Some((size, modified)) = version(&copied.to) else {
        return Known::Goes { to, replaces: false };
    };
    let unchanged = (step.size, step.modified) == copied.was;
    let as_made = size == copied.was.0 && modified.abs_diff(copied.was.1) <= ROUNDED;
    let whole = Known::Copied {
        to: to.clone(),
        replaced: copied.replaced,
        number: copied.number,
    };
    if !unchanged {
        return if as_made {
            Known::Goes { to, replaces: true }
        } else {
            Known::ChangedThere { to }
        };
    }
    if as_made && !copied.in_doubt {
        return whole;
    }
    match look_at(step, &copied.to, job) {
        Ok(Look::Same) => whole,
        // Windows lost some of it.
        Ok(Look::Half) if copied.in_doubt => Known::Goes { to, replaces: true },
        Ok(_) if as_made => Known::Goes { to, replaces: true },
        Ok(_) => Known::ChangedThere { to },
        Err(FileError::Cancelled) => Known::Stopped,
        Err(why) => Known::Unknown { to, why },
    }
}
