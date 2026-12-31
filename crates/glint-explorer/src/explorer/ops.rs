//! File operations: copy and move through Windows' file engine or the copy queue, delete, drops, copy to the other
//! pane, and the "busy" toast that slow work shows.
//!
//! The method checks first (archives, closed folders and the Recycle Bin are read-only: it
//! raises the matching notice), then spawns a task that asks the [`Source`](super::Source). Windows' file engine runs
//! on a blocking thread of core's, with its own progress and conflict dialogs; the UI thread only awaits. When it is
//! done the model offers Undo, reads the folder again and selects what arrived. Every method returns a `Task` that
//! resolves when all that is done; detach it to let it run (dropping it stops waiting, not Windows).

use super::actions_types::Request;
use super::archive::{fetching, unstage};
use super::archive_types::{Promise, Subject};
use super::change_archive::{ArchiveWhat, Ground, refused};
use super::clipboard::{link_into, put_fetched};
use super::errors::FileOpError;
use super::held::out_of_the_way;
use super::model::{Explorer, Prefs, Seen};
use super::nav::same_item;
use super::ops_types::{
    ArchiveJob, Ask, BusyEvent, Confirmation, Deleting, DropAction, Failing, FileOp, ItemResult, JobKind, MoveItem,
    OpNotice, OtherPane, Performed, PurgeAsk, RecycleAsk, Working, Yes,
};
use super::queue::Asker;
use super::recycle::has_no_way_back;
use super::tab::Selection;
use super::types::{ExplorerEvent, NavOptions, Notice, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::marks::carry::Uncarried;
use glint_core::recycle::has_no_bin;
use glint_core::shell::Mover;
use glint_model::entries::child_path;
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_model::merged;
use glint_model::paths::{Keeper, base_name, into_text, is_in_recycle_bin, is_recycle_bin, name_there};
use glint_win::shell::device::is_on_device;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Task, WeakEntity};
use std::collections::HashSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Slow work shows its toast after this long, so that quick operations finish before it appears.
const BUSY_AFTER: Duration = Duration::from_millis(500);

impl Explorer {
    /// Slow work starts. Its toast shows if it is still running half a second from now. Pair with
    /// [`Explorer::end_busy`].
    pub(super) fn begin_busy(&mut self, what: Working, cx: &mut Context<Self>) -> u64 {
        self.ops.busy_seq += 1;
        let id = self.ops.busy_seq;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY_AFTER).await;
            this.update(cx, |this, cx| this.show_busy(id, cx)).ok();
        });
        self.ops.busy.insert(
            id,
            super::ops_state::BusyWork {
                what,
                shown: false,
                _timer: Some(timer),
            },
        );
        id
    }

    fn show_busy(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(work) = self.ops.busy.get_mut(&id) {
            work.shown = true;
            cx.emit(ExplorerEvent::Busy(BusyEvent::Shown {
                id,
                what: work.what.clone(),
            }));
        }
    }

    /// The slow work ended: its toast goes, and the taskbar button once nothing else runs.
    pub(super) fn end_busy(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(work) = self.ops.busy.remove(&id) else {
            return;
        };
        cx.emit(ExplorerEvent::Busy(BusyEvent::Ended {
            id,
            was_shown: work.shown,
            idle: self.is_idle(),
        }));
    }

    /// How many slow operations (copy, move, delete…) are running. An update waits for 0 before the app closes.
    #[must_use]
    pub fn busy_count(&self) -> usize {
        self.ops.busy.len() + self.archives.running()
    }

    /// Nothing is running: no operation, and no archive work (the taskbar button is cleared once this is so).
    pub(super) fn is_idle(&self) -> bool {
        self.busy_count() == 0
    }
}

/// Runs `op` as slow work: its toast, and a copy or move into the queue where Settings say so.
/// A move to the Recycle Bin that is to be asked about is asked about first ([`may_recycle`]), and so is what a program has
/// open ([`out_of_the_way`]).
///
/// # Errors
///
/// Why the file engine failed, as [`run_op`] gives it.
pub(super) async fn run_op_busy(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    mut op: FileOp,
    what: Working,
) -> Result<bool, FileOpError> {
    if !may_recycle(this, cx, &mut op).await || !out_of_the_way(this, cx, &mut op).await {
        return Ok(false);
    }
    let id = this.update(cx, |this, cx| this.begin_busy(what, cx)).ok();
    let result = run_op(this, cx, op).await;
    if let Some(id) = id {
        this.update(cx, |this, cx| this.end_busy(id, cx)).ok();
    }
    result
}

/// Whether `op` may go on: asks first when it is a move to the Recycle Bin that is to be asked about
/// ([`Ask::Recycle`]), and Windows then doesn't. Its own question comes only where the Recycle Bin's properties turn it
/// on, and they are off in a new Windows. Where there is no bin, Windows always asks, about deleting for good.
async fn may_recycle(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, op: &mut FileOp) -> bool {
    let FileOp::Delete {
        paths,
        how: Deleting::ToRecycleBin,
        confirm: confirm @ Confirmation::Ask,
    } = op
    else {
        return true;
    };
    let Some(first) = paths.first() else {
        return true;
    };
    let (name, count) = (base_name(&into_text(first)).to_owned(), paths.len());
    let going = paths.clone();
    // Telling what a drive is can wait for the drive.
    let no_bin = cx.background_spawn(async move { going.iter().all(|path| has_no_bin(&into_text(path))) });
    if no_bin.await {
        return true;
    }
    let (yes, heard) = Yes::new();
    let question = Ask::Recycle(RecycleAsk { name, count, yes });
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(question))).ok();
    *confirm = Confirmation::Skip;
    heard.recv().await.is_ok()
}

