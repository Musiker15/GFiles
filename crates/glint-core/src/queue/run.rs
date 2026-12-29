//! Running one job. Small files are copied several at a time and big ones one at a time, each copy is checked when
//! asked, and a move then takes its originals away.

use super::by_windows::{run_again, run_by_windows, whole};
use super::copy::{Pace, copy_file, copy_plain, make_folder, workers};
use super::drives::{in_turn, keep_in, slowest};
use super::limit::wait_for;
use super::log::{Before, Copied, DoneLine, Line, runs_now};
use super::names::{ask, clear_read_only, free_name, is_newer, is_same, key, number};
use super::place::Beside;
use super::plan::{Plan, enough_room, item_root, move_within_drive, plan};
use super::resume::{Known, clear_beside, is_reachable, known, same_places, wait_on};
use super::verify::same;
use super::{
    Again, Answer, Failure, FailureKind, FileError, Job, JobKind, JobState, Made, Step, exact, finish, tell_left,
};
use crate::host::previews::Freed;
use crate::marks::Transfer;
use crate::marks::beside::Leaving;
use crate::marks::carry::{Uncarried, carry, carry_files, carry_merged, take_lines};
use crate::said;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::marks::BESIDE_NAME;
use glint_model::num::nearest_f64;
use glint_model::paths::{base_name, into_text, name_there};
use glint_win::files::ExposedPlaceholders;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

pub(super) fn run(job: &Job) {
    let (kind, verify, taken_over) = {
        let v = job.view();
        (v.kind, v.verify, v.taken_over)
    };
    let (sources, dest) = (job.sources.clone(), job.dest.clone());
    let _drives = keep_in(sources.iter().chain([&dest]).map(PathBuf::as_path));
    if !job.hold() {
        job.give_up_retry();
        return finish(job, JobState::Cancelled);
    }
    if job.retrying.swap(false, Ordering::SeqCst) {
        return run_again(job);
    }
    let goes_on = job.before.lock().unwrap_or_else(PoisonError::into_inner).is_some();
    // It may have waited for others since it was told to go on.
    if goes_on
        && let Err(error) = is_reachable(job)
        && wait_on(job, error.to_string())
    {
        return;
    }
    job.set(|v| {
        v.state = JobState::Planning;
        v.started = Some(now_ms());
        (v.files, v.files_done, v.bytes, v.bytes_done) = (0, 0, 0, 0);
    });
    let before = job.before.lock().unwrap_or_else(PoisonError::into_inner).take();
    let sources = match &before {
        Some(before) => take_up(job, before, &sources),
        None => sources,
    };
    // Before copying had begun nothing was made.
    let settled = before.as_ref().is_some_and(|before| before.settled.is_some());
    let _leaving = (kind == JobKind::Move).then(|| Leaving::of(&sources));
    // A move within a drive: each item renamed into place, at once. The items whose marks didn't come along are told
    // once the job has ended, so they don't make a job that moved everything a failed one.
    let (sources, renamed_left) = if kind == JobKind::Move {
        let _freed = release(&sources);
        move_within_drive(job, sources, &dest)
    } else {
        (sources, Vec::new())
    };
    let (sources, itself) = without_itself(sources, &dest);
    job.set(|v| v.errors.extend(itself));
    let mut failures = Vec::new();
    let planned = {
        // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
        let _exposed = taken_over.then(ExposedPlaceholders::on_this_thread);
        plan(job, &sources, &dest, &mut failures)
    };
    let Some(Plan {
        steps,
        folders,
        special,
    }) = planned
    else {
        job.set(|v| v.errors.append(&mut failures));
        if let Some(before) = &before {
            list_whole(job, kind, before);
        }
        tell_left(job, kind, &renamed_left);
        return finish(job, JobState::Cancelled);
    };
    // Windows' engine would have done this. So it does what Glint doesn't do as well.
    if taken_over && special && !settled {
        return run_by_windows(job, whole(kind, sources, dest), renamed_left);
    }
    let total: u64 = steps.iter().map(|s| s.size).sum();
    job.set(|v| {
        v.files = steps.len() as u64;
        v.bytes = total;
        v.errors.append(&mut failures);
        v.state = JobState::Copying;
    });
    // The names are compared as text without case, as Windows compares them; two that differ only in an unpaired surrogate
    // read alike, which only costs the looks that a name of its own spares.
    let mut roots: HashMap<String, usize> = HashMap::with_capacity(sources.len());
    for source in &sources {
        *roots.entry(key(&item_root(&dest, source))).or_default() += 1;
    }
    let fresh: Vec<bool> = sources
        .iter()
        .map(|source| item_root(&dest, source))
        .map(|root| !settled && roots[&key(&root)] == 1 && !exact::exists(&root))
        .collect();
    let created: Vec<Vec<(PathBuf, PathBuf)>> = vec![Vec::new(); sources.len()];
    // The originals copied (and checked) whole, with their copies: a move's to delete.
    let copied_from: Vec<Vec<Original>> = sources.iter().map(|_| Vec::new()).collect();
    let mut work = Work {
        job,
        kind,
        verify,
        dest,
        sources,
        steps,
        new_folders: vec![false; folders.len()],
        folders,
        fresh,
        created,
        copied_from,
        copies: Copies::default(),
        done: Arc::new(AtomicU64::new(0)),
        lost: OnceLock::new(),
    };
    work.copies.keep_left(renamed_left);
    work.go(before.as_ref(), total);
}

/// Takes up a job that was cut off: clears away the files half-copied, and gives the items of `sources` that are still to
/// do. What was renamed already is told as made, and so are the originals gone that a move had copied.
fn take_up(job: &Job, before: &Before, sources: &[PathBuf]) -> Vec<PathBuf> {
    job.say(&[runs_now()]);
    for (from, begun) in &before.begun {
        clear_beside(from, begun, &job.dest);
    }
    let there = |path: &Path| exact::symlink_metadata(path).is_ok();
    let (mut gone, mut renamed) = (HashSet::new(), Vec::new());
    for (at, (from, to)) in before.renamed.iter().enumerate() {
        if there(from) || !there(to) {
            continue;
        }
        let (was, is) = (into_text(from), into_text(to));
        if before.renaming && at + 1 == before.renamed.len() {
            // What comes after the renaming may not have been done.
            crate::fsx::tidy(glint_win::security::inheritance::inherit(to).map_err(io::Error::other));
        }
        renamed.push((was.clone(), is.clone()));
        let made = Made { from: was, to: is };
        job.set(|v| {
            v.went.push(made.clone());
            v.made.push(made);
        });
        gone.insert(from.as_path());
    }
    if before.renaming {
        // Marks go along for many at once, so those of any may still be where they were.
        tell_left(job, JobKind::Move, &carry(&renamed, Transfer::Move));
    }
    let taken_away =
        |source: &Path| before.removing && !there(source) && before.done.keys().any(|from| from.starts_with(source));
    sources
        .iter()
        .filter(|source| !gone.contains(source.as_path()) && !taken_away(source))
        .cloned()
        .collect()
}

/// Lists what `job` had copied `before` it was cut off, as far as it `counts`, for Undo.
fn list_before(job: &Job, before: &Before, counts: impl Fn(&Path, &Copied) -> bool) {
    let mut made: Vec<Made> = before
        .done
        .iter()
        .filter(|(from, copied)| counts(from, copied))
        .map(|(from, copied)| Made {
            from: into_text(from),
            to: into_text(&copied.to),
        })
        .collect();
    made.sort_by(|a, b| a.from.cmp(&b.from));
    job.set(|v| v.made.extend(made));
}

