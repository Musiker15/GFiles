//! What Windows' copy engine does for a job: a job with something in it that the engine does more to than copy, and the
//! files that couldn't be copied, tried again. The engine asks its own questions, in its own windows.

use super::plan::item_root;
use super::run::remove_empty;
use super::{
    Again, Error, Failure, Job, JobKind, JobState, Made, exact, finish, job, queue, start_ready, tell, tell_left,
};
use crate::host::Manager;
use crate::marks::carry::Uncarried;
use crate::shell::{self, Back, Done, FileOp, Mover, Performed};
use glint_model::paths::into_text;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// Has Windows' copy engine try again what the finished job `id` couldn't copy or move. Does nothing when there is
/// nothing to try.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_retry(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    if job.again().is_empty() || !job.view().state.finished() {
        return Ok(());
    }
    start_again(&job);
    queue().waiting.push_back(id);
    start_ready();
    tell(true);
    Ok(())
}

/// Makes the finished `job` one that waits to try again what it couldn't copy. Its other failures stay on its list.
pub(super) fn start_again(job: &Job) {
    job.retrying.store(true, Ordering::SeqCst);
    // What it makes now is told once it has ended again, for an Undo of its own.
    job.made_told.store(false, Ordering::SeqCst);
    job.steer(|control| *control = super::Control::default());
    let tried: HashSet<(String, String)> = job
        .again()
        .iter()
        .map(|item| (item.failure.path.clone(), item.failure.error.clone()))
        .collect();
    job.set(|v| {
        v.state = JobState::Waiting;
        v.finished = None;
        v.errors
            .retain(|failure| !tried.contains(&(failure.path.clone(), failure.error.clone())));
        v.made.clear();
        v.went.clear();
        v.stayed = false;
        v.again = 0;
    });
}

/// What Windows' copy engine is to try: an item, and the failures that it is for.
pub(super) type Try = (Back, Vec<Again>);

/// How the engine tries `items`, which were to go somewhere into `dest`. A folder that isn't there goes whole, as
/// nothing of it was copied, and the engine asks for the rights to make it. What can't be tried is on the second list.
pub(super) fn tries(items: Vec<Again>, dest: &Path) -> (Vec<Try>, Vec<Again>) {
    let (mut tries, mut lost): (Vec<Try>, Vec<Again>) = (Vec::new(), Vec::new());
    let mut places: HashMap<(PathBuf, PathBuf), usize> = HashMap::new();
    let there = exact::is_dir(dest);
    for item in items {
        // The item, or the outermost of the folders it is in that isn't there. Both paths have the same folders below
        // the one that was copied.
        let whole = item
            .to
            .ancestors()
            .zip(item.from.ancestors())
            .take_while(|(to, _)| to.starts_with(dest) && *to != dest)
            .filter(|(to, _)| to.parent().is_some_and(exact::is_dir))
            .map(|(to, from)| (from.to_path_buf(), to.to_path_buf()))
            .next();
        let Some((from, to)) = whole.filter(|(from, _)| there && exact::symlink_metadata(from).is_ok()) else {
            lost.push(item);
            continue;
        };
        let (Some(folder), Some(name)) = (to.parent(), to.file_name()) else {
            lost.push(item);
            continue;
        };
        let back = Back {
            path: from.clone(),
            folder: folder.to_path_buf(),
            name: name.to_os_string(),
        };
        let at = *places.entry((from, to)).or_insert_with(|| {
            tries.push((back, Vec::new()));
            tries.len() - 1
        });
        tries[at].1.push(item);
    }
    // What lies in a folder that is tried goes with that.
    let places: HashMap<PathBuf, usize> = tries
        .iter()
        .enumerate()
        .map(|(at, (back, _))| (back.path.clone(), at))
        .collect();
    let within = |path: &Path| {
        path.ancestors()
            .skip(1)
            .filter_map(|outer| places.get(outer))
            .last()
            .copied()
    };
    let mut kept: Vec<Option<Try>> = tries.into_iter().map(Some).collect();
    for at in 0..kept.len() {
        let outer = kept[at].as_ref().and_then(|(back, _)| within(&back.path));
        if let Some(outer) = outer
            && let Some((_, items)) = kept[at].take()
            && let Some((_, with)) = &mut kept[outer]
        {
            with.extend(items);
        }
    }
    (kept.into_iter().flatten().collect(), lost)
}