/// Whether the copy queue copies or moves `sources` into `dest`. With one of them in `dest` already it is for Windows, which
/// names a copy "… - Copy" and leaves a move alone: the queue would ask about every name, each taken by the item itself.
/// What is on a phone, or goes to one, only Windows can reach.
pub(super) fn queues(sources: &[PathBuf], dest: &Path) -> bool {
    !is_on_device(dest)
        && !sources
            .iter()
            .any(|source| in_folder(source, dest) || is_on_device(source))
}

/// The copy or move of `op`, if the copy queue does it ([`queues`]).
fn for_queue(op: &FileOp) -> Option<(JobKind, Vec<PathBuf>, PathBuf)> {
    let (kind, sources, dest) = match op {
        FileOp::Copy { sources, dest } => (JobKind::Copy, sources, dest),
        FileOp::Move { sources, dest } => (JobKind::Move, sources, dest),
        _ => return None,
    };
    queues(sources, dest).then(|| (kind, sources.clone(), dest.clone()))
}

/// What the person is told of the items whose marks didn't come along and stay where they were, with why for the
/// first or for them all when they share it. None when every item's marks came along.
pub(super) fn marks_left(uncarried: &[Uncarried]) -> Option<String> {
    let first = uncarried.first()?;
    let (name, why) = (base_name(&first.source), first.why.to_string());
    let said = if uncarried.len() == 1 {
        crate::t!("The marks of “{name}” didn't come along: {why}", name = name, why = why)
    } else if uncarried.iter().all(|left| left.why == first.why) {
        plural_sentence(
            uncarried.len(),
            "The marks of {n} item didn't come along: {why}",
            "The marks of {n} items didn't come along: {why}",
            &[("why", &why)],
        )
        .into()
    } else {
        plural_sentence(
            uncarried.len(),
            "The marks of {n} item didn't come along. The first is “{name}”: {why}",
            "The marks of {n} items didn't come along. The first is “{name}”: {why}",
            &[("name", name), ("why", &why)],
        )
        .into()
    };
    Some(said.to_string())
}

/// A copy or move goes to the copy queue where Settings say copies do, or where it is too big to be done in a moment and
/// Glint is to copy (it says what it did when it is done), if the queue does it ([`for_queue`]) and takes it; anything
/// else goes through Windows' file engine, then Undo is offered
/// for what it did. So what the queue won't take is done as if Settings didn't send copies to it, with Windows' own
/// dialogs: a folder that needs an administrator's rights gets Windows' prompt for them. Resolves `false` when the
/// person cancelled in one of Windows' dialogs (what was done by then can still be undone).
///
/// A copy that fails partway still offers Undo for what it copied, then gives its error.
///
/// # Errors
///
/// Why Windows' file engine failed.
pub(super) async fn run_op(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, op: FileOp) -> Result<bool, FileOpError> {
    let Ok((source, prefs)) = this.update(cx, |this, cx| (this.source.clone(), Prefs::read(cx))) else {
        return Ok(false);
    };
    if let Some((kind, sources, dest)) = for_queue(&op)
        // What came out of an archive goes once this returns, and the queue would still be at it.
        && !sources.iter().any(|path| source.is_staged(path))
    {
        let asker = if prefs.copy_queue {
            Some(Asker::User)
        } else if prefs.mover == Mover::Glint && source.queue_wants(kind, sources.clone(), dest.clone()).await {
            Some(Asker::App)
        } else {
            None
        };
        if let Some(asker) = asker
            && super::queue::queue_take(this, cx, kind, sources, dest, asker)
                .await
                .is_ok()
        {
            return Ok(true);
        }
    }
    let performed = match source.file_op(op.clone(), prefs.mover).await {
        Ok(performed) => performed,
        Err(error) => {
            // What was copied before the failure is still said, and can be undone.
            let performed = done_before(&error);
            this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
            return Err(error);
        }
    };
    let completed = performed.completed;
    this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
    Ok(completed)
}

/// What a file operation did before it stopped partway, as far as its error says so: shown and undone as what a
/// cancelled one did.
pub(super) fn done_before(error: &FileOpError) -> Performed {
    let done = match error {
        FileOpError::Shell(glint_core::shell::Error::Incomplete { done, .. }) => done.as_slice(),
        _ => &[],
    };
    Performed {
        completed: false,
        items: done
            .iter()
            .map(|item| ItemResult {
                from: item.from.clone(),
                to: item.to.clone(),
            })
            .collect(),
        uncarried: Vec::new(),
    }
}

/// Whether nothing takes back what `op` did to the items `went`, each from where to where: a phone has no Recycle Bin for a
/// copy, and what is moved from it or to it is a copy there, with the original gone.
fn is_final(op: &FileOp, went: &[(&Path, &Path)]) -> bool {
    match op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => went.iter().any(|(_, to)| is_on_device(to)),
        FileOp::Move { .. } => went.iter().any(|(from, to)| is_on_device(from) || is_on_device(to)),
        _ => false,
    }
}