/// Lists the copies that a `job` of `kind` had made `before`, as it is cancelled. A move has its originals still, and
/// nothing to take back.
fn list_whole(job: &Job, kind: JobKind, before: &Before) {
    if kind == JobKind::Copy {
        list_before(job, before, |_, copied| {
            version(&copied.to).is_some_and(|(size, _)| size == copied.was.0)
        });
    }
}

/// Has the previews let go of the items at `paths` until what it gives is dropped.
pub(super) fn release<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Freed {
    crate::host::previews::release(&paths.into_iter().map(into_text).collect::<Vec<_>>())
}

/// A file left to copy.
struct Todo {
    /// Its place among the steps.
    step: usize,
    /// Where its copy goes.
    to: PathBuf,
    /// The file that is there, whose place it takes.
    replaces: Option<Version>,
}

/// What became of the names of a job's files.
#[derive(Default)]
struct Names {
    /// The files to copy, by their steps. None for one whose place another took.
    todo: Vec<Option<Todo>>,
    /// The names this job has handed out so far, and the place in `todo` of the file that has each: nothing is copied yet,
    /// so the disk doesn't hold them.
    planned: HashMap<String, usize>,
    /// The steps that nobody wants copied.
    skipped: HashSet<usize>,
    /// The steps that were copied before, by the names their copies have.
    copied: HashMap<String, usize>,
    /// Those of them whose copy another file takes the place of.
    displaced: Vec<usize>,
}

/// How big a file is whose log is on the disk before it is copied. What is left of a smaller one may not be known after a
/// power cut.
const WORTH_WAITING: u64 = 64 << 20;

/// An original that was copied, and checked when asked.
struct Original {
    from: PathBuf,
    to: PathBuf,
    /// What it was as its copy began.
    was: Option<Version>,
    /// Whether its copy took the place of a file. If the original has another number since, that file was itself.
    replaced: bool,
    /// The number it had as its copy began, where that is asked later.
    number: Option<u64>,
}

/// The size of a file and when it was changed, by which a change since is known.
type Version = (u64, i64);

/// The version of the file at `path`. `None` when Windows can't say.
pub(super) fn version(path: &Path) -> Option<Version> {
    crate::fsx::stat(path).map(|found| (found.size, found.modified))
}

/// What became of a copy that was made.
struct Put {
    /// Whether it is where it was to go. One that was to replace a file isn't when its check failed.
    placed: bool,
    /// What its check found, if it found anything.
    trouble: Option<Failure>,
}

/// A job being copied: what it copies and what has been made so far.
struct Work<'a> {
    job: &'a Job,
    kind: JobKind,
    verify: bool,
    dest: PathBuf,
    sources: Vec<PathBuf>,
    steps: Vec<Step>,
    folders: Vec<(PathBuf, PathBuf)>,
    /// Which of the folders this job made there. All that is in such a one came with it, so Undo can take it back whole. One
    /// that was there already isn't Undo's to touch, only what went into it.
    new_folders: Vec<bool>,
    /// Whether an item gets a place that nothing had and that no other item has. Then what goes there needs no look at
    /// whether it is there.
    fresh: Vec<bool>,
    created: Vec<Vec<(PathBuf, PathBuf)>>,
    copied_from: Vec<Vec<Original>>,
    copies: Copies,
    done: Arc<AtomicU64>,
    /// Why the job can't go on, once a drive of it isn't there any more.
    lost: OnceLock<String>,
}

