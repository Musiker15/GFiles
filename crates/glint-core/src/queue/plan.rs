//! What a job does before it copies. It renames what a move keeps on one drive, lists the files in its items, and
//! checks that the destination has room for them.

use super::log::Line;
use super::names::key;
use super::run::MARKS_AT_ONCE;
use super::{Failure, Job, JobKind, JobState, Made, Step, exact};
use crate::marks::Transfer;
use crate::marks::carry::{Uncarried, carry};
use crate::said;
use crate::shell::{ELSEWHERE, is_special};
use glint_model::english;
use glint_model::entries::attr::{ENCRYPTED, REPARSE_POINT};
use glint_model::format::format_size;
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::{into_text, name_there};
use glint_win::files::move_no_replace;
use glint_win::security::inheritance::{FolderRights, inherit};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// What a job is to copy.
pub(super) struct Plan {
    /// The files.
    pub(super) steps: Vec<Step>,
    /// The folders to make, each with the one it is a copy of.
    pub(super) folders: Vec<(PathBuf, PathBuf)>,
    /// Whether there is something that Windows' copy engine does more to than copy, or that can't be read.
    pub(super) special: bool,
}

/// What's in the items to copy: their files (and the folders to make, each with the one it is a copy of), under
/// `dest`. The listing waits while the job is paused, and there is no plan once it is cancelled.
pub(super) fn plan(job: &Job, sources: &[PathBuf], dest: &Path, failures: &mut Vec<Failure>) -> Option<Plan> {
    let mut steps = Vec::new();
    let mut folders = Vec::new();
    let mut special = false;
    let is_move = job.view().kind == JobKind::Move;
    let left_out = |link: &Path| {
        let why = said(english!("A link to another folder: left out"), &[]);
        Failure::not_done(into_text(link), why)
    };
    for (item, source) in sources.iter().enumerate() {
        if !job.hold_at(JobState::Planning) {
            return None;
        }
        let from = source.clone();
        let Some(name) = name_there(&from) else {
            failures.push(Failure::not_done(
                into_text(source),
                said(
                    english!("A drive itself can't be copied or moved: choose a folder in it"),
                    &[],
                ),
            ));
            continue;
        };
        let to = dest.join(name);
        let found = crate::fsx::stat(&from);
        special |= found
            .as_ref()
            .is_none_or(|e| is_special(&from, e) || e.attrs & (ELSEWHERE | ENCRYPTED) != 0);
        match found {
            // A copy is one of what the link points to. A move would take that away from there.
            Some(e) if e.dir && is_move && exact::is_link(&from) => failures.push(left_out(&from)),
            Some(e) if e.dir => {
                folders.push((from.clone(), to.clone()));
                let mut stack = vec![(from, to)];
                while let Some((dir, into)) = stack.pop() {
                    if !job.hold_at(JobState::Planning) {
                        return None;
                    }
                    match crate::fsx::read_dir(&dir) {
                        Ok(entries) => {
                            for e in entries {
                                // Tests: a file only the test of a cancel while listing makes.
                                #[cfg(test)]
                                if e.name == "glint-test-cancel-on-purpose.bin" {
                                    job.steer(|control| control.cancelled = true);
                                }
                                let (a, b) = (dir.join(&e.name), into.join(&e.name));
                                special |= e.attrs & (ELSEWHERE | ENCRYPTED) != 0;
                                if e.dir && e.attrs & 0x400 != 0 {
                                    // What it points to isn't copied here.
                                    failures.push(left_out(&a));
                                } else if e.dir {
                                    folders.push((a.clone(), b.clone()));
                                    stack.push((a, b));
                                } else if !e.name.eq_ignore_ascii_case(BESIDE_NAME) {
                                    // The marks beside the files go line by line, each with its item (marks::carry), so
                                    // those of what is there, and of what stays here, stay.
                                    steps.push(Step {
                                        from: a,
                                        to: b,
                                        size: e.size,
                                        modified: e.modified,
                                        item,
                                    });
                                }
                            }
                        }
                        Err(e) => {
                            special = true;
                            failures.push(Failure::not_done(into_text(&dir), e.to_string()));
                        }
                    }
                }
            }
            Some(e) => steps.push(Step {
                from,
                to,
                size: e.size,
                modified: e.modified,
                item,
            }),
            None => failures.push(Failure::not_done(
                into_text(source),
                said(english!("It isn't there any more"), &[]),
            )),
        }
    }
    // Once more, for what was said while the last folder was listed.
    job.hold_at(JobState::Planning).then_some(Plan {
        steps,
        folders,
        special,
    })
}