/// What takes back what `op` did, for doing again what Ctrl+Z took back. `None` where it did nothing, or something for
/// good.
pub(super) fn way_back(op: &FileOp, performed: &Performed) -> Option<UndoAction> {
    let done: Vec<(&Path, &Path)> = performed
        .items
        .iter()
        .filter_map(|item| item.to.as_deref().map(|to| (item.from.as_path(), to)))
        .collect();
    let &(first_from, first_to) = done.first()?;
    if is_final(op, &done) {
        return None;
    }
    let arrived = || done.iter().map(|(_, to)| to.to_path_buf()).collect();
    let back = || {
        done.iter()
            .filter_map(|(from, to)| MoveItem::back(from, to.to_path_buf()))
            .collect()
    };
    Some(match op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => UndoAction::Recycle(arrived()),
        FileOp::Move { .. } | FileOp::MoveBack { .. } => UndoAction::MoveBack(back_again(&done)),
        FileOp::Rename { .. } => UndoAction::Rename {
            path: first_to.to_path_buf(),
            name: first_from.file_name()?.to_os_string(),
        },
        FileOp::Delete { .. } => UndoAction::Restore(back()),
        FileOp::Restore { items, .. } => restored(items, &done).1,
        FileOp::Purge { .. } => return None,
    })
}

/// How `done` goes back after a move, the last one first: what came into a folder after that had moved leaves it before the
/// folder goes back.
fn back_again(done: &[(&Path, &Path)]) -> Vec<MoveItem> {
    done.iter()
        .rev()
        .filter_map(|(from, to)| MoveItem::back(from, to.to_path_buf()))
        .collect()
}

/// How many of `sources` the items that were at `gone` are from. A folder that went into one of its name is told of by what
/// was in it, and is one item all the same.
pub(super) fn items_of<'a>(sources: &[impl AsRef<Path>], gone: impl Iterator<Item = &'a Path>) -> usize {
    let mut left: HashSet<&Path> = sources.iter().map(AsRef::as_ref).collect();
    let mut found = 0;
    for path in gone {
        let whole = path.ancestors().find(|above| left.contains(above));
        if whole.is_some_and(|whole| left.remove(whole)) {
            found += 1;
        }
    }
    found.max(1)
}

/// How many of the items `asked` a restore brought back, how many others of `done` had the name of one and went to the
/// Recycle Bin for it, and what takes back both.
fn restored(asked: &[MoveItem], done: &[(&Path, &Path)]) -> ((usize, usize), UndoAction) {
    let asked: HashSet<&Path> = asked.iter().map(|item| item.path.as_path()).collect();
    let (mut restored, mut replaced) = (Vec::new(), Vec::new());
    // A folder that went into one of its name is told of by what was in it, each as the folder.
    let mut came = HashSet::new();
    for &(from, to) in done {
        if asked.contains(from) {
            came.insert(from);
            restored.push(to.to_path_buf());
        } else {
            replaced.extend(MoveItem::back(from, to.to_path_buf()));
        }
    }
    let counts = (came.len(), replaced.len());
    let action = match counts {
        // It ended before anything came back.
        (0, _) => UndoAction::Restore(replaced),
        (_, 0) => UndoAction::Recycle(restored),
        _ => UndoAction::Sequence(vec![UndoAction::Restore(replaced), UndoAction::Recycle(restored)]),
    };
    (counts, action)
}