impl Work<'_> {
    /// Copies the files, which have `total` bytes, and ends the job. `before` is how far it had got when it was cut off.
    fn go(&mut self, before: Option<&Before>, total: u64) {
        let (job, kind) = (self.job, self.kind);
        let Some((todo, skipped)) = self.ask_names(before) else {
            if let Some(before) = before {
                list_whole(job, kind, before);
            }
            return self.end(JobState::Cancelled);
        };
        self.say_settled(&todo, &skipped, total);
        if !enough_room(job, &self.sources, &self.dest, self.room_for(&todo)) {
            let why = job.view().errors.last().map(|failure| failure.error.clone());
            // What is copied already is worth waiting for.
            if before.is_some() && self.wait(why.unwrap_or_default()) {
                return;
            }
            return self.end(JobState::Failed);
        }
        self.make_folders();
        // A preview may hold a file open, which then couldn't be replaced.
        let _freed = release(todo.iter().filter(|todo| todo.replaces.is_some()).map(|todo| &todo.to));
        // Small files go several at a time (where Windows' own copy goes one by one, a folder of thousands of
        // small files is mostly waiting on each file's opening and closing), one from every folder in turn; big ones one
        // at a time after, at the drive's full speed, with progress inside each.
        let (small, large): (Vec<Todo>, Vec<Todo>) = todo
            .into_iter()
            .partition(|todo| self.steps[todo.step].size < SMALL_FILE);
        let small = in_turn(small, |todo| todo.to.parent().map(Path::to_path_buf));
        if !self.copy_small(&small) || !self.copy_large(&large) {
            if self.has_lost_a_drive() {
                return;
            }
            // What a copy has made by now stays, and Undo takes it back. A move has taken no original away yet.
            if kind == JobKind::Copy {
                self.carry_folders();
                self.list_made(&HashSet::new());
            }
            return self.end(JobState::Cancelled);
        }
        if self.has_lost_a_drive() {
            return;
        }
        if let Some(before) = before {
            let listed: HashSet<&Path> = self.steps.iter().map(|step| step.from.as_path()).collect();
            let there = |path: &Path| exact::symlink_metadata(path).is_ok();
            list_before(job, before, |from, copied| {
                !listed.contains(from) && !there(from) && there(&copied.to)
            });
        }
        self.carry_folders();
        if kind == JobKind::Copy {
            self.list_made(&HashSet::new());
        } else {
            job.say(&[Line::Removing]);
            if let Some(log) = &job.log {
                log.settle();
            }
            self.remove_originals();
            if self.has_lost_a_drive() {
                return;
            }
        }
        self.end_done();
    }

    /// Has the job wait until it is told to go on, and says `why`. False when it can't.
    fn wait(&self, why: String) -> bool {
        self.copies.carry();
        wait_on(self.job, why)
    }

    /// Whether something failed because a drive isn't there any more. The job waits for it then, also when it is back.
    fn has_lost_a_drive(&self) -> bool {
        if self.job.view().errors.is_empty() || !self.misses_a_drive() {
            return false;
        }
        // What was written last may not have got there.
        self.job.say(&[Line::Lost]);
        self.wait(self.lost.get().cloned().unwrap_or_default())
    }

    /// Whether a drive of the job isn't there, or wasn't at an earlier look.
    fn misses_a_drive(&self) -> bool {
        if self.lost.get().is_none()
            && self.job.log.is_some()
            && let Err(error) = same_places(self.job)
        {
            // Another worker may have been faster.
            let _ = self.lost.set(error.to_string());
        }
        self.lost.get().is_some()
    }

    /// Ends the job as `state`. Before the job says it ended, the copies get their marks, so what shows them next
    /// shows their marks, and each item whose marks didn't come along is among its failures, once.
    fn end(&self, state: JobState) {
        self.copies.carry();
        tell_left(self.job, self.kind, &self.copies.take_left());
        finish(self.job, state);
    }

    /// Ends a job that ran to its end, as done when anything was copied or nothing failed, else as failed.
    fn end_done(&self) {
        let state = {
            let view = self.job.view();
            if view.failures(FailureKind::NotDone) == 0 || view.files_done > 0 {
                JobState::Done
            } else {
                JobState::Failed
            }
        };
        self.end(state);
    }

    /// Asks about the names that are taken: the files left to copy, each with where it goes, and the steps that nobody
    /// wants copied. None when the job was cancelled.
    /// A job that goes on has `before`: what is copied already isn't copied again, and what was asked isn't asked again.
    fn ask_names(&mut self, before: Option<&Before>) -> Option<(Vec<Todo>, HashSet<usize>)> {
        let (known, copied) = self.look_up(before)?;
        let names = self.ask_other_names(known, copied)?;
        for index in names.displaced {
            // Its copy goes, so its original must not, and Undo has nothing of it to take back.
            let step = &self.steps[index];
            self.copied_from[step.item].retain(|original| original.from != step.from);
            self.created[step.item].retain(|(from, _)| *from != step.from);
            self.copies.forget(&step.from);
        }
        Some((names.todo.into_iter().flatten().collect(), names.skipped))
    }

    /// What is known of each step from `before`, and the steps that are copied, by the names their copies have. None when
    /// the job was cancelled.
    fn look_up(&mut self, before: Option<&Before>) -> Option<(Vec<Known>, HashMap<String, usize>)> {
        let mut copied = HashMap::new();
        let Some(before) = before else {
            return Some((Vec::new(), copied));
        };
        let job = self.job;
        // Most of it is comparing.
        let state = if before.settled.is_some() {
            JobState::Checking
        } else {
            JobState::Copying
        };
        job.set(|v| v.state = state);
        let mut found_done = Vec::new();
        let mut all = Vec::with_capacity(self.steps.len());
        for (index, step) in self.steps.iter().enumerate() {
            // Tests: a file only the test of a pause while comparing makes.
            #[cfg(test)]
            if step
                .from
                .file_name()
                .is_some_and(|name| name == "glint-test-pause-on-purpose.bin")
            {
                job.steer(|control| control.paused = true);
            }
            if !job.hold_at(state) {
                return None;
            }
            let mut found = known(before, step, job);
            match &found {
                Known::Stopped => return None,
                Known::Copied { to, replaced, number } => {
                    let moves = self.kind == JobKind::Move;
                    let begun = before.begun.contains_key(&step.from);
                    if begun {
                        // Its log couldn't say so any more.
                        let was = (step.size, step.modified);
                        found_done.push(done_line(&step.from, to, was, (*replaced, *number)));
                    }
                    if moves && is_same(&step.from, to) {
                        job.set(|v| v.errors.push(itself(&step.from)));
                    } else {
                        copied.insert(key(to), index);
                        if begun || before.done.contains_key(&step.from) {
                            // Else it may be somebody's, and Undo mustn't take it.
                            self.created[step.item].push((step.from.clone(), to.clone()));
                        }
                        self.copies.add(&step.from, to, *replaced);
                        if moves {
                            self.copied_from[step.item].push(Original {
                                from: step.from.clone(),
                                to: to.clone(),
                                was: Some((step.size, step.modified)),
                                replaced: *replaced,
                                number: *number,
                            });
                        }
                    }
                    found = Known::Passed;
                }
                Known::ChangedThere { to } => {
                    let why = english!("Its copy was changed since, so both stay as they are");
                    job.set(|v| v.errors.push(Failure::not_done(into_text(to), said(why, &[]))));
                    found = Known::Passed;
                }
                Known::Unknown { to, why } => {
                    job.set(|v| v.errors.push(unchecked(to, why)));
                    found = Known::Passed;
                }
                Known::New | Known::Passed | Known::Goes { .. } | Known::Asks { .. } => {}
            }
            if matches!(found, Known::Passed) {
                self.pass_over(step);
            }
            all.push(found);
        }
        job.say(&found_done);
        job.set(|v| v.state = JobState::Copying);
        Some((all, copied))
    }

    /// [`Self::ask_names`] for what isn't `known` yet, step by step, of a job that goes on.
    fn ask_other_names(&self, known: Vec<Known>, copied: HashMap<String, usize>) -> Option<Names> {
        // Names that are taken are asked about first, in order (Replace, Replace with newer, Skip, Keep both; for the
        // rest too), so the copying after can go several files at a time.
        let (job, steps) = (self.job, &self.steps);
        // An answer for the rest from before it was cut off isn't one for what is there only since.
        let from_before = if known.is_empty() {
            None
        } else {
            job.always.lock().unwrap_or_else(PoisonError::into_inner).take()
        };
        let mut known = known.into_iter();
        let mut names = Names {
            todo: Vec::with_capacity(steps.len()),
            planned: HashMap::with_capacity(steps.len()),
            copied,
            ..Names::default()
        };
        for (index, step) in steps.iter().enumerate() {
            if !job.hold() {
                return None;
            }
            let (to, may_replace, anew) = match known.next() {
                Some(Known::Passed) => continue,
                Some(Known::Goes { to, replaces }) => (to, replaces, false),
                Some(Known::Asks { to }) => (to, false, true),
                _ => (step.to.clone(), false, false),
            };
            let there = (!self.fresh[step.item]).then(|| version(&to)).flatten();
            if there.is_some() && is_same(&step.from, &to) {
                // Its copy would take its own place, and a move would then delete it.
                job.set(|v| v.errors.push(itself(&step.from)));
                self.pass_over(step);
                continue;
            }
            let earlier = names.planned.contains_key(&key(&to));
            let mut file = Todo {
                step: index,
                to,
                replaces: there.filter(|_| may_replace && !earlier),
            };
            if (there.is_some() || earlier) && file.replaces.is_none() {
                let (answer, asked) = ask(job, &file.to, from_before.filter(|_| !anew))?;
                let goes = self.take_answer(answer, &mut file, there, &mut names);
                if asked && (goes || names.skipped.contains(&index)) {
                    job.say(&[self.named(index, goes.then_some(&file))]);
                }
                if !goes {
                    continue;
                }
            }
            if file.replaces.is_some()
                && let Some(other) = names.copied.remove(&key(&file.to))
            {
                // The copy of another file of this job, which a move leaves where it is then.
                names.skipped.insert(other);
                names.displaced.push(other);
            }
            names.planned.insert(key(&file.to), names.todo.len());
            names.todo.push(Some(file));
        }
        Some(names)
    }

    /// Does with `file` what the `answer` says about its name, where the file `there` is or one of `names` goes. Whether
    /// it is copied.
    fn take_answer(&self, answer: Answer, file: &mut Todo, there: Option<Version>, names: &mut Names) -> bool {
        let step = &self.steps[file.step];
        let earlier = names.planned.get(&key(&file.to)).copied();
        let answer = if answer == Answer::Newer {
            // Against the file that would be there: one this job copies there, or else the one there now.
            let rival = earlier
                .and_then(|at| names.todo[at].as_ref())
                .map(|other| &self.steps[other.step].from);
            if is_newer(&step.from, rival.unwrap_or(&file.to)) {
                Answer::Replace
            } else {
                Answer::Skip
            }
        } else {
            answer
        };
        match answer {
            Answer::Skip | Answer::Newer => {
                self.pass_over(step);
                names.skipped.insert(file.step);
                false
            }
            Answer::Both => {
                let Some(free) = free_name(&file.to, |name| names.planned.contains_key(name)) else {
                    let why = english!("Every numbered name is taken too, so it wasn't copied");
                    self.job.failed(&step.from, &file.to, said(why, &[]));
                    return false;
                };
                file.to = free;
                true
            }
            Answer::Replace => {
                // A file of this job that was to go there isn't copied, and a move leaves it where it is.
                if let Some(other) = earlier.and_then(|at| names.todo[at].take()) {
                    self.pass_over(&self.steps[other.step]);
                    names.skipped.insert(other.step);
                }
                file.replaces = there;
                true
            }
        }
    }

    /// The line that says that the file of the step `index` goes where `goes` says, or isn't copied.
    fn named(&self, index: usize, goes: Option<&Todo>) -> Line {
        Line::Named {
            from: (&self.steps[index].from).into(),
            to: goes.map(|todo| (&todo.to).into()),
            replaces: goes.and_then(|todo| todo.replaces),
        }
    }

    /// Writes down what became of the names, and that copying begins.
    fn say_settled(&self, todo: &[Todo], skipped: &HashSet<usize>, bytes: u64) {
        let Some(log) = &self.job.log else {
            return;
        };
        let mut lines: Vec<Line> = todo
            .iter()
            .filter(|todo| todo.replaces.is_some() || todo.to != self.steps[todo.step].to)
            .map(|todo| self.named(todo.step, Some(todo)))
            .collect();
        lines.extend(skipped.iter().map(|&index| self.named(index, None)));
        lines.push(Line::Settled {
            files: self.steps.len() as u64,
            bytes,
        });
        log.say(&lines);
        // What is found at a free name later is taken for the job's own.
        log.settle();
    }

    /// The bytes that the files of `todo` need. One that replaces a file gives back what that had, but only once it is
    /// whole.
    fn room_for(&self, todo: &[Todo]) -> u64 {
        let size = |todo: &Todo| self.steps[todo.step].size;
        let needed: u64 = todo.iter().map(size).sum();
        let given: u64 = todo.iter().filter_map(|todo| todo.replaces).map(|(size, _)| size).sum();
        let beside = todo.iter().filter(|todo| todo.replaces.is_some()).map(size).max();
        needed.saturating_sub(given).max(beside.unwrap_or(0))
    }

    /// Makes the folders that aren't there yet, and notes which those were. Looked at only now: a question may have stood for
    /// an hour, and what somebody else made there meanwhile isn't Undo's to take back.
    fn make_folders(&mut self) {
        let make = |(from, to): &(PathBuf, PathBuf)| {
            make_folder(from, to).unwrap_or_else(|e| {
                self.job.to_try(Again {
                    from: from.clone(),
                    to: to.clone(),
                    failure: Failure::not_done(into_text(to), crate::fsx::describe(&e)),
                });
                false
            })
        };
        self.new_folders = self.folders.iter().map(make).collect();
    }

    /// Counts a file that isn't copied as done.
    fn pass_over(&self, step: &Step) {
        self.done.fetch_add(step.size, Ordering::Relaxed);
        self.job.set(|v| {
            v.files_done += 1;
            v.bytes_done = self.done.load(Ordering::Relaxed);
        });
    }

    /// Makes the copy of `todo` with `copy`, has `check` compare it when asked, and puts it in its place.
    ///
    /// # Errors
    ///
    /// When it can't be copied or put there, or the job is stopped. A file that it was to replace is still there then.
    ///
    /// What the job's log is to hear of is put into `said`, and written with that the copy begins.
    fn put(
        &self,
        todo: &Todo,
        said: &mut Vec<Line>,
        copy: impl FnOnce(&Path) -> Result<(), FileError>,
        check: impl FnOnce(&Path) -> Result<bool, FileError>,
    ) -> Result<Put, FileError> {
        let (from, to) = (&self.steps[todo.step].from, &todo.to);
        let replaces = todo.replaces.is_some();
        let big = self.steps[todo.step].size >= SMALL_FILE;
        if big && !replaces && exact::symlink_metadata(to).is_ok() {
            // Known before it is copied, not after.
            return Err(FileError::Copy(io::ErrorKind::AlreadyExists.into()));
        }
        let beside = (replaces || big).then(|| Beside::of(to));
        let at = beside.as_ref().map_or(to.as_path(), Beside::path);
        if self.job.log.is_some() {
            said.push(Line::Begin {
                from: from.into(),
                to: to.into(),
                beside: beside.as_ref().map(|beside| beside.path().into()),
                at: now_ms(),
            });
            self.job.say(said);
            said.clear();
            // Else nobody would know what a big file under another name is, if the power went.
            let size = self.steps[todo.step].size;
            if let Some(log) = self.job.log.as_ref().filter(|_| size >= WORTH_WAITING) {
                log.settle();
            }
        }
        copy(at)?;
        let trouble = if self.verify {
            match check(at) {
                Ok(true) => None,
                Ok(false) => Some(differs(to, replaces)),
                Err(FileError::Cancelled) => return Err(FileError::Cancelled),
                Err(e) => Some(unchecked(to, &e)),
            }
        } else {
            None
        };
        let placed = match beside {
            Some(beside) if !replaces => beside.settle(to).map(|()| true)?,
            Some(beside) if trouble.is_none() => {
                // Much time may have passed since that was settled.
                if version(to).is_some_and(|there| Some(there) != todo.replaces) {
                    return Err(FileError::ChangedThere);
                }
                beside.replace(to).map(|()| true)?
            }
            Some(_) => false,
            None => true,
        };
        if placed {
            self.copies.add(from, to, replaces);
        }
        Ok(Put { placed, trouble })
    }

    /// The original that `todo` is a copy of, as it is before it is copied. A move looks again before it deletes it.
    fn original(&self, todo: &Todo) -> Original {
        let from = &self.steps[todo.step].from;
        let (moved, replaced) = (self.kind == JobKind::Move, todo.replaces.is_some());
        Original {
            from: from.clone(),
            to: todo.to.clone(),
            was: moved.then(|| version(from)).flatten(),
            replaced,
            number: (moved && replaced).then(|| number(from)).flatten(),
        }
    }

    /// What the log is to hear of the copy of `todo` that is `good`, or isn't.
    fn outcome(&self, todo: &Todo, good: Option<&Original>) -> Option<Line> {
        self.job.log.as_ref()?;
        let step = &self.steps[todo.step];
        let Some(original) = good else {
            // Without its drive nobody can tell what is left of it there.
            return (!self.misses_a_drive()).then(|| Line::Not {
                from: (&step.from).into(),
            });
        };
        // As it was before it was copied. Of a copy that is what the listing says, which is no later.
        let was = original.was.unwrap_or((step.size, step.modified));
        Some(done_line(
            &step.from,
            &todo.to,
            was,
            (original.replaced, original.number),
        ))
    }

    /// Copies the small files, several at a time. False when the job was stopped.
    fn copy_small(&mut self, small: &[Todo]) -> bool {
        let progress = SmallProgress::new(self.job, &self.done);
        let stopped = AtomicBool::new(false);
        let next = AtomicUsize::new(0);
        let workers = small_workers(small.len(), self.job);
        // Per worker: which small files it copied (their place in `small`), and the originals of those that are good to
        // take away (copied, and checked when asked).
        let made: Vec<Vec<(usize, Option<Original>)>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for index in 0..workers {
                let worker = || self.copy_small_files(small, &next, &stopped, &progress);
                match std::thread::Builder::new()
                    .name(format!("queue-copy-{index}"))
                    .spawn_scoped(scope, worker)
                {
                    Ok(handle) => handles.push(handle),
                    Err(_) => self.thread_failed(),
                }
            }
            handles
                .into_iter()
                .filter_map(|h| {
                    if let Ok(made) = h.join() {
                        Some(made)
                    } else {
                        self.thread_failed();
                        None
                    }
                })
                .collect()
        });
        progress.tell(None);
        let mut ordered: Vec<(usize, Option<Original>)> = made.into_iter().flatten().collect();
        ordered.sort_unstable_by_key(|(at, _)| small[*at].step);
        for (at, original) in ordered {
            let todo = &small[at];
            let step = &self.steps[todo.step];
            self.created[step.item].push((step.from.clone(), todo.to.clone()));
            self.copied_from[step.item].extend(original);
        }
        !stopped.load(Ordering::SeqCst)
    }

    /// Reports a small-copy worker that couldn't start or panicked. What it copied before is dropped, so a move
    /// takes none of its originals away: nothing is lost, and the job says it went wrong.
    fn thread_failed(&self) {
        self.job.set(|v| {
            v.errors.push(Failure::not_done(
                into_text(&self.dest),
                said(english!("A copying thread failed unexpectedly"), &[]),
            ));
        });
    }

    /// One of the small files' workers: copies the next file of `small` until none is left or the job stops. Returns
    /// the files it copied (their place in `small`), each with its original where that is good to take away.
    fn copy_small_files(
        &self,
        small: &[Todo],
        next: &AtomicUsize,
        stopped: &AtomicBool,
        progress: &SmallProgress<'_>,
    ) -> Vec<(usize, Option<Original>)> {
        let (job, steps) = (self.job, &self.steps);
        let mut mine: Vec<(usize, Option<Original>)> = Vec::new();
        // The end of one copy is written with the beginning of the next.
        let mut told = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(todo) = small.get(at) else { break };
            // Tests: a file only the panic test makes, so no other test's worker can take the panic.
            #[cfg(test)]
            assert_ne!(
                todo.to.file_name(),
                Some(std::ffi::OsStr::new("glint-test-panic-on-purpose.bin")),
                "on purpose"
            );
            let step = &steps[todo.step];
            let ends = stopped.load(Ordering::SeqCst) || self.lost.get().is_some();
            if ends || !job.hold() || !wait_for(step.size, job) {
                stopped.store(true, Ordering::SeqCst);
                break;
            }
            let original = self.original(todo);
            let put = self.put(
                todo,
                &mut told,
                |to| copy_plain(&step.from, to).map_err(FileError::Copy),
                |copy| same(&step.from, copy, job),
            );
            match put {
                Ok(Put { placed, trouble }) => {
                    if self.verify && trouble.is_none() {
                        progress.checked.fetch_add(1, Ordering::Relaxed);
                    }
                    let good = (placed && trouble.is_none()).then_some(original);
                    told.extend(self.outcome(todo, good.as_ref()));
                    if placed {
                        mine.push((at, good));
                    }
                    if let Some(trouble) = trouble {
                        job.set(|v| v.errors.push(trouble));
                    }
                }
                Err(FileError::Cancelled) => {
                    stopped.store(true, Ordering::SeqCst);
                    break;
                }
                Err(e) => {
                    told.extend(self.outcome(todo, None));
                    job.failed(&step.from, &todo.to, e.to_string());
                }
            }
            self.done.fetch_add(step.size, Ordering::Relaxed);
            progress.file_done(&step.from);
        }
        job.say(&told);
        mine
    }

    /// Copies the big files, one at a time. False when the job was stopped.
    fn copy_large(&mut self, large: &[Todo]) -> bool {
        let job = self.job;
        let pace = Pace::new(self.done.load(Ordering::Relaxed), Instant::now());
        // The small files' speed says nothing of the big ones'.
        job.set(|v| v.speed = 0.0);
        for todo in large {
            let step = &self.steps[todo.step];
            if self.lost.get().is_some() || !job.hold() {
                return false;
            }
            job.set(|v| v.current = Some(into_text(&step.from)));
            let base = self.done.load(Ordering::Relaxed);
            let original = self.original(todo);
            let put = self.put(
                todo,
                &mut Vec::new(),
                |to| copy_file(&step.from, to, job, &self.done, base, &pace),
                |copy| {
                    job.set(|v| v.state = JobState::Checking);
                    let checked = same(&step.from, copy, job);
                    job.set(|v| {
                        if v.state == JobState::Checking {
                            v.state = JobState::Copying;
                        }
                    });
                    checked
                },
            );
            match put {
                Ok(Put { placed, trouble }) => {
                    let good = (placed && trouble.is_none()).then_some(&original);
                    job.say(&Vec::from_iter(self.outcome(todo, good)));
                    if placed {
                        self.created[step.item].push((step.from.clone(), todo.to.clone()));
                        if trouble.is_none() {
                            self.copied_from[step.item].push(original);
                        }
                    }
                    job.set(|v| {
                        v.verified += u64::from(self.verify && trouble.is_none());
                        v.errors.extend(trouble);
                    });
                }
                Err(FileError::Cancelled) => return false,
                Err(e) => {
                    job.say(&Vec::from_iter(self.outcome(todo, None)));
                    job.failed(&step.from, &todo.to, e.to_string());
                }
            }
            self.done.store(base + step.size, Ordering::Relaxed);
            let now = self.done.load(Ordering::Relaxed);
            let speed = pace.speed(now, Instant::now());
            job.set(|v| {
                v.files_done += 1;
                v.bytes_done = now;
                v.speed = speed.unwrap_or(v.speed);
            });
        }
        true
    }

    /// Gives the folders there the marks of their originals, before a move takes those away. No copy takes a folder's
    /// streams, so they are read and written (`marks::carry`). One that was there already keeps its own.
    fn carry_folders(&self) {
        let folders = |new: bool| -> Vec<(String, String)> {
            let folders = self.folders.iter().zip(&self.new_folders);
            let folders = folders.filter(|(_, is_new)| **is_new == new);
            // Marks take a path as text.
            folders
                .map(|((from, to), _)| (into_text(from), into_text(to)))
                .collect()
        };
        self.copies.keep_left(carry(&folders(true), Transfer::Copy));
        self.copies.keep_left(carry_merged(&folders(false)));
    }

    /// Undo's list of a copy: the folders this job made, each with all that is in it, and any other file by itself. The
    /// `only` copies, as [`key`] makes their paths, aren't on it, and neither is a folder with one in it: nothing else may
    /// be left of those files.
    fn list_made(&self, only: &HashSet<String>) {
        let with_one: HashSet<&Path> = only.iter().flat_map(|copy| Path::new(copy).ancestors()).collect();
        let is_spare = |(_, to): &&(PathBuf, PathBuf)| !only.contains(&key(to));
        let is_whole = |(_, to): &(PathBuf, PathBuf)| !with_one.contains(Path::new(&key(to)));
        self.list(self.created.iter().flatten().filter(is_spare), |(_, to)| to, is_whole);
    }

    /// Undo's list of a move: what left where it was, `files` and the `folders` that were left empty (as `key` makes them).
    /// Such a folder goes back whole when this job made it there, any other file by itself. What stayed isn't on the list,
    /// so Undo never puts its copy back over it.
    fn list_left(&self, files: &[(PathBuf, PathBuf)], folders: &HashSet<String>) {
        // Two folders of one name have one folder there, which is neither's alone.
        let mut shared: HashMap<String, usize> = HashMap::with_capacity(self.folders.len());
        for (_, to) in &self.folders {
            *shared.entry(key(to)).or_default() += 1;
        }
        let left_whole =
            |(from, to): &(PathBuf, PathBuf)| shared.get(&key(to)) == Some(&1) && folders.contains(&key(from));
        // By where it was: an item can be in another one of the job, and leaves once.
        self.list(files.iter(), |(from, _)| from, left_whole);
    }

    /// Puts on Undo's list each folder this job made that `is_whole`, and of `files` those in none of them. What is in what
    /// is told by the path that `by` gives of each.
    fn list<'b>(
        &'b self,
        files: impl Iterator<Item = &'b (PathBuf, PathBuf)>,
        by: fn(&(PathBuf, PathBuf)) -> &PathBuf,
        is_whole: impl Fn(&(PathBuf, PathBuf)) -> bool,
    ) {
        let mut whole: HashSet<String> = HashSet::new();
        let is_in = |whole: &HashSet<String>, path: &Path| {
            let path = key(path);
            let mut above = Path::new(&path).ancestors().filter_map(Path::to_str);
            !whole.is_empty() && above.any(|folder| whole.contains(folder))
        };
        let mut listed = Vec::new();
        // Each folder stands before those in it.
        let new = self.folders.iter().zip(&self.new_folders);
        for (folder, _) in new.filter(|(_, is_new)| **is_new) {
            if !is_in(&whole, by(folder)) && is_whole(folder) {
                whole.insert(key(by(folder)));
                listed.push(folder);
            }
        }
        listed.extend(files.filter(|file| !is_in(&whole, by(file))));
        let listed = listed.into_iter().map(|(from, to)| Made {
            from: into_text(from),
            to: into_text(to),
        });
        self.job.set(|v| v.made.extend(listed));
    }

    /// Takes away the originals that a move copied (and checked), file by file, then the folders left empty. What was
    /// skipped, failed, or changed since it was copied stays where it was.
    /// Lists for Undo what left.
    fn remove_originals(&self) {
        let mut went = Went::default();
        self.take_away(&mut went);
        self.list_left(&went.files, &went.folders);
        let is_there = |source: &PathBuf| exact::symlink_metadata(source).is_ok();
        if self.job.view().made.is_empty() && self.sources.iter().any(is_there) {
            // It has copied, if anything.
            self.job.set(|v| v.stayed = true);
            self.list_made(&went.only_copies);
        }
    }

    /// Takes away what [`Work::remove_originals`] says, and tells in `went` what became of it.
    fn take_away(&self, went: &mut Went) {
        let mut has_files = vec![false; self.sources.len()];
        for step in &self.steps {
            has_files[step.item] = true;
        }
        let (job, copies) = (self.job, &self.copies);
        let _freed = release(&self.sources);
        // The copies have their marks before an original goes; then the line an original had beside it or on this PC goes
        // with it. Never sooner: a move that is stopped, or a copy that fails its check, leaves the original as it was,
        // marks and all.
        #[cfg(test)]
        if let Some(meanwhile) = ONCE_COPIED.take() {
            meanwhile();
        }
        copies.carry();
        // The files that are items themselves, and the folders that went: what is beside them is written once for them all.
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        'sources: for ((originals, source), has_files) in self.copied_from.iter().zip(&self.sources).zip(has_files) {
            let mut gone = Vec::new();
            for Original {
                from,
                to,
                was,
                replaced,
                number: had,
            } in originals
            {
                // Much may have happened since the first files were copied.
                let now = version(from);
                let kept = if now.is_none() {
                    went.only_copies.insert(key(to));
                    Some(english!("The original isn't there any more, so only its copy is left"))
                } else if now != *was {
                    Some(english!(
                        "It was changed while it was moved: the original stays, and there is a copy"
                    ))
                } else if *replaced && (had.is_none() || number(from) != *had) {
                    went.only_copies.insert(key(to));
                    Some(english!(
                        "Windows can't tell the original from the copy that took its place, so both stay"
                    ))
                } else if version(to).map(|(size, _)| size) == was.map(|(size, _)| size) {
                    None
                } else if exact::is_dir(&self.dest) {
                    Some(english!("Its copy isn't there any more, so the original stays"))
                } else {
                    // The drive or the share has gone, and with it who knows what.
                    let why = english!("This folder can't be reached any more, so the originals that are left stay");
                    job.set(|v| {
                        v.errors.push(Failure::not_done(into_text(&self.dest), said(why, &[])));
                    });
                    self.tell_gone(&gone);
                    files.append(&mut gone);
                    break 'sources;
                };
                if let Some(why) = kept {
                    job.set(|v| v.errors.push(Failure::not_done(into_text(from), said(why, &[]))));
                    continue;
                }
                match exact::remove_file(from) {
                    Ok(()) => {
                        gone.push((into_text(from), into_text(to)));
                        went.files.push((from.clone(), to.clone()));
                    }
                    Err(e) => job.set(|v| {
                        v.errors.push(Failure::not_done(
                            into_text(from),
                            said(
                                english!("Copied, but the original couldn't go: {error}"),
                                &[("error", &e.to_string())],
                            ),
                        ));
                    }),
                }
            }
            // One of whose files none went stays as it was, with the empty folders in it: it was copied, not moved.
            let is_going = !gone.is_empty() || !has_files;
            if !exact::is_dir(source) {
                self.tell_gone(&gone);
                files.append(&mut gone);
                continue;
            }
            copies.keep_left(carry_files(&gone, Transfer::Move));
            if is_going {
                let (came, mut emptied) = (copies.came(source), Vec::new());
                remove_empty(source, &item_root(&self.dest, source), came, &mut emptied);
                went.folders.extend(emptied.iter().map(|folder| key(folder)));
                if came {
                    folders.extend(emptied.iter().map(into_text));
                }
                let root = item_root(&self.dest, source);
                if exact::symlink_metadata(source).is_err() {
                    // It stands for all that was in it, but for what has another name there.
                    gone.retain(|(from, to)| base_name(from) != base_name(to));
                    gone.push((into_text(source), into_text(&root)));
                }
                self.tell_gone(&gone);
            }
        }
        copies.keep_left(carry_files(&files, Transfer::Move));
        take_lines(folders);
    }

    /// Says in the job's view what a move took away, each with where it is now.
    fn tell_gone(&self, gone: &[(String, String)]) {
        let went = gone.iter().map(|(from, to)| Made {
            from: from.clone(),
            to: to.clone(),
        });
        self.job.set(|v| v.went.extend(went));
    }
}

