//! What Windows' copy engine does for a job: a job with something in it that the engine does more to than copy, and the
//! files that couldn't be copied, tried again. The engine asks its own questions, in its own windows.

use super::{Error, Failure, Job, JobKind, JobState, Made, finish, job, queue, start_ready, tell, tell_left};
use crate::host::Manager;
use crate::marks::carry::Uncarried;
use crate::shell::{self, Back, Done, FileOp, Mover, Performed};
use glint_model::paths::into_text;
use std::path::PathBuf;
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
    job.retrying.store(true, Ordering::SeqCst);
    // What it makes now is told once it has ended again, for an Undo of its own.
    job.made_told.store(false, Ordering::SeqCst);
    job.steer(|control| *control = super::Control::default());
    job.set(|v| {
        v.state = JobState::Waiting;
        v.finished = None;
        v.errors.clear();
        v.made.clear();
        v.again = 0;
    });
    queue().waiting.push_back(id);
    start_ready();
    tell(true);
    Ok(())
}

/// Has the engine do what `job` couldn't, and ends the job.
pub(super) fn run_again(job: &Job) {
    let items: Vec<Back> = std::mem::take(&mut *job.again())
        .into_iter()
        .map(|(path, folder, name)| Back { path, folder, name })
        .collect();
    let kind = job.view().kind;
    let op = match kind {
        JobKind::Copy => FileOp::CopyInto { items },
        JobKind::Move => FileOp::MoveBack { items },
    };
    run_by_windows(job, op, Vec::new());
    if kind == JobKind::Move {
        for source in job.sources.iter().filter(|source| source.is_dir()) {
            super::run::remove_empty(source);
        }
    }
}

/// Has the engine do `op` for `job`, and ends the job. `left` are items of the job whose marks didn't come along.
pub(super) fn run_by_windows(job: &Job, op: FileOp, mut left: Vec<Uncarried>) {
    let kind = job.view().kind;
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
    let made = done.into_iter().filter_map(|Done { from, to }| {
        Some(Made {
            from: into_text(from),
            to: into_text(to?),
        })
    });
    let failed = error.is_some();
    job.set(|v| {
        v.made.extend(made);
        v.errors
            .extend(error.map(|error| Failure::not_done(v.dest.clone(), error.to_string())));
    });
    tell_left(job, kind, &left);
    finish(
        job,
        if failed && job.view().made.is_empty() {
            JobState::Failed
        } else if completed || failed {
            JobState::Done
        } else {
            JobState::Cancelled
        },
    );
}

/// The operation of a job of `kind`, for the engine.
pub(super) fn whole(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> FileOp {
    match kind {
        JobKind::Copy => FileOp::Copy { sources, dest },
        JobKind::Move => FileOp::Move { sources, dest },
    }
}