impl Explorer {
    /// Runs a copy, move, rename, delete, restore, purge or Sync through Windows' file engine (Settings can send copies
    /// and moves through the copy queue; Undo is offered for what was done). Resolves `Ok(false)` if the person
    /// cancelled in one of Windows' dialogs. No toast of its own: the operations below wrap it in one.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn file_op(op: FileOp, cx: &mut Context<Self>) -> Task<Result<bool, FileOpError>> {
        cx.spawn(async move |this, cx| run_op(&this, cx, op).await)
    }

    /// What was done is remembered for Undo and said with an Undo button, and what is in the Recycle Bin may have
    /// changed.
    pub(super) fn after_file_op(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let done: Vec<(&Path, &Path)> = performed
            .items
            .iter()
            .filter_map(|item| item.to.as_deref().map(|to| (item.from.as_path(), to)))
            .collect();
        let count = match op {
            FileOp::Copy { sources, .. } | FileOp::Move { sources, .. } => {
                items_of(sources, done.iter().map(|&(from, _)| from))
            }
            _ => done.len(),
        };
        if let Some(&(first_from, first_to)) = done.first() {
            let stays = is_final(op, &done);
            // Taking back a copy recycles it rather than deleting it for good.
            let recycle = || UndoAction::Recycle(done.iter().map(|(_, to)| to.to_path_buf()).collect());
            let back = || -> Vec<MoveItem> {
                done.iter()
                    .filter_map(|(from, to)| MoveItem::back(from, to.to_path_buf()))
                    .collect()
            };
            match op {
                FileOp::Copy { dest, .. } => {
                    let undo = (!stays).then(|| self.remember_undo(UndoWhat::Copy(count), recycle(), cx));
                    cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                        count,
                        dest: dest.clone(),
                        undo,
                    }));
                }
                // Sync's copies land in subfolders, out of sight: it says so.
                FileOp::CopyInto { .. } => {
                    let undo = self.remember_undo(UndoWhat::Sync(count), recycle(), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Synced { count, undo }));
                }
                FileOp::Move { dest, .. } => {
                    let back = || UndoAction::MoveBack(back_again(&done));
                    let undo = (!stays).then(|| self.remember_undo(UndoWhat::Move(count), back(), cx));
                    if stays {
                        self.take_along(&done.iter().copied().collect(), cx);
                    }
                    cx.emit(ExplorerEvent::Operation(OpNotice::Moved {
                        count,
                        dest: dest.clone(),
                        undo,
                    }));
                }
                FileOp::Rename { .. } => {
                    let undo = self.remember_undo(
                        UndoWhat::Rename(base_name(&into_text(first_to)).to_owned()),
                        UndoAction::Rename {
                            path: first_to.to_path_buf(),
                            name: first_from.file_name().unwrap_or_default().to_os_string(),
                        },
                        cx,
                    );
                    cx.emit(ExplorerEvent::Operation(OpNotice::Renamed {
                        to: first_to.to_path_buf(),
                        undo,
                    }));
                }
                FileOp::Delete { .. } => {
                    let undo = self.remember_undo(UndoWhat::Delete(count), UndoAction::Restore(back()), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count, undo }));
                }
                FileOp::Restore { items, .. } => self.remember_restored(items, &done, cx),
                // Undo's own steps and delete-for-good have nothing to take back.
                FileOp::MoveBack { .. } | FileOp::Purge { .. } => {}
            }
        }
        self.follow(op, performed, cx);
        // What's in the Recycle Bin changed.
        if matches!(
            op,
            FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. }
        ) {
            self.reload_recycle_bins(cx);
        }
        if let Some(said) = marks_left(&performed.uncarried) {
            cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
        }
    }

    /// [`Explorer::after_file_op`] for a restore of the items `asked`. The others of `done` had the name of one, and
    /// went to the Recycle Bin for it: the same Ctrl+Z brings them back.
    fn remember_restored(&mut self, asked: &[MoveItem], done: &[(&Path, &Path)], cx: &mut Context<Self>) {
        let ((count, gone), action) = restored(asked, done);
        if count == 0 {
            let undo = self.remember_undo(UndoWhat::Delete(gone), action, cx);
            cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count: gone, undo }));
            return;
        }
        // Taken back, they would be deleted for good there.
        let stay = asked.iter().any(|item| has_no_way_back(&item.path, &item.folder));
        let undo = (!stay).then(|| self.remember_undo(UndoWhat::Restore(count), action, cx));
        cx.emit(ExplorerEvent::Operation(OpNotice::Restored { count, undo }));
    }

    /// Opens `folder` again in `tab` without a trip through history or a loading state, selecting `select` (after an
    /// operation).
    pub(super) fn show_in(
        &mut self,
        tab: TabId,
        folder: Location,
        select: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.navigate_task(
            folder,
            NavOptions {
                select,
                no_history: true,
                quiet: true,
                tab: Some(tab),
                ..Default::default()
            },
            cx,
        )
    }

    /// Whether `tab` shows the folder `dest` itself, not a search in it.
    pub(super) fn shows(&self, tab: TabId, dest: &Path) -> bool {
        self.tabs
            .get(&tab)
            .is_some_and(|t| t.find.is_none() && is_shown_in(dest, Path::new(&t.location.os_text())))
    }

    /// [`Explorer::show_in`] for `dest` when `tab` shows it ([`Explorer::shows`]); `None` when it doesn't.
    pub(super) fn show_again(
        &mut self,
        tab: TabId,
        dest: &Path,
        select: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        // A library shows what is in its folders, and stays where it is.
        let own = self.tabs.get(&tab).map(|tab| tab.location.clone());
        let own = own.filter(|own| matches!(own, Location::Disk(file) if merged::is(file)));
        self.shows(tab, dest).then(|| {
            let shown = own.unwrap_or_else(|| Location::from_path(dest));
            self.show_in(tab, shown, Some(select), cx)
        })
    }

    /// The folder open in the other pane, when there is one to copy or move into: an archive isn't one, nor a
    /// folder Windows keeps closed, nor a server's list of shares or a phone's of its storages, nor the Recycle Bin.
    #[must_use]
    pub fn other_pane_folder(&self) -> Option<(TabId, PathBuf)> {
        let other = self.other_pane(self.active_pane)?;
        let tab = self.pane_tab(other)?;
        let can_take = tab.ready && tab.shows_a_folder() && tab.archive().is_none() && !tab.is_closed();
        can_take.then(|| (tab.id, merged::target(&tab.location.to_path_buf())))
    }

    /// The folder open in the other pane, when it is in an archive that takes copies: the archive, and the folder.
    #[must_use]
    pub fn other_pane_archive(&self) -> Option<(PathBuf, PathBuf)> {
        let tab = self.pane_tab(self.other_pane(self.active_pane)?)?;
        let archive = tab.archive().filter(|archive| archive.changeable())?;
        let can_take = tab.ready && tab.find.is_none();
        can_take.then(|| (archive.outer.clone(), tab.location.to_path_buf()))
    }

    /// [`Explorer::copy_to_other_pane`] into an archive, which takes copies only.
    fn copy_into_other_archive(
        &mut self,
        kind: JobKind,
        paths: Vec<PathBuf>,
        (archive, dest): (PathBuf, PathBuf),
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab = self.active_tab_id();
        if kind == JobKind::Move {
            cx.emit(ExplorerEvent::Notice(Notice::NotInArchive));
            return Task::ready(());
        }
        if self.recycle_bin_of(Some(tab)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if paths.is_empty() {
            return Task::ready(());
        }
        if self.archive_of(Some(tab)).is_some() {
            cx.emit(ExplorerEvent::FromArchive(ArchiveJob::PutInto {
                // Paths inside an archive are text.
                paths: paths.iter().map(into_text).collect(),
                archive,
                dest,
            }));
            return Task::ready(());
        }
        let putting = self.put_into(archive, dest, paths, cx);
        cx.spawn(async move |_, _| {
            putting.await;
        })
    }

    /// Dual-pane view: copies (or moves) items (the selection by default) to the folder open in the other pane, through
    /// Windows' file engine. Items in an archive are extracted first ([`ArchiveJob::CopyTo`]).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_to_other_pane(
        &mut self,
        kind: JobKind,
        paths: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab_id = self.active_tab_id();
        let paths = paths.unwrap_or_else(|| {
            // Only what is shown of the selection.
            self.tabs
                .get(&tab_id)
                .map(super::Tab::selected_paths)
                .unwrap_or_default()
        });
        if let Some(other) = self.other_pane_archive() {
            return self.copy_into_other_archive(kind, paths, other, cx);
        }
        let Some((target_tab, target)) = self.other_pane_folder() else {
            let other = self.other_pane(self.active_pane).and_then(|other| self.pane_tab(other));
            let why = match other {
                Some(other) if other.archive().is_some() => OtherPane::ReadOnly,
                Some(other) if other.is_closed() => OtherPane::Closed,
                Some(other) if other.find.is_none() && Self::kept_notice(other.keeper(), cx) => {
                    return Task::ready(());
                }
                _ => OtherPane::NoFolder,
            };
            cx.emit(ExplorerEvent::Operation(OpNotice::OtherPane(why)));
            return Task::ready(());
        };
        if kind == JobKind::Move && self.closed_of(Some(tab_id)) {
            self.closed_notice(Some(tab_id), cx);
            return Task::ready(());
        }
        if kind == JobKind::Move && Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        if self.recycle_bin_of(Some(tab_id)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if self.archive_of(Some(tab_id)).is_some() {
            if kind == JobKind::Move {
                Self::read_only_notice(cx);
            } else if !paths.is_empty() {
                cx.emit(ExplorerEvent::FromArchive(ArchiveJob::CopyTo {
                    // Paths inside an archive are text.
                    paths: paths.iter().map(into_text).collect(),
                    target_tab,
                    target,
                }));
            }
            return Task::ready(());
        }
        let dest = target.as_path();
        let sources: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| !in_folder(p, dest) && !same_item(p, dest))
            .collect();
        if sources.is_empty() {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind,
                sources,
                target_tab,
                target,
            };
            copy_into(&this, cx, job).await;
        })
    }

    /// Copies what is selected beside itself, with the names Windows gives copies ("notes - Copy.txt"), and selects the
    /// copies. Where the items are in several folders, as in a tree, each copy is beside its own, with a step of Undo for
    /// each folder. A place whose files can't be changed says so instead.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn duplicate(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        if self.recycle_bin_of(Some(tab)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if self.archive_of(Some(tab)).is_some() {
            self.not_in_archive_notice(tab, cx);
            return Task::ready(());
        }
        if self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return Task::ready(());
        }
        let paths = self.tabs.get(&tab).map(super::Tab::selected_paths).unwrap_or_default();
        if Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        // In a search a folder can be selected together with something in it, which its copy has already.
        let all: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let is_in_another = |path: &Path| path.ancestors().skip(1).any(|above| all.contains(above));
        let outermost: Vec<PathBuf> = paths.iter().filter(|path| !is_in_another(path)).cloned().collect();
        let mut folders: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for path in outermost {
            // A drive has nothing beside it.
            let Some(folder) = path.parent().map(Path::to_path_buf) else {
                continue;
            };
            match folders.iter_mut().find(|(there, _)| same_item(there, &folder)) {
                Some((_, items)) => items.push(path),
                None => folders.push((folder, vec![path])),
            }
        }
        let seen = self.seen(tab);
        cx.spawn(async move |this, cx| {
            let mut copies = Vec::new();
            for (folder, sources) in folders {
                let count = sources.len();
                let before = this.update(cx, |this, _| this.next_undo().map(|(id, _)| id));
                let (op, working) = copy_or_move(JobKind::Copy, sources, folder.clone());
                let outcome = run_op_busy(&this, cx, op, working).await;
                // Windows names the copies, and the step that takes them back knows how.
                let made = this.update(cx, |this, cx| {
                    let last = this.ops.undo.last();
                    let step = last.filter(|step| before.is_ok_and(|before| before != Some(step.id)))?;
                    let UndoAction::Recycle(made) = &step.action else {
                        return None;
                    };
                    let (made, undo) = (made.clone(), step.id);
                    // They are no results of a search, which would show nothing of them.
                    if this.tabs.get(&tab).is_some_and(|tab| tab.find.is_some()) {
                        cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                            count: made.len(),
                            dest: folder,
                            undo: Some(undo),
                        }));
                    }
                    Some(made)
                });
                copies.extend(made.ok().flatten().unwrap_or_default());
                match outcome {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(error) => {
                        let kind = JobKind::Copy;
                        notify_failed(&this, cx, Failing::CopyOrMove { kind, count }, error);
                        break;
                    }
                }
            }
            if copies.is_empty() {
                return;
            }
            let reading = this.update(cx, |this, cx| {
                // In a search the selection stays.
                let shown = this.tabs.get(&tab).filter(|tab| tab.find.is_none());
                match shown.map(|tab| tab.location.clone()) {
                    Some(folder) if this.still_shows(tab, seen) => this.show_in(tab, folder, Some(copies), cx),
                    _ => Task::ready(false),
                }
            });
            if let Ok(reading) = reading {
                reading.await;
            }
        })
    }

    /// Copies files already extracted from an archive into `target` (the other pane's folder), and shows them there:
    /// the second half of [`ArchiveJob::CopyTo`]. [`Explorer::run_archive_job`] removes the staged copies afterwards.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_staged(
        &mut self,
        staged: Vec<PathBuf>,
        target_tab: TabId,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if staged.is_empty() {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind: JobKind::Copy,
                sources: staged,
                target_tab,
                target,
            };
            copy_into(&this, cx, job).await;
        })
    }

    /// Files dropped on a folder (from File Explorer, the desktop, another pane or tab): copied, moved or linked, as
    /// `action` says (and the drag's picture said), links made as [`Explorer::paste_as_links`] makes them. On the
    /// Recycle Bin they are recycled, whatever `action` is. Which folder is under the pointer, and the drag's
    /// picture, are the drag and drop part's.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn drop_files(paths: Vec<PathBuf>, dest: &Path, action: DropAction, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.to_path_buf();
        if action == DropAction::Fetch {
            return Self::fetch_dropped(dest, cx);
        }
        if paths.iter().any(|path| is_in_recycle_bin(path)) {
            if is_bin(&dest) {
                return Task::ready(());
            }
            // They can only be restored: a copy or a link would have the name that Windows keeps them under.
            if action != DropAction::Move {
                Self::recycled_notice(cx);
                return Task::ready(());
            }
            return cx.spawn(async move |this, cx| {
                if let Ok(restoring) = this.update(cx, |this, cx| this.restore_into(paths, &dest, cx)) {
                    restoring.await;
                }
            });
        }
        // The storages of a phone stay, whoever drags them where.
        if (is_bin(&dest) || action == DropAction::Move) && Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        if is_bin(&dest) {
            let count = paths.len();
            let confirm = recycle_confirmation(cx);
            return cx.spawn(async move |this, cx| {
                let op = FileOp::Delete {
                    paths,
                    how: Deleting::ToRecycleBin,
                    confirm,
                };
                if let Err(error) = run_op_busy(&this, cx, op, Working::Deleting(count)).await
                    && let Err(error) = ask_too_big(&this, cx, error, None, None)
                {
                    notify_failed(&this, cx, Failing::DeleteItems { count }, error);
                }
            });
        }
        let sources: Vec<PathBuf> = paths.into_iter().filter(|path| droppable(path, &dest)).collect();
        if sources.is_empty() {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            let dropping = this.update(cx, |this, cx| match this.ground(&dest) {
                Ground::Disk => Self::drop_on_disk(sources, &dest, action, cx),
                // Whatever the drag wanted: the originals stay.
                Ground::Inside(archive) => {
                    let putting = this.put_into(archive, dest, sources, cx);
                    cx.spawn(async move |_, _| {
                        putting.await;
                    })
                }
                ground @ Ground::ReadOnly => {
                    refused(&ground, cx);
                    Task::ready(())
                }
            });
            if let Ok(dropping) = dropping {
                dropping.await;
            }
        })
    }

    /// [`Explorer::drop_files`] for a folder on disk.
    fn drop_on_disk(sources: Vec<PathBuf>, dest: &Path, action: DropAction, cx: &mut Context<Self>) -> Task<()> {
        // Into a library is into one of its folders.
        let dest = merged::target(dest);
        let kind = match action {
            DropAction::Copy | DropAction::Fetch => JobKind::Copy,
            DropAction::Move => JobKind::Move,
            DropAction::Link => return Self::link_dropped(sources, dest, cx),
        };
        let count = sources.len();
        cx.spawn(async move |this, cx| {
            let select: Vec<PathBuf> = sources
                .iter()
                .map(|path| child_path(&dest, name_there(path).unwrap_or_default()))
                .collect();
            let (op, working) = copy_or_move(kind, sources, dest.clone());
            match run_op_busy(&this, cx, op, working).await {
                Ok(false) => {}
                Ok(true) => {
                    let shown = this
                        .update(cx, |this, cx| {
                            let shown = this
                                .showing(&dest)
                                .and_then(|tab| this.show_again(tab, &dest, select, cx));
                            // A move said so already, with Undo.
                            if shown.is_none() && kind == JobKind::Copy {
                                cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                                    count,
                                    dest: dest.clone(),
                                    undo: None,
                                }));
                            }
                            shown
                        })
                        .ok()
                        .flatten();
                    if let Some(navigation) = shown {
                        navigation.await;
                    }
                }
                Err(error) => notify_failed(&this, cx, Failing::CopyOrMove { kind, count }, error),
            }
        })
    }

    /// [`Explorer::drop_files`] with Alt or Ctrl+Shift: `sources` linked into `dest`, the links selected where a
    /// tab on screen shows it.
    fn link_dropped(sources: Vec<PathBuf>, dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let links = link_into(&this, cx, sources, &dest, |count| Failing::LinkItems { count }).await;
            if links.is_empty() {
                return;
            }
            let shown = this
                .update(cx, |this, cx| {
                    this.showing(&dest)
                        .and_then(|tab| this.show_again(tab, &dest, links, cx))
                })
                .ok()
                .flatten();
            if let Some(navigation) = shown {
                navigation.await;
            }
        })
    }

    /// [`Explorer::drop_files`] with files that have no path yet. They are written into a folder of Glint's own, and copied
    /// into `dest` from there like any others.
    fn fetch_dropped(dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let ground = this.update(cx, |this, cx| {
                let ground = this.ground(&dest);
                let refuses = ground == Ground::ReadOnly;
                if refuses || is_bin(&dest) {
                    this.source.forget_dropped();
                }
                if refuses {
                    refused(&ground, cx);
                }
                ground
            });
            match ground {
                Ok(Ground::Disk) if !is_bin(&dest) => {}
                Ok(Ground::Inside(archive)) => return put_fetched(&this, cx, Promise::Dropped, archive, dest).await,
                _ => return,
            }
            let Ok(staged) = fetching(&this, cx, Promise::Dropped).await else {
                return;
            };
            // The staged copies are named as text.
            let paths = staged.paths.iter().map(PathBuf::from).collect();
            let copying = this.update(cx, |this, cx| {
                let copying = Self::drop_files(paths, &dest, DropAction::Copy, cx);
                (this.source.clone(), copying)
            });
            if let Ok((source, copying)) = copying {
                copying.await;
                unstage(&*source, &staged.folder).await;
            }
        })
    }

    /// The tab on screen that shows the folder `dest` itself, where what a drop made there can be selected.
    pub(super) fn showing(&self, dest: &Path) -> Option<TabId> {
        self.visible_tabs()
            .into_iter()
            .find(|&id| self.tabs.get(&id).is_some_and(|t| !t.is_this_pc()) && self.shows(id, dest))
    }

    /// Moves to the Recycle Bin or deletes for good, as `how` says, then selects `next` like Explorer does. Windows
    /// asks first where Settings say so, and an item too big for the Recycle Bin is asked about ([`Ask::TooBig`]).
    /// Read-only places say so instead.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn delete_paths(
        &mut self,
        paths: Vec<PathBuf>,
        how: Deleting,
        next: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if paths.is_empty() {
            return Task::ready(());
        }
        let tab = self.active_tab_id();
        if let Some(archive) = self.archive_of(Some(tab)) {
            if archive.changeable() {
                // No Recycle Bin takes them and no undo brings them back, so this always asks.
                let what = Subject::of(&paths.iter().map(into_text).collect::<Vec<_>>());
                let edit = self.archive_edit(archive.outer.clone(), ArchiveWhat::Delete { paths, next }, tab);
                cx.emit(ExplorerEvent::Request(Request::DeleteInArchive { edit, what }));
            } else {
                Self::read_only_notice(cx);
            }
            return Task::ready(());
        }
        if self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return Task::ready(());
        }
        if Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        let count = paths.len();
        let op = FileOp::Delete {
            paths,
            how,
            confirm: recycle_confirmation(cx),
        };
        self.delete_shown(tab, count, op, next, cx)
    }

    /// Deletes `count` items, which `tab` shows, with `op`, then selects `next` like Explorer does.
    pub(super) fn delete_shown(
        &mut self,
        tab: TabId,
        count: usize,
        op: FileOp,
        next: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        // What the tab shows now: a completion that lands after the person moved on isn't shown there.
        let seen = self.seen(tab);
        cx.spawn(async move |this, cx| {
            let done = run_op_busy(&this, cx, op, Working::Deleting(count)).await;
            match done {
                Ok(true) => {
                    let reading = this.update(cx, |this, cx| this.after_delete(tab, seen, next.as_deref(), cx));
                    if let Ok(Some(reading)) = reading {
                        reading.await;
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    if let Err(error) = ask_too_big(&this, cx, error, Some(tab), next) {
                        notify_failed(&this, cx, Failing::Delete, error);
                    }
                }
            }
        })
    }

    /// All of it went, and [`Explorer::follow`] has taken it out of the lists: `next` is selected, unless the person
    /// picked another item meanwhile, and the folder is read again. A search's results aren't.
    fn after_delete(
        &mut self,
        tab: TabId,
        seen: Option<Seen>,
        next: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        // The person went to another folder (or is on the way to one) while Windows deleted.
        if !self.still_shows(tab, seen) {
            return None;
        }
        let t = self.tabs.get(&tab)?;
        let searched = t.find.is_some();
        // One that the filter hides may be selected still, and the next command would work on it.
        if let Some(next) = next.filter(|_| t.selected_paths().is_empty()) {
            self.apply_selection(tab, Selection::only(next), cx);
        }
        (!searched).then(|| self.reload(Some(tab), cx))
    }

    /// Replaces a search's results and selects `select` in them.
    pub(super) fn set_find_entries(
        &mut self,
        tab: TabId,
        entries: Vec<glint_model::entries::FileEntry>,
        select: &[&Path],
        cx: &mut Context<Self>,
    ) {
        self.update_tab(tab, |t| {
            if let Some(find) = &mut t.find {
                find.entries = entries.into();
            }
            let first = select.first().map(|path| path.to_path_buf());
            t.selection = Selection {
                paths: std::sync::Arc::new(select.iter().copied().collect()),
                anchor: first.clone(),
                focus: first,
            };
        });
        self.rebuild_rows(tab, cx);
        cx.emit(ExplorerEvent::SelectionChanged(tab));
        self.tab_changed(tab, cx);
    }
}