/// What became of the originals of a move.
#[derive(Default)]
struct Went {
    /// The files that left where they were, each with its copy.
    files: Vec<(PathBuf, PathBuf)>,
    /// The folders that did, as [`key`] makes their paths.
    folders: HashSet<String>,
    /// The copies that may be all there is of their files, as [`key`] makes their paths: the original wasn't there, or may
    /// be the copy itself.
    only_copies: HashSet<String>,
}

/// The items of `sources` that aren't already what is in `dest` under their name, and what the job says of the others.
fn without_itself(sources: Vec<PathBuf>, dest: &Path) -> (Vec<PathBuf>, Vec<Failure>) {
    let mut failures = Vec::new();
    let mut others = Vec::with_capacity(sources.len());
    for source in sources {
        if name_there(&source).is_some_and(|name| is_same(&source, &dest.join(name))) {
            failures.push(itself(&source));
        } else {
            others.push(source);
        }
    }
    (others, failures)
}

/// The line of a file that is copied. `was` is its original, `replaced` whether it took the place of a file.
fn done_line(from: &Path, to: &Path, was: Version, (replaced, number): (bool, Option<u64>)) -> Line {
    Line::Done(DoneLine {
        from: from.into(),
        to: to.into(),
        size: was.0,
        modified: was.1,
        replaced,
        number,
        at: now_ms(),
    })
}