/// Has the engine do what `job` couldn't, and ends the job. What it doesn't do either is on the job's list again.
pub(super) fn run_again(job: &Job) {
    let items = std::mem::take(&mut *job.again());
    let (tries, lost) = tries(items, &job.dest);
    let kind = job.view().kind;
    let items: Vec<Back> = tries.iter().map(|(back, _)| back.clone()).collect();
    let (state, done) = if items.is_empty() {
        (JobState::Failed, HashSet::new())
    } else {
        let op = match kind {
            JobKind::Copy => FileOp::CopyInto { items },
            JobKind::Move => FileOp::MoveBack { items },
        };
        by_engine(job, op, Vec::new())
    };
    let left = tries.into_iter().filter(|(back, _)| !done.contains(&back.path));
    for item in left.flat_map(|(_, items)| items).chain(lost) {
        job.to_try(item);
    }
    if kind == JobKind::Move {
        for source in job.sources.iter().filter(|source| exact::is_dir(source)) {
            remove_empty(source, &item_root(&job.dest, source), false, &mut Vec::new());
        }
    }
    finish(job, state);
}

/// Has the engine do `op` for `job`, and ends the job. `left` are items of the job whose marks didn't come along.
pub(super) fn run_by_windows(job: &Job, op: FileOp, left: Vec<Uncarried>) {
    let (state, _) = by_engine(job, op, left);
    finish(job, state);
}

/// Has the engine do `op` for `job`: how the job ends, and the items that were done, by the paths they had.
fn by_engine(job: &Job, op: FileOp, mut left: Vec<Uncarried>) -> (JobState, HashSet<PathBuf>) {
    let kind = job.view().kind;
    // What Windows does can't be gone on with.
    if let Some(log) = &job.log {
        log.end();
    }
    job.set(|v| {
        v.state = JobState::WithWindows;
        v.current = None;
        v.speed = 0.0;
    });
    tell(true);
    let _freed = (kind == JobKind::Move).then(|| super::run::release(&job.sources));
    let window = queue().app.as_ref().and_then(|app| app.window("main"));
    let owner = window.as_ref().map_or(0, shell::owner);
    let (done, completed, error) = match shell::transfer(owner, op, Mover::Windows) {
        Ok(Performed {
            completed,
            items,
            uncarried,
        }) => {
            left.extend(uncarried);
            (items, completed, None)
        }
        Err(shell::Error::Incomplete { done, error }) => (done, false, Some(*error)),
        Err(error) => (Vec::new(), false, Some(error)),
    };
    let done: Vec<(PathBuf, PathBuf)> = done
        .into_iter()
        .filter_map(|Done { from, to }| Some((from, to?)))
        .collect();
    let made = done.iter().map(|(from, to)| Made {
        from: into_text(from),
        to: into_text(to),
    });
    let failed = error.is_some();
    job.set(|v| {
        if kind == JobKind::Move {
            v.went.extend(made.clone());
        }
        v.made.extend(made);
        v.errors
            .extend(error.map(|error| Failure::not_done(v.dest.clone(), error.to_string())));
    });
    tell_left(job, kind, &left);
    let state = if failed && done.is_empty() {
        JobState::Failed
    } else if completed || failed {
        JobState::Done
    } else {
        JobState::Cancelled
    };
    (state, done.into_iter().map(|(from, _)| from).collect())
}

/// The operation of a job of `kind`, for the engine.
pub(super) fn whole(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> FileOp {
    match kind {
        JobKind::Copy => FileOp::Copy { sources, dest },
        JobKind::Move => FileOp::Move { sources, dest },
    }
}