/// What [`copy_into`] does.
pub(super) struct CopyInto {
    /// Copy or move.
    pub(super) kind: JobKind,
    pub(super) sources: Vec<PathBuf>,
    /// The tab that shows `target`.
    pub(super) target_tab: TabId,
    pub(super) target: PathBuf,
}

/// Copies or moves the items of `job` into its target, shown in its target tab. Whether it is done. The common half of
/// [`Explorer::copy_to_other_pane`], [`Explorer::copy_staged`] and [`Explorer::basket_to_here`].
pub(super) async fn copy_into(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, job: CopyInto) -> bool {
    let CopyInto {
        kind,
        sources,
        target_tab,
        target,
    } = job;
    let count = sources.len();
    let select: Vec<PathBuf> = sources
        .iter()
        .filter_map(|path| name_there(path))
        .map(|name| child_path(&target, name))
        .collect();
    let (op, working) = copy_or_move(kind, sources, target.clone());
    match run_op_busy(this, cx, op, working).await {
        Ok(false) => false,
        Ok(true) => {
            let navigation = this
                .update(cx, |this, cx| {
                    this.show_in(target_tab, Location::from_path(target), Some(select), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                navigation.await;
            }
            true
        }
        Err(error) => {
            notify_failed(this, cx, Failing::CopyOrMove { kind, count }, error);
            false
        }
    }
}

/// Whether it is asked about before items go to the Recycle Bin, as Settings say.
fn recycle_confirmation(cx: &App) -> Confirmation {
    if Prefs::one(cx, |s| s.file_ops.confirm_delete) {
        Confirmation::Ask
    } else {
        Confirmation::Skip
    }
}

/// The operation that copies or moves `sources` into `dest`, and the busy notice that says so.
fn copy_or_move(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> (FileOp, Working) {
    let count = sources.len();
    match kind {
        JobKind::Copy => (FileOp::Copy { sources, dest }, Working::Copying(count)),
        JobKind::Move => (FileOp::Move { sources, dest }, Working::Moving(count)),
    }
}

/// Whether a drop on the folder `dest` would do something with `path`: it isn't in `dest` already, it is neither
/// `dest` nor a folder above it, and `dest` is no list that somebody else keeps ([`Keeper`]).
#[must_use]
pub fn droppable(path: &Path, dest: &Path) -> bool {
    let there_already = is_bin(dest) && is_in_recycle_bin(path);
    !there_already
        && listed_by(dest).is_none()
        && !in_folder(path, dest)
        && !merged::target(dest).ancestors().any(|above| same_item(above, path))
}

/// The keeper of one of `paths`, who alone renames, moves and deletes it.
pub(super) fn keeper_of(paths: &[impl AsRef<Path>]) -> Option<Keeper<'_>> {
    paths
        .iter()
        .find_map(|path| path.as_ref().to_str().and_then(Keeper::of_item))
}

/// The keeper whose list `folder` is (`\\nas`), who alone adds to it.
pub(super) fn listed_by(folder: &Path) -> Option<Keeper<'_>> {
    folder.to_str().and_then(Keeper::of_list)
}

/// Whether `dest` is the Recycle Bin, which takes every drop as a move. Glint's places are named by text.
pub fn is_bin(dest: &Path) -> bool {
    dest.to_str().is_some_and(is_recycle_bin)
}

/// Whether `path` is an item right in `folder`, or in one of the folders that a library shows as one.
fn in_folder(path: &Path, folder: &Path) -> bool {
    path.parent().is_some_and(|parent| is_shown_in(parent, folder))
}

/// Whether what is in `folder` is what `shown` lists: it is that folder, or a library with it.
fn is_shown_in(folder: &Path, shown: &Path) -> bool {
    same_item(folder, shown)
        || merged::known(shown).is_some_and(|all| all.folders.iter().any(|one| same_item(one, folder)))
}

/// Asks whether the items that were too big for the Recycle Bin go for good ([`Ask::TooBig`]), when that is why an
/// operation failed. Yes deletes them and selects `next` in `tab`, or in the active one.
///
/// # Errors
///
/// `error` itself, when it failed for another reason.
pub(super) fn ask_too_big(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    error: FileOpError,
    tab: Option<TabId>,
    next: Option<PathBuf>,
) -> Result<(), FileOpError> {
    let FileOpError::Shell(why) = &error else {
        return Err(error);
    };
    let Some(paths) = why.too_big().map(<[PathBuf]>::to_vec) else {
        return Err(error);
    };
    this.update(cx, |this, cx| {
        cx.emit(ExplorerEvent::Ask(Ask::TooBig(PurgeAsk {
            tab: tab.unwrap_or_else(|| this.active_tab_id()),
            names: paths
                .iter()
                .map(|path| base_name(&into_text(path)).to_owned())
                .collect(),
            paths,
            next,
        })));
    })
    .ok();
    Ok(())
}

/// Asks what to do with the items whose names are taken where they go back to ([`Ask::Taken`]), when that is why an
/// operation failed.
///
/// # Errors
///
/// `error` itself, when it failed for another reason.
pub(super) fn ask_taken(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, error: FileOpError) -> Result<(), FileOpError> {
    let FileOpError::Shell(why) = &error else {
        return Err(error);
    };
    let Some(taken) = why.taken() else {
        return Err(error);
    };
    let items = taken
        .iter()
        .map(|item| MoveItem {
            path: item.path.clone(),
            folder: item.folder.clone(),
            name: item.name.clone(),
        })
        .collect();
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(Ask::Taken(items))))
        .ok();
    Ok(())
}

/// Says an operation failed, and why in `error`'s words.
pub(super) fn notify_failed(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, what: Failing, error: impl Display) {
    let message = error.to_string();
    this.update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Operation(OpNotice::Failed { what, message }));
    })
    .ok();
}