/// What a job says of an item at `path` that would go where it is.
fn itself(path: &Path) -> Failure {
    let why = english!("It is there already: both paths lead to the same item");
    Failure::not_done(into_text(path), said(why, &[]))
}

/// What the small files' workers have done, counted with atomics. The job's view is brought up to date every
/// `TELL_EVERY_MS` milliseconds by whichever worker comes by then, not by every file.
struct SmallProgress<'a> {
    job: &'a Job,
    done: &'a AtomicU64,
    started: Instant,
    files: AtomicU64,
    checked: AtomicU64,
    /// The files done and checked that the job's view has been told of.
    reported: Mutex<(u64, u64)>,
    last_tell: AtomicU64,
}

impl<'a> SmallProgress<'a> {
    fn new(job: &'a Job, done: &'a AtomicU64) -> Self {
        SmallProgress {
            job,
            done,
            started: Instant::now(),
            files: AtomicU64::new(0),
            checked: AtomicU64::new(0),
            reported: Mutex::new((0, 0)),
            last_tell: AtomicU64::new(0),
        }
    }

    /// Brings the job's view up to date, with `current` as the file being copied when given.
    fn tell(&self, current: Option<&Path>) {
        let mut reported = self.reported.lock().unwrap_or_else(PoisonError::into_inner);
        let (files, checked) = (self.files.load(Ordering::Relaxed), self.checked.load(Ordering::Relaxed));
        let (new_files, new_checked) = (files - reported.0, checked - reported.1);
        *reported = (files, checked);
        let bytes = self.done.load(Ordering::Relaxed);
        let speed = nearest_f64(bytes) / self.started.elapsed().as_secs_f64().max(0.001);
        self.job.set(|v| {
            v.files_done += new_files;
            v.verified += new_checked;
            v.bytes_done = bytes;
            v.speed = speed;
            if let Some(current) = current {
                v.current = Some(into_text(current));
            }
        });
    }