/// Renames the item at `from` to `to`, a name that is free on the same drive, and gives it the rights of the folder it is
/// in then (`rights`), as Windows' own moves do: a rename alone leaves it those of its old folder.
///
/// # Errors
///
/// When Windows can't rename it, or give it those rights. It is where it was then.
pub(crate) fn rename_into(from: &Path, to: &Path, rights: Option<&FolderRights>) -> io::Result<()> {
    // A link is left as it is: asked by its path, Windows answers for what it points at.
    let other_rights = rights.is_some_and(|rights| {
        crate::fsx::stat(from)
            .filter(|found| found.attrs & REPARSE_POINT == 0)
            .is_some_and(|found| rights.leave_as_is(from, found.dir).is_ok_and(|same| !same))
    });
    // Not MOVEFILE_COPY_ALLOWED: across drives it fails.
    move_no_replace(from, to)?;
    if other_rights
        && let Err(error) = inherit(to)
        && move_no_replace(to, from).is_ok()
    {
        return Err(windows::core::Error::from(error).into());
    }
    Ok(())
}

/// Renames each item into `dest`, at once. Gives what's left to copy (the items that can't be renamed, whose name is taken,
/// or that share it) and the items whose marks didn't come along, for the job to tell when it has ended.
pub(super) fn move_within_drive(job: &Job, sources: Vec<PathBuf>, dest: &Path) -> (Vec<PathBuf>, Vec<Uncarried>) {
    #[cfg(test)]
    if NO_RENAMES.get() {
        return (sources, Vec::new());
    }
    let (mut left, mut uncarried) = (Vec::new(), Vec::new());
    // The renamed items whose marks are still to go along.
    let mut moved: Vec<(String, String)> = Vec::new();
    // Items of one name are all copied. With one of them renamed, the others would go into it or over it, and Undo would
    // take them along to where it was.
    let mut names: HashMap<String, usize> = HashMap::with_capacity(sources.len());
    for source in &sources {
        *names.entry(key(&item_root(dest, source))).or_default() += 1;
    }
    let rights = FolderRights::of(dest).ok();
    for source in sources {
        // One by one, a folder's `.glint-marks` would be written again for every file that leaves it. But what has gone shows
        // its marks while the job is paused.
        if moved.len() == MARKS_AT_ONCE || job.is_interrupted() {
            uncarried.extend(carry(&std::mem::take(&mut moved), Transfer::Move));
        }
        if !job.hold() {
            left.push(source);
            continue;
        }
        let Some(name) = source.file_name() else {
            // A drive root: the plan reports it as the item it can't copy.
            left.push(source);
            continue;
        };
        let to = dest.join(name);
        if names.get(&key(&to)) != Some(&1) || exact::exists(&to) {
            left.push(source);
            continue;
        }
        job.say(&[Line::Rename {
            from: (&source).into(),
            to: (&to).into(),
        }]);
        if rename_into(&source, &to, rights.as_ref()).is_err() {
            // It goes to another drive, or can't have the rights of its new folder. A copy has them from the start.
            job.say(&[Line::Not { from: (&source).into() }]);
            left.push(source);
            continue;
        }
        // Undo's list and marks both take a path as text.
        let made = Made {
            from: into_text(&source),
            to: into_text(to),
        };
        moved.push((made.from.clone(), made.to.clone()));
        job.set(|v| {
            v.went.push(made.clone());
            v.made.push(made);
        });
    }
    uncarried.extend(carry(&moved, Transfer::Move));
    (left, uncarried)
}

#[cfg(test)]
thread_local! {
    /// Tests: whether a move is to copy, as between two drives.
    pub(super) static NO_RENAMES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `dest` has the room `total` bytes need; when it hasn't, the job says so.
pub(super) fn enough_room(job: &Job, sources: &[PathBuf], dest: &Path, total: u64) -> bool {
    let free = crate::archive::extract::free_space(dest);
    // Tests: a file that only the test of a full disk makes.
    #[cfg(test)]
    let free = if dest.join("glint-test-full-on-purpose.bin").exists() {
        Some(0)
    } else {
        free
    };
    if let Some(free) = free {
        // Where Windows clones blocks (ReFS, a Dev Drive) a copy within the volume takes no room: it isn't
        // refused for the room it would take, and what truly can't be made fails file by file.
        if free < total && !clones_blocks(sources, dest) {
            job.set(|v| {
                v.errors.push(Failure::not_done(
                    into_text(dest),
                    said(
                        english!("Not enough space there: it needs {need}, and has {free}"),
                        &[("need", &format_size(total)), ("free", &format_size(free))],
                    ),
                ));
            });
            return false;
        }
    }
    true
}

/// Whether every source is on `dest`'s volume and that volume clones blocks (ReFS, a Dev Drive). `CopyFileEx`
/// clones inside Windows itself there on current Windows 11 (the queue passes no flag but `COPY_FILE_COPY_SYMLINK`,
/// so nothing turns that off), and a clone shares the original's space.
pub(super) fn clones_blocks(sources: &[PathBuf], dest: &Path) -> bool {
    !sources.is_empty()
        && sources.iter().all(|s| {
            reflink_copy::check_reflink_support(s, dest)
                .is_ok_and(|support| support == reflink_copy::ReflinkSupport::Supported)
        })
}

/// Where an item goes in `dest`: its own name.
pub(super) fn item_root(dest: &Path, source: &Path) -> PathBuf {
    dest.join(name_there(source).unwrap_or_default())
}