    /// Counts the file copied from `from` as done, and tells the job's view when it's time.
    fn file_done(&self, from: &Path) {
        self.files.fetch_add(1, Ordering::Relaxed);
        let at_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let last = self.last_tell.load(Ordering::Relaxed);
        if at_ms >= last + TELL_EVERY_MS
            && self
                .last_tell
                .compare_exchange(last, at_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.tell(Some(from));
        }
    }
}

/// The copies a job made, whose marks follow them where they are kept beside the files or on this PC and not in
/// them (`marks::carry`): some hundreds at a time, and when the job ends however it ends. One file at a time
/// would write a folder's `.glint-marks` again for every file in it. The pairs are text, which marks take.
#[derive(Default)]
struct Copies {
    new: Mutex<NewCopies>,
    /// The items whose marks didn't come along, for the job to tell when it ends.
    left: Mutex<Vec<Uncarried>>,
}

/// The copies whose marks are still to go along.
#[derive(Default)]
struct NewCopies {
    /// Each behind its original.
    pairs: Vec<(String, String)>,
    /// Those that replaced a file.
    replaced: Vec<String>,
}

/// How many items' marks are carried at once.
pub(super) const MARKS_AT_ONCE: usize = 512;

impl Copies {
    fn add(&self, from: &Path, to: &Path, replaced: bool) {
        let to = into_text(to);
        let is_full = {
            let mut new = self.new.lock().unwrap_or_else(PoisonError::into_inner);
            if replaced {
                new.replaced.push(to.clone());
            }
            new.pairs.push((into_text(from), to));
            new.pairs.len() >= MARKS_AT_ONCE
        };
        if is_full {
            self.carry();
        }
    }

    /// The copy of the file at `from` isn't there any more.
    fn forget(&self, from: &Path) {
        let from = into_text(from);
        let mut new = self.new.lock().unwrap_or_else(PoisonError::into_inner);
        new.pairs.retain(|(other, _)| *other != from);
    }

    fn carry(&self) {
        let NewCopies { pairs, replaced } =
            std::mem::take(&mut *self.new.lock().unwrap_or_else(PoisonError::into_inner));
        if !replaced.is_empty() {
            // The marks there are those of the files that were replaced.
            take_lines(replaced);
        }
        if !pairs.is_empty() {
            self.keep_left(carry_files(&pairs, Transfer::Copy));
        }
    }

    /// Whether the marks of `item` and of all that was in it came along, as far as they were carried.
    fn came(&self, item: &Path) -> bool {
        let item = into_text(item);
        let left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        !left.iter().any(|left| Path::new(&left.source).starts_with(&item))
    }

    /// Keeps the items whose marks didn't come along.
    fn keep_left(&self, left: Vec<Uncarried>) {
        if !left.is_empty() {
            self.left.lock().unwrap_or_else(PoisonError::into_inner).extend(left);
        }
    }

    /// The items whose marks didn't come along, taken.
    fn take_left(&self) -> Vec<Uncarried> {
        std::mem::take(&mut *self.left.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for Copies {
    /// Every way a job ends carries first (`Work::end`), so pairs are left only when its thread unwinds. Their marks
    /// still follow, and no job is left to tell.
    fn drop(&mut self) {
        self.carry();
    }
}

/// The copy at `to` that reads back unlike its original. One that `replaces` a file is gone, and the file stays.
fn differs(to: &Path, replaces: bool) -> Failure {
    let why = if replaces {
        english!("The copy differs from its original, so the file here wasn't replaced")
    } else {
        english!("It differs from its original after copying: the copy is kept, to look at")
    };
    Failure::not_done(into_text(to), said(why, &[]))
}

/// The copy at `to` that couldn't be read back, or whose original couldn't, and why.
fn unchecked(to: &Path, error: &FileError) -> Failure {
    Failure::not_done(
        into_text(to),
        said(english!("Couldn't check it: {error}"), &[("error", &error.to_string())]),
    )
}

/// Removes the empty folders of the moved folder `dir`, from the bottom up, and `dir` itself if it ends up empty. Those
/// that aren't in its copy `to` stay. A link to a folder, a junction too, isn't one of them: it was left out, so it stays,
/// and what it points at too. Those that went are added to `gone`. When the marks `came` along, one that has only those of
/// what was in it is empty.
pub(super) fn remove_empty(dir: &Path, to: &Path, came: bool, gone: &mut Vec<PathBuf>) {
    if exact::is_link(dir) || !exact::is_dir(to) || is_same(dir, to) {
        return;
    }
    if let Ok(entries) = exact::read_dir(dir) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let name = entry.file_name();
                remove_empty(&dir.join(&name), &to.join(&name), came, gone);
            }
        }
    }
    let mut removed = exact::remove_dir(dir);
    if removed.is_err() && is_left_empty(dir, came) {
        // Windows doesn't remove a read-only folder.
        clear_read_only(dir);
        removed = exact::remove_dir(dir);
    }
    if removed.is_ok() {
        gone.push(dir.to_path_buf());
    }
}

/// Whether nothing is left in the folder `dir`. When the marks `came` along, the file that has them beside what was in it is
/// done with, and goes.
fn is_left_empty(dir: &Path, came: bool) -> bool {
    let Ok(left) = exact::read_dir(dir) else {
        return false;
    };
    let mut left = left.flatten();
    match (left.next(), left.next()) {
        (None, _) => true,
        (Some(only), None) if came && only.file_name().eq_ignore_ascii_case(BESIDE_NAME) => {
            // A line that Glint can't read, another program's say, went nowhere.
            crate::marks::beside::read(dir).is_some_and(|marks| marks.refused == 0)
                && exact::remove_file(&only.path()).is_ok()
        }
        _ => false,
    }
}

/// Files under this size are copied several at a time.
pub(super) const SMALL_FILE: u64 = 1 << 20;
/// How often (ms) the small files' workers bring the job's view and the app up to date.
const TELL_EVERY_MS: u64 = 75;
/// Tests: how many workers the small files get (0: as usual). A static, as a test can't hand it to the run.
#[cfg(test)]
pub(super) static FORCE_WORKERS: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
thread_local! {
    /// Tests: what somebody does once a move has copied everything, before the originals go.
    pub(super) static ONCE_COPIED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

/// How many threads copy `count` small files of `job`.
fn small_workers(count: usize, job: &Job) -> usize {
    let workers = workers(count, || slowest(&job.drives()));
    #[cfg(test)]
    let workers = match FORCE_WORKERS.load(Ordering::Relaxed) {
        0 => workers,
        n => n,
    };
    workers
}

#[cfg(test)]
mod tests {
    use super::super::JobView;
    use super::*;

    /// A move of the file `from` to `to`, checked, with nothing copied yet.
    fn work<'a>(job: &'a Job, from: &Path, to: &Path) -> Work<'a> {
        Work {
            job,
            kind: JobKind::Move,
            verify: true,
            dest: to.parent().unwrap().to_path_buf(),
            sources: vec![from.to_path_buf()],
            steps: vec![Step {
                from: from.to_path_buf(),
                to: to.to_path_buf(),
                size: 3,
                modified: 0,
                item: 0,
            }],
            folders: Vec::new(),
            new_folders: Vec::new(),
            fresh: vec![false],
            created: vec![Vec::new()],
            copied_from: vec![Vec::new()],
            copies: Copies::default(),
            done: Arc::default(),
            lost: OnceLock::new(),
        }
    }

    /// A folder with a file `from` ("new") and a file `to` ("old").
    fn two_files(test: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("glint-queue-put-{test}-{}", std::process::id()));
        crate::fsx::tidy(std::fs::remove_dir_all(&dir));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, "new").unwrap();
        std::fs::write(&to, "old").unwrap();
        (dir, from, to)
    }

    fn files_in(dir: &Path) -> usize {
        std::fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn a_copy_that_is_stopped_or_fails_its_check_replaces_nothing() {
        let (dir, from, to) = two_files("check");
        let job = Job::new(JobView::default(), Vec::new(), PathBuf::new());
        let work = work(&job, &from, &to);
        let todo = Todo {
            step: 0,
            to: to.clone(),
            replaces: version(&to),
        };
        let copy = |at: &Path| {
            assert_ne!(at, to, "the copy is made beside the file");
            std::fs::copy(&from, at).map(drop).map_err(FileError::Copy)
        };
        let differs = work.put(&todo, &mut Vec::new(), copy, |_| Ok(false)).unwrap();
        assert!(!differs.placed && differs.trouble.is_some());
        let unchecked = work
            .put(&todo, &mut Vec::new(), copy, |_| {
                Err(FileError::Check(io::ErrorKind::NotFound.into()))
            })
            .unwrap();
        assert!(!unchecked.placed && unchecked.trouble.is_some());
        let stopped = work.put(&todo, &mut Vec::new(), copy, |_| Err(FileError::Cancelled));
        assert!(matches!(stopped, Err(FileError::Cancelled)));
        let halfway = |at: &Path| {
            std::fs::write(at, "n").unwrap();
            Err(FileError::Cancelled)
        };
        assert!(work.put(&todo, &mut Vec::new(), halfway, |_| Ok(true)).is_err());
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        assert_eq!(files_in(&dir), 2, "nothing of the copies stays");
        let other = Todo {
            to: to.clone(),
            replaces: Some((3, 1)),
            ..todo
        };
        let changed = work.put(&other, &mut Vec::new(), copy, |_| Ok(true));
        assert!(matches!(changed, Err(FileError::ChangedThere)));
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        let good = work.put(&todo, &mut Vec::new(), copy, |_| Ok(true)).unwrap();
        assert!(good.placed && good.trouble.is_none());
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert_eq!(files_in(&dir), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_original_changed_since_its_copy_isnt_taken_away() {
        let (dir, from, to) = two_files("changed");
        let job = Job::new(JobView::default(), Vec::new(), PathBuf::new());
        let mut work = work(&job, &from, &to);
        let was = version(&from);
        std::fs::write(&from, "changed since").unwrap();
        std::fs::write(&to, "new").unwrap();
        work.copied_from[0].push(Original {
            from: from.clone(),
            to: to.clone(),
            was,
            replaced: false,
            number: None,
        });
        work.remove_originals();
        assert_eq!(std::fs::read(&from).unwrap(), b"changed since");
        assert_eq!(job.view().errors.len(), 1);
        // Nor one that Windows says nothing of, or whose copy isn't whole or there any more.
        work.copied_from[0][0].was = None;
        work.remove_originals();
        work.copied_from[0][0].was = version(&from);
        work.remove_originals();
        std::fs::remove_file(&to).unwrap();
        work.remove_originals();
        work.dest = dir.join("a drive that has gone");
        work.remove_originals();
        assert_eq!(std::fs::read(&from).unwrap(), b"changed since");
        assert_eq!(job.view().errors.len(), 5);
        std::fs::write(&to, "changed since").unwrap();
        // Nor one that isn't the file it was: its copy took its own place, seen through two shares of one server.
        for had in [number(&from).map(|number| number + 1), None] {
            work.dest = dir.clone();
            work.copied_from[0][0].replaced = true;
            work.copied_from[0][0].number = had;
            work.remove_originals();
        }
        assert!(from.exists());
        assert_eq!(std::mem::take(&mut job.view().errors).len(), 7);
        work.copied_from[0][0].number = number(&from);
        work.remove_originals();
        assert!(!from.exists());
        assert_eq!(job.view().errors, []);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
