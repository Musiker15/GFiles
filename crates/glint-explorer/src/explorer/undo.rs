//! Undo (Ctrl+Z): the last file operations, newest last, each with what takes it back.
//!
//! An operation that Ctrl+Z can take back (a copy, move, rename, deletion, new item, paste, Restore, a finished
//! copy-queue job) calls [`Explorer::remember_undo`] with what takes it back and says so with an
//! [`OpNotice`] that carries the step's [`UndoId`]: its Undo button calls [`Explorer::undo`] with it.

use super::errors::UndoError;
use super::model::{Explorer, Prefs, mover};
use super::ops::{ask_taken, ask_too_big, done_before, way_back};
use super::ops_state::{UNDO_MOST, UndoStep};
use super::ops_types::{OpNotice, Working};
use super::tags::{self, TagsChanged};
use super::types::ExplorerEvent;
use super::undo_types::{BatchPair, UndoAction, UndoFut, UndoId, UndoRun, UndoRunner, UndoWhat};
use crate::state;
use glint_core::batch_rename::RenamePair;
use glint_core::host;
use glint_core::marks::apply::TakenBack;
use glint_core::thumbs::folder_icon;
use glint_model::marks::{Label, Marks};
use glint_model::paths::base_name;
use gpui_kit::{App, Context, Global, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// glint-core, running the steps that are not Windows' file engine.
struct CoreRunner;

impl UndoRunner for CoreRunner {
    fn rename_batch(&self, pairs: Vec<BatchPair>) -> UndoFut<Result<(), UndoError>> {
        let pairs = pairs
            .into_iter()
            .map(|pair| RenamePair {
                from: pair.from,
                to: pair.to,
            })
            .collect();
        let call = host::async_runtime::spawn(glint_core::batch_rename::batch_rename(pairs));
        Box::pin(async move {
            call.await??;
            Ok(())
        })
    }

    fn remove_links(&self, paths: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>> {
        let call = host::async_runtime::spawn(glint_core::links::undo_links(paths));
        Box::pin(async move { Ok(call.await??) })
    }

    fn read_marks(&self, paths: Vec<String>) -> UndoFut<Result<Vec<Marks>, UndoError>> {
        let call = host::async_runtime::spawn(glint_core::marks::marks_read(paths));
        Box::pin(async move { Ok(call.await??) })
    }

    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<(), UndoError>> {
        let call = host::async_runtime::spawn(glint_core::marks::marks_put(items));
        Box::pin(async move {
            let outcomes = call.await??;
            // The first item that couldn't be put back.
            match outcomes
                .iter()
                .find_map(|o| o.after.as_ref().err().map(|why| (&o.path, why)))
            {
                Some((path, why)) => Err(UndoError::Marks {
                    name: base_name(path).to_string(),
                    reason: why.to_string(),
                }),
                None => Ok(()),
            }
        })
    }

    fn take_back_icon(&self, change: folder_icon::Change) -> UndoFut<Result<folder_icon::Change, UndoError>> {
        let call = host::async_runtime::spawn_blocking(move || folder_icon::take_back(change));
        Box::pin(async move { Ok(call.await??) })
    }

    fn take_back_import(&self, journal: PathBuf) -> UndoFut<Result<TakenBack, UndoError>> {
        let call = host::async_runtime::spawn(glint_core::marks::import_take_back(journal));
        Box::pin(async move { Ok(call.await??) })
    }
}

/// Whether Ctrl+Z took back the whole of an import, as `taken` tells.
///
/// # Errors
///
/// The first item whose marks couldn't be put back, else the items left as they were because their marks may have
/// been set since.
fn import_undone(taken: &TakenBack) -> Result<(), UndoError> {
    if let Some((path, why)) = taken.refused().next() {
        return Err(UndoError::Marks {
            name: base_name(path).to_string(),
            reason: why.to_string(),
        });
    }
    match taken.left.first() {
        Some(first) => Err(UndoError::SetSince {
            name: base_name(first).to_string(),
            items: taken.left.len(),
        }),
        None => Ok(()),
    }
}

/// The runner a test installed (the app has none: it uses [`CoreRunner`]).
struct RunnerOverride(Arc<dyn UndoRunner>);

impl Global for RunnerOverride {}

/// Whether a step is taken back or done again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Undo,
    Redo,
}

impl Explorer {
    /// Sets where the steps that are not Windows' file engine (a batch rename, for example) are
    /// taken back. Tests pass a fake; the app never calls this.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_undo_runner(cx: &mut App, runner: Arc<dyn UndoRunner>) {
        cx.set_global(RunnerOverride(runner));
    }

    /// Keeps how to take back what was just done, and what it was, for Ctrl+Z (the newest 50 steps).
    ///
    /// What was taken back before can't be done again any more: it would come on top of this.
    pub fn remember_undo(&mut self, what: UndoWhat, action: UndoAction, cx: &mut Context<Self>) -> UndoId {
        for moves in action.moved() {
            self.take_along(&moves, cx);
        }
        self.push_undo(what, action, cx)
    }

    /// [`Explorer::remember_undo`] for what was moved in a way that `action` doesn't tell.
    pub(super) fn push_undo(&mut self, what: UndoWhat, action: UndoAction, cx: &mut Context<Self>) -> UndoId {
        self.ops.redo.clear();
        self.keep_step(Way::Redo, what, action, cx)
    }

    /// Keeps the way back from what was done in `way`: for Ctrl+Z, or once that was used, for doing it again.
    fn keep_step(&mut self, way: Way, what: UndoWhat, action: UndoAction, cx: &mut Context<Self>) -> UndoId {
        self.ops.undo_seq += 1;
        let id = UndoId(self.ops.undo_seq);
        let steps = match way {
            Way::Undo => &mut self.ops.redo,
            Way::Redo => &mut self.ops.undo,
        };
        steps.push(UndoStep { id, what, action });
        if steps.len() > UNDO_MOST {
            steps.remove(0);
        }
        cx.emit(ExplorerEvent::UndoChanged);
        id
    }

    /// What was taken back last and can be done again, if anything.
    #[must_use]
    pub fn next_redo(&self) -> Option<&UndoWhat> {
        self.ops.redo.last().map(|step| &step.what)
    }

    /// Does again what Ctrl+Z took back last. Says `NothingToRedo` when there is nothing.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some(step) = self.ops.redo.pop() else {
            cx.emit(ExplorerEvent::Operation(OpNotice::NothingToRedo));
            return Task::ready(());
        };
        self.run_step(step, Way::Redo, cx)
    }

    /// What Ctrl+Z would take back now, if anything: its id and what it was.
    #[must_use]
    pub fn next_undo(&self) -> Option<(UndoId, &UndoWhat)> {
        self.ops.undo.last().map(|s| (s.id, &s.what))
    }

    /// Whether `step` is still there to take back (a dialog that offers "Undo last batch" asks, as Ctrl+Z
    /// may have used the step up).
    #[must_use]
    pub fn has_undo(&self, step: UndoId) -> bool {
        self.ops.undo.iter().any(|s| s.id == step)
    }

    /// The step that takes back the import whose journal is at `journal`, while it is there to take back.
    #[must_use]
    pub fn import_undo(&self, journal: &Path) -> Option<UndoId> {
        self.ops
            .undo
            .iter()
            .find(|s| s.action.takes_back_import(journal))
            .map(|s| s.id)
    }

    /// Drops `step` without taking it back, as what it would take back was taken back another way (Settings' take
    /// back of the last import). Whether it was there.
    pub fn forget_undo(&mut self, step: UndoId, cx: &mut Context<Self>) -> bool {
        let before = self.ops.undo.len();
        self.ops.undo.retain(|s| s.id != step);
        let dropped = self.ops.undo.len() < before;
        if dropped {
            cx.emit(ExplorerEvent::UndoChanged);
        }
        dropped
    }

    /// Takes back the last copy, move, rename, deletion or new item (Ctrl+Z), or `step` if it is still there to
    /// undo (`undo`). Says `NothingToUndo` when there is none. The folder on screen and the Recycle Bin are read
    /// again afterwards, as most undos recycle.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn undo(&mut self, step: Option<UndoId>, cx: &mut Context<Self>) -> Task<()> {
        let at = match step {
            Some(id) => self.ops.undo.iter().position(|s| s.id == id),
            None => self.ops.undo.len().checked_sub(1),
        };
        let Some(at) = at else {
            cx.emit(ExplorerEvent::Operation(OpNotice::NothingToUndo));
            return Task::ready(());
        };
        let step = self.ops.undo.remove(at);
        // What offered it (a toast with Undo) has done its job.
        cx.emit(ExplorerEvent::Operation(OpNotice::DismissUndo));
        self.run_step(step, Way::Undo, cx)
    }

    /// Runs `step`, which was taken out of what can be undone or done again, and keeps the way back from it for the
    /// other of the two.
    #[expect(clippy::too_many_lines, reason = "one arm for each kind of run")]
    fn run_step(&mut self, step: UndoStep, way: Way, cx: &mut Context<Self>) -> Task<()> {
        cx.emit(ExplorerEvent::UndoChanged);
        let what = step.what;
        let working = match way {
            Way::Undo => Working::Undoing(what.clone()),
            Way::Redo => Working::Redoing(what.clone()),
        };
        let busy = self.begin_busy(working, cx);
        let runs = step.action.runs();
        // Renamed items may be in folders that are not on screen as the active tab: each is read again.
        let folders = step.action.renamed_folders();
        let (source, mover) = (self.source.clone(), Prefs::one(cx, mover));
        let runner: Arc<dyn UndoRunner> = match cx.try_global::<RunnerOverride>() {
            Some(over) => over.0.clone(),
            None => Arc::new(CoreRunner),
        };
        cx.spawn(async move |this, cx| {
            // One after the other; the first to fail stops the rest. What rules did with one file has nothing to do with
            // the next, so there the rest goes on.
            let goes_on = matches!(what, UndoWhat::Rules(_));
            let mut result = Ok(());
            // The answer to what is asked about a taken name says how that ends.
            let mut asks = false;
            // The way back from each run, while all of them have one.
            let mut back = Some(Vec::with_capacity(runs.len()));
            // Whether something was left out, by the person or because it couldn't be done.
            let mut partly = false;
            // What was renamed and moved, in the order it was done.
            let mut relocated = Vec::new();
            // The file operations, and what each did, for the lists to follow.
            let mut ops = Vec::new();
            for run in runs {
                let mut reverse = None;
                let done = match run {
                    UndoRun::File(op) => match source.file_op(op.clone(), mover).await {
                        Ok(performed) => {
                            partly |= !performed.completed;
                            reverse = way_back(&op, &performed);
                            ops.push((op, performed));
                            Ok(())
                        }
                        // Taking back a copy recycles it, and it may be too big for that. What comes back from the
                        // Recycle Bin may find its name taken.
                        Err(error) => {
                            let performed = done_before(&error);
                            let part = way_back(&op, &performed);
                            ops.push((op, performed));
                            // Spelled out: LLVM made one of two programs of the same as closures, by chance
                            // (docs/reproducible-builds.md).
                            match ask_too_big(&this, cx, error, None, None) {
                                Ok(()) => Ok(()),
                                Err(error) => match ask_taken(&this, cx, error) {
                                    Ok(()) => {
                                        asks = true;
                                        Ok(())
                                    }
                                    Err(error) => {
                                        reverse = part;
                                        Err(UndoError::from(error))
                                    }
                                },
                            }
                        }
                    },
                    UndoRun::RenameBatch(pairs) => {
                        let turned = turned(&pairs);
                        // All of them, or none.
                        runner.rename_batch(pairs).await.map(|()| reverse = Some(turned))
                    }
                    UndoRun::Shift(shift) => {
                        let folders = shift.remove.len();
                        let (taken_back, done) = super::shift::run(&*source, shift).await;
                        let removed = match &taken_back {
                            Some(UndoAction::Shift(back)) => back.make.len(),
                            _ => 0,
                        };
                        reverse = taken_back;
                        // Elsewhere the folders are only in the way of the items, which is no news.
                        let stay = matches!(what, UndoWhat::NewFolders(_)) && removed < folders;
                        if stay && done.is_ok() {
                            Err(UndoError::NotEmpty)
                        } else {
                            done
                        }
                    }
                    UndoRun::RemoveLinks(paths) => runner.remove_links(paths).await,
                    UndoRun::Marks(items) => {
                        let paths: Vec<String> = items.iter().map(|(path, _)| path.clone()).collect();
                        let had = runner.read_marks(paths.clone()).await.ok();
                        reverse = had.map(|had| UndoAction::Marks(paths.iter().cloned().zip(had).collect()));
                        let put = runner.put_marks(items).await;
                        // What shows marks reads them again, whatever went back: a write that failed may have
                        // changed some of an item's marks (`NotMarked::Partly`).
                        cx.update(|cx| marks_changed(cx, paths));
                        put
                    }
                    UndoRun::FolderIcon(change) => {
                        let folder = change.folder().to_path_buf();
                        let taken_back = runner.take_back_icon(change).await;
                        this.update(cx, |this, cx| this.show_icon_anew(&folder, cx)).ok();
                        taken_back.map(|again| reverse = Some(UndoAction::FolderIcon(again)))
                    }
                    UndoRun::Import(journal) => runner.take_back_import(journal).await.and_then(|taken| {
                        // As for `Marks`: every item it wrote to, whether or not its marks went back.
                        let paths = taken.touched().map(str::to_string).collect();
                        cx.update(|cx| marks_changed(cx, paths));
                        import_undone(&taken)
                    }),
                    // Settings are the interface's: no file, no runner.
                    UndoRun::Labels { before, made } => this
                        .update(cx, |_, cx| {
                            put_labels_back(cx, &before, &made);
                        })
                        .map_err(|_| UndoError::WindowClosed),
                };
                relocated.extend(reverse.iter().flat_map(UndoAction::moved));
                let failed = done.is_err();
                // What was done before something failed has a way back, too.
                if !failed || reverse.is_some() {
                    back = back.zip(reverse).map(|(mut back, reverse)| {
                        back.push(reverse);
                        back
                    });
                }
                if failed {
                    result = result.and(done);
                    if !goes_on {
                        break;
                    }
                }
            }
            this.update(cx, |this, cx| {
                this.end_busy(busy, cx);
                for moves in &relocated {
                    this.take_along(moves, cx);
                }
                for (op, done) in &ops {
                    this.follow(op, done, cx);
                }
                if let Some(back) = back.filter(|back| !asks && !back.is_empty()) {
                    this.keep_step(way, what.clone(), UndoAction::Sequence(back), cx);
                }
                let told = Some(told(way, what, result, partly)).filter(|told| !(asks && ends_well(told)));
                if let Some(told) = told {
                    cx.emit(ExplorerEvent::Operation(told));
                }
                this.reload(None, cx).detach();
                for folder in &folders {
                    this.reload_folder(folder, cx);
                }
                // Undoing a deletion or a restore changes what's in the Recycle Bin, as most undos do (they recycle).
                this.reload_recycle_bins(cx);
            })
            .ok();
        })
    }
}

/// What takes back that `pairs` were renamed.
fn turned(pairs: &[BatchPair]) -> UndoAction {
    let turned = pairs.iter().map(|pair| BatchPair {
        from: pair.to.clone(),
        to: pair.from.clone(),
    });
    UndoAction::RenameBatch(turned.collect())
}

/// Whether `told` says that all went as asked.
fn ends_well(told: &OpNotice) -> bool {
    matches!(told, OpNotice::Undid { .. } | OpNotice::Redid { .. })
}

/// What is said of a step that ended with `result`, `partly` when something was skipped in one of Windows' dialogs.
fn told(way: Way, what: UndoWhat, result: Result<(), UndoError>, partly: bool) -> OpNotice {
    match (way, result) {
        (Way::Undo, Ok(())) => OpNotice::Undid { what },
        (Way::Redo, Ok(())) if partly => OpNotice::RedoFailed {
            what,
            message: crate::t!("Not everything was done again.").to_string(),
        },
        (Way::Redo, Ok(())) => OpNotice::Redid { what },
        // The notice carries words: the error becomes them here, where the undo is told.
        (Way::Undo, Err(error)) => OpNotice::UndoFailed {
            what,
            message: error.to_string(),
        },
        (Way::Redo, Err(error)) => OpNotice::RedoFailed {
            what,
            message: error.to_string(),
        },
    }
}

/// Tells what shows marks to read those of `paths` again.
fn marks_changed(cx: &mut App, paths: Vec<String>) {
    if let Some(hub) = tags::try_hub(cx) {
        hub.update(cx, |_, cx| cx.emit(TagsChanged { paths }));
    }
}

/// Settings' labels become `before` when they are still `made` (what an import left them as): one the person
/// changed since is theirs, and stays. Whether they were put back. Undo of an import and Settings' take back both say
/// nothing more than their own words either way.
pub fn put_labels_back(cx: &mut App, before: &[Label], made: &[Label]) -> bool {
    let same = state::settings(cx).labels == made;
    if same {
        state::update(cx, |settings| settings.labels = before.to_vec());
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::*;
    use crate::explorer::ops_types::{Confirmation, Deleting, FileOp, MoveItem, Taken};
    use crate::explorer::types::NavOptions;
    use crate::explorer::undo_types::FakeUndoRunner;
    use crate::{state, testing};
    use glint_core::batch_rename;
    use glint_core::shift::Shift;
    use glint_model::location::Location;
    use glint_model::marks::Label;
    use gpui_kit::{AppContext as _, TestAppContext};

    fn item(name: &str) -> MoveItem {
        MoveItem {
            path: format!("C:\\bin\\{name}").into(),
            folder: "C:\\a".into(),
            name: name.into(),
        }
    }

    fn sequence() -> UndoAction {
        UndoAction::Sequence(vec![
            UndoAction::Restore(vec![item("old.txt")]),
            UndoAction::Recycle(vec!["C:\\a\\new.txt".into()]),
        ])
    }

    #[test]
    fn a_sequence_runs_its_last_recorded_action_first() {
        let ops = sequence().ops();
        assert_eq!(
            ops,
            [
                FileOp::Delete {
                    paths: vec!["C:\\a\\new.txt".into()],
                    how: Deleting::ToRecycleBin,
                    confirm: Confirmation::Skip
                },
                FileOp::Restore {
                    items: vec![item("old.txt")],
                    taken: Taken::Ask
                },
            ]
        );
        // Nested sequences flatten in the same order; a single action is one op.
        let nested = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["x".into()]), sequence()]);
        assert_eq!(nested.ops().len(), 3);
        assert_eq!(
            nested.ops()[2],
            FileOp::Delete {
                paths: vec!["x".into()],
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip
            }
        );
        assert_eq!(UndoAction::Recycle(vec![]).ops().len(), 1);
    }

    #[gpui_kit::test]
    fn one_undo_takes_back_a_whole_sequence_as_one_step(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "bin")]);
        disk.folder("C:\\a", vec![file("C:\\a", "new.txt", 1, 1)]);
        disk.folder("C:\\bin", vec![file("C:\\bin", "old.txt", 1, 1)]);
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ConvertToUtf8(1), sequence(), cx));
        cx.run_until_parked();
        let ((got, what), steps) = explorer.read_with(cx, |e, _| {
            (
                e.next_undo().map(|(i, what)| (i, what.clone())).unwrap(),
                e.ops.undo.len(),
            )
        });
        assert_eq!((got, what, steps), (id, UndoWhat::ConvertToUtf8(1), 1));

        let task = explorer.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        let ran = disk.ops();
        assert_eq!(ran.len(), 2);
        assert!(matches!(ran[0], FileOp::Delete { .. }));
        assert!(matches!(ran[1], FileOp::Restore { .. }));
        // The made file is gone and the replaced one is back.
        assert!(!disk.exists("C:\\a\\new.txt"));
        assert!(disk.exists("C:\\a\\old.txt"));
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none()));
    }

    #[gpui_kit::test]
    fn a_failing_step_of_a_sequence_stops_the_rest_and_is_told(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![]);
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = told.clone();
        cx.update(|cx| {
            cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
                if let ExplorerEvent::Operation(n) = event {
                    sink.borrow_mut().push(n.clone());
                }
            })
            .detach();
        });
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ConvertToUtf8(1), sequence(), cx));
        disk.fail_next("In use");
        let task = explorer.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        // Only the first step was tried; the restore after it never ran.
        let ran = disk.ops();
        assert_eq!(ran.len(), 1);
        assert!(matches!(ran[0], FileOp::Delete { .. }));
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::ConvertToUtf8(1),
            message: "In use".into()
        }));
    }

    fn pair(from: &str, to: &str) -> BatchPair {
        BatchPair {
            from: from.into(),
            to: to.into(),
        }
    }

    /// A batch that gave `1.txt` and `2.txt` new names, as its undo pairs say them (new name back to old).
    fn batch() -> UndoAction {
        UndoAction::RenameBatch(vec![
            pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
            pair("C:\\a\\2.txt", "C:\\a\\two.txt"),
        ])
    }

    fn links() -> UndoAction {
        UndoAction::RemoveLinks(vec!["C:\\a\\link".into()])
    }

    type Rig = (FakeDisk, gpui_kit::Entity<Explorer>, Arc<FakeUndoRunner>);

    fn explorer_in_a(cx: &mut TestAppContext) -> Rig {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "a")]);
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "1.txt", 1, 1), file("C:\\a", "2.txt", 1, 1)],
        );
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let runner = cx.update(FakeUndoRunner::install);
        let task = explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
        });
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        (disk, explorer, runner)
    }

    fn told_by(
        cx: &mut TestAppContext,
        explorer: &gpui_kit::Entity<Explorer>,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<OpNotice>>> {
        let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = told.clone();
        cx.update(|cx| {
            cx.subscribe(explorer, move |_, event: &ExplorerEvent, _| {
                if let ExplorerEvent::Operation(n) = event {
                    sink.borrow_mut().push(n.clone());
                }
            })
            .detach();
        });
        told
    }

    fn undo_now(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, step: Option<UndoId>) {
        let task = explorer.update(cx, |e, cx| e.undo(step, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
    }

    #[test]
    fn a_batch_and_removed_links_are_not_file_operations() {
        assert_eq!(batch().ops(), []);
        assert_eq!(links().ops(), []);
        assert_eq!(links().op(), None);
        assert!(matches!(links().runs().as_slice(), [UndoRun::RemoveLinks(_)]));
        match batch().runs().as_slice() {
            [UndoRun::RenameBatch(pairs)] => assert_eq!(pairs.len(), 2),
            other => panic!("{other:?}"),
        }
        // In a sequence they run in the same last-recorded-first order as the file operations.
        let mixed = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["C:\\a\\x".into()]), batch()]);
        let runs = mixed.runs();
        assert!(matches!(runs[0], UndoRun::RenameBatch(_)));
        assert!(matches!(runs[1], UndoRun::File(FileOp::Delete { .. })));
        assert_eq!(mixed.ops().len(), 1);
    }

    #[test]
    fn a_batch_names_the_folders_it_touched_once_each() {
        let in_folders = UndoAction::RenameBatch(vec![
            pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
            pair("c:\\A\\2.txt", "c:\\A\\two.txt"),
            pair("C:\\b\\3.txt", "C:\\b\\three.txt"),
            pair("C:\\تقارير\\٣.txt", "C:\\تقارير\\ثلاثة.txt"),
        ]);
        assert_eq!(
            in_folders.renamed_folders(),
            ["C:\\a", "C:\\b", "C:\\تقارير"].map(String::from)
        );
        assert_eq!(links().renamed_folders(), Vec::<String>::new());
        let nested = UndoAction::Sequence(vec![batch(), UndoAction::Recycle(vec![])]);
        assert_eq!(nested.renamed_folders(), ["C:\\a".to_string()]);
    }

    #[gpui_kit::test]
    fn ctrl_z_takes_a_batch_rename_back_through_the_runner_and_reads_the_folder_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        assert_eq!(
            explorer.read_with(cx, |e, _| e.next_undo().map(|(i, what)| (i, what.clone()))),
            Some((id, UndoWhat::BatchRename(2)))
        );
        assert!(explorer.read_with(cx, |e, _| e.has_undo(id)));
        let listed = |disk: &FakeDisk| disk.listed().iter().filter(|f| f.as_str() == "C:\\a").count();
        let before = listed(&disk);

        undo_now(cx, &explorer, None);

        // The pairs that put the names back went to the batch renamer in one call, and no file operation ran.
        assert_eq!(
            runner.renamed(),
            [vec![
                pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
                pair("C:\\a\\2.txt", "C:\\a\\two.txt"),
            ]]
        );
        assert_eq!(disk.ops(), []);
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::BatchRename(2)
        }));
        // The folder on screen was listed again, and the step is used up.
        assert!(listed(&disk) > before);
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none() && !e.has_undo(id)));
    }

    #[gpui_kit::test]
    fn a_batch_sits_on_the_undo_stack_among_the_other_steps(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        explorer.update(cx, |e, cx| {
            e.remember_undo(
                UndoWhat::Copy(1),
                UndoAction::Recycle(vec!["C:\\a\\copy.txt".into()]),
                cx,
            );
            e.remember_undo(UndoWhat::BatchRename(2), batch(), cx);
            e.remember_undo(UndoWhat::Link("link".into()), links(), cx);
        });
        let next = |cx: &TestAppContext| explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        // Newest first, one Ctrl+Z each.
        assert_eq!(next(cx), Some(UndoWhat::Link("link".into())));
        for expected in [Some(UndoWhat::BatchRename(2)), Some(UndoWhat::Copy(1)), None] {
            undo_now(cx, &explorer, None);
            assert_eq!(next(cx), expected);
        }
        assert_eq!(runner.links_removed().len(), 1);
        assert_eq!(runner.renamed().len(), 1);
        // The copy was recycled last, after both of the newer steps.
        assert!(matches!(disk.ops().as_slice(), [FileOp::Delete { .. }]));
    }

    #[gpui_kit::test]
    fn a_step_can_be_taken_back_out_of_order_by_its_id(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let (first, second) = explorer.update(cx, |e, cx| {
            (
                e.remember_undo(UndoWhat::BatchRename(2), batch(), cx),
                e.remember_undo(UndoWhat::Link("link".into()), links(), cx),
            )
        });
        undo_now(cx, &explorer, Some(first));
        assert_eq!(runner.renamed().len(), 1);
        assert_eq!(runner.links_removed(), Vec::<Vec<PathBuf>>::new());
        assert!(explorer.read_with(cx, |e, _| e.has_undo(second) && !e.has_undo(first)));
    }

    #[gpui_kit::test]
    fn a_batch_that_cannot_be_renamed_back_is_told_and_used_up(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        *runner.fail.lock().unwrap() = Some(UndoError::Rename(batch_rename::Error::NameTaken("one.txt".into())));
        undo_now(cx, &explorer, None);
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::BatchRename(2),
            message: "“one.txt” already exists in this folder.".into()
        }));
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none()));
    }

    fn marks_step() -> UndoAction {
        let was = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        UndoAction::Marks(vec![
            ("C:\\a\\1.txt".into(), was),
            ("C:\\a\\2.txt".into(), Marks::default()),
        ])
    }

    #[gpui_kit::test]
    fn ctrl_z_on_a_marks_step_puts_the_marks_back_through_the_runner_and_says_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        let UndoAction::Marks(items) = marks_step() else {
            return;
        };
        assert_eq!(runner.marks_put(), [items]);
        assert!(disk.ops().is_empty(), "no file operation ran");
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::Label(2)
        }));
        assert!(explorer.read_with(cx, |e, _| !e.has_undo(id)));
    }

    #[gpui_kit::test]
    fn a_marks_step_the_runner_cannot_put_back_is_told_and_used_up(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        *runner.fail.lock().unwrap() = Some(UndoError::Marks {
            name: "1.txt".into(),
            reason: "read-only".into(),
        });
        undo_now(cx, &explorer, None);
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::Label(2),
            message: "1.txt: read-only".into()
        }));
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none() && !e.has_undo(id)));
    }

    /// Taking back a marks step has what shows marks read them again, when every item went back and when one
    /// couldn't, as a write that failed may have changed some of its marks. Nothing was told, so the marks shown stayed
    /// those the step took back.
    #[gpui_kit::test]
    fn ctrl_z_on_a_marks_step_has_what_shows_marks_read_them_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        cx.update(|cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.paths.clone());
            })
            .detach();
        });
        let both = || vec!["C:\\a\\1.txt".to_string(), "C:\\a\\2.txt".to_string()];
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(*heard.borrow(), [both()]);
        *runner.fail.lock().unwrap() = Some(UndoError::Marks {
            name: "1.txt".into(),
            reason: "Some of the marks changed and some didn't: There is not enough space on the disk.".into(),
        });
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(*heard.borrow(), [both(), both()]);
    }

    #[test]
    fn a_marks_step_is_not_a_file_operation_and_takes_its_turn_in_a_sequence() {
        let step = marks_step();
        assert_eq!(step.ops(), []);
        assert_eq!(step.op(), None);
        assert_eq!(step.renamed_folders(), Vec::<String>::new());
        assert!(matches!(step.runs().as_slice(), [UndoRun::Marks(items)] if items.len() == 2));
        let mixed = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["C:\\a\\x".into()]), marks_step()]);
        let runs = mixed.runs();
        assert!(matches!(runs[0], UndoRun::Marks(_)));
        assert!(matches!(runs[1], UndoRun::File(FileOp::Delete { .. })));
        assert_eq!(mixed.ops().len(), 1);
        assert_eq!(mixed.renamed_folders(), Vec::<String>::new());
    }

    fn labels_step() -> (UndoAction, Vec<Label>, Vec<Label>) {
        let before = glint_model::marks::default_labels();
        let mut made = before.clone();
        made[0].name = "مهم".into();
        (
            UndoAction::Labels {
                before: before.clone(),
                made: made.clone(),
            },
            before,
            made,
        )
    }

    #[test]
    fn a_labels_step_is_not_a_file_operation_runs_as_one_labels_run_and_takes_its_turn_in_a_sequence() {
        let (step, before, made) = labels_step();
        assert_eq!(step.ops(), []);
        assert_eq!(step.op(), None);
        assert!(step.renamed_folders().is_empty(), "names no renamed folder");
        assert_eq!(step.runs(), [UndoRun::Labels { before, made }]);
        let both = UndoAction::Sequence(vec![step, marks_step()]);
        let runs = both.runs();
        assert!(matches!(runs[0], UndoRun::Marks(_)), "the marks first");
        assert!(matches!(runs[1], UndoRun::Labels { .. }), "then the labels");
        assert!(both.ops().is_empty() && both.renamed_folders().is_empty());
    }

    #[gpui_kit::test]
    fn ctrl_z_on_a_labels_step_puts_settings_labels_back_only_while_they_are_what_the_import_made(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_in_a(cx);
        let (step, before, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made.clone()));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ImportLabels, step.clone(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), before);
        assert!(disk.ops().is_empty(), "no file operation ran");
        // Changed since: left as the person made them.
        let mut theirs = made;
        theirs[1].name = "Mine".into();
        cx.update(|cx| state::update(cx, |s| s.labels = theirs.clone()));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ImportLabels, step, cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), theirs);
    }

    fn journal() -> PathBuf {
        PathBuf::from("C:\\Glint\\imports\\5.jsonl")
    }

    /// What a take back did to the item at `path`: its marks before went back, or `why` not.
    fn outcome(path: &str, why: Option<glint_model::marks::NotMarked>) -> glint_model::marks::Outcome {
        glint_model::marks::Outcome {
            path: path.into(),
            before: Marks::default(),
            after: match why {
                Some(why) => Err(why),
                None => Ok((Marks::default(), glint_model::marks::Home::Stream)),
            },
        }
    }

    #[test]
    fn an_import_step_is_not_a_file_operation_and_runs_once_through_its_journal() {
        let (labels, _, _) = labels_step();
        let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
        assert_eq!(step.ops(), []);
        assert_eq!(step.renamed_folders(), Vec::<String>::new());
        let runs = step.runs();
        assert_eq!(runs[0], UndoRun::Import(journal()), "the marks first");
        assert!(matches!(runs[1], UndoRun::Labels { .. }), "then the labels");
        assert!(step.takes_back_import(&journal()));
        assert!(!step.takes_back_import(Path::new("C:\\Glint\\imports\\6.jsonl")));
        assert!(!marks_step().takes_back_import(&journal()));
    }

    /// Ctrl+Z on an import takes its marks back through its journal, has what shows marks read again the items it
    /// wrote to, and puts the labels back.
    #[gpui_kit::test]
    fn ctrl_z_on_an_import_takes_it_back_through_its_journal(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        cx.update(|cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.paths.clone());
            })
            .detach();
        });
        *runner.taken_back.lock().unwrap() = TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", None), outcome("C:\\a\\2.txt", None)],
            ..TakenBack::default()
        };
        let (labels, before, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made));
        let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(2), step, cx));

        undo_now(cx, &explorer, Some(id));
        assert_eq!(runner.imports_taken_back(), [journal()]);
        assert!(
            runner.marks_put().is_empty(),
            "nothing is put back but through the journal"
        );
        assert!(disk.ops().is_empty(), "no file operation ran");
        assert_eq!(
            *heard.borrow(),
            [vec!["C:\\a\\1.txt".to_string(), "C:\\a\\2.txt".to_string()]]
        );
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), before);
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::Import(2)
        }));
    }

    /// Ctrl+Z on an import says which item it couldn't put back, else how many it left as they were because their
    /// marks may have changed since.
    #[gpui_kit::test]
    fn ctrl_z_on_an_import_says_what_it_left_as_it_was(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let failed = |message: &str| OpNotice::UndoFailed {
            what: UndoWhat::Import(3),
            message: message.into(),
        };
        let mut take_back = |taken: TakenBack| {
            *runner.taken_back.lock().unwrap() = taken;
            let step = UndoAction::Import(journal());
            let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(3), step, cx));
            undo_now(cx, &explorer, Some(id));
        };

        take_back(TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", None)],
            left: vec!["C:\\a\\2.txt".into(), "C:\\a\\3.txt".into()],
            ..TakenBack::default()
        });
        assert!(told.borrow().contains(&failed(
            "Left 2 items as they are, as their marks may have changed since the import"
        )));
        take_back(TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", Some(glint_model::marks::NotMarked::Drive))],
            left: vec!["C:\\a\\2.txt".into()],
            ..TakenBack::default()
        });
        assert!(
            told.borrow().contains(&failed("1.txt: A drive itself can't be marked")),
            "{told:?}"
        );
        take_back(TakenBack {
            left: vec!["C:\\a\\2.txt".into()],
            ..TakenBack::default()
        });
        assert!(told.borrow().contains(&failed(
            "Left “2.txt” as it is, as its marks may have changed since the import"
        )));
    }

    /// Settings' take back finds the step that would take the same import back, and drops it without running it.
    #[gpui_kit::test]
    fn the_step_of_an_import_is_found_by_its_journal_and_dropped_unrun(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let changes = std::rc::Rc::new(std::cell::Cell::new(0));
        let sink = changes.clone();
        cx.update(|cx| {
            cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
                if matches!(event, ExplorerEvent::UndoChanged) {
                    sink.set(sink.get() + 1);
                }
            })
            .detach();
        });
        let (labels, _, _) = labels_step();
        let (import, other) = explorer.update(cx, |e, cx| {
            let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
            (
                e.remember_undo(UndoWhat::Import(2), step, cx),
                e.remember_undo(UndoWhat::BatchRename(2), batch(), cx),
            )
        });
        assert_eq!(explorer.read_with(cx, |e, _| e.import_undo(&journal())), Some(import));
        assert_eq!(
            explorer.read_with(cx, |e, _| e.import_undo(Path::new("C:\\Glint\\imports\\6.jsonl"))),
            None
        );
        let seen = changes.get();
        assert!(explorer.update(cx, |e, cx| e.forget_undo(import, cx)));
        assert_eq!(changes.get(), seen + 1);
        assert!(explorer.read_with(cx, |e, _| !e.has_undo(import) && e.has_undo(other)));
        assert_eq!(explorer.read_with(cx, |e, _| e.import_undo(&journal())), None);
        assert!(!explorer.update(cx, |e, cx| e.forget_undo(import, cx)), "it is gone");
        assert_eq!(changes.get(), seen + 1);
        assert!(runner.imports_taken_back().is_empty(), "dropping it ran nothing");
    }

    #[gpui_kit::test]
    fn a_folders_icon_is_taken_back_and_given_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let scratch = std::env::temp_dir().join(format!("gfiles-undo-folder-icon-{}", std::process::id()));
        let trip = scratch.join("Trip");
        std::fs::create_dir_all(&trip).unwrap();
        disk.folder(
            scratch.to_str().unwrap(),
            vec![folder(scratch.to_str().unwrap(), "Trip")],
        );
        let shown = Location::from_path(&scratch);
        let task = explorer.update(cx, |e, cx| e.navigate_task(shown, NavOptions::default(), cx));
        cx.foreground_executor().block_test(task);
        let icon = || folder_icon::of(&trip).and_then(|folder| folder.icon);
        let blue = folder_icon::Place {
            file: "blue.ico".into(),
            index: 0,
        };
        let change = folder_icon::give(&trip, Some(&blue)).unwrap().expect("it had none");
        let listed = disk.listed().len();
        explorer.update(cx, |e, cx| e.remember_icon(change, cx));
        cx.run_until_parked();
        assert!(disk.listed().len() > listed, "the folder has another attribute");
        let what = explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        assert_eq!(what, Some(UndoWhat::FolderIcon("Trip".into())));
        for _ in 0..2 {
            undo_now(cx, &explorer, None);
            assert_eq!(icon(), None);
            assert!(!trip.join("desktop.ini").exists());
            redo_now(cx, &explorer);
            assert_eq!(icon(), Some(blue.clone()));
        }
        // Another program gave it one since: that one stays, and it is said.
        let theirs = folder_icon::Place { index: 7, ..blue };
        folder_icon::give(&trip, Some(&theirs)).unwrap();
        told.borrow_mut().clear();
        undo_now(cx, &explorer, None);
        assert_eq!(icon(), Some(theirs));
        let told = told.borrow();
        assert!(matches!(told.as_slice(), [.., OpNotice::UndoFailed { .. }]), "{told:?}");
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    fn redo_now(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>) {
        let task = explorer.update(cx, Explorer::redo);
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
    }

    fn next(cx: &TestAppContext, explorer: &gpui_kit::Entity<Explorer>) -> (Option<UndoWhat>, Option<UndoWhat>) {
        explorer.read_with(cx, |e, _| {
            (e.next_undo().map(|(_, what)| what.clone()), e.next_redo().cloned())
        })
    }

    /// Does `op`, takes it back, does it again and takes it back again, asking each time whether `there` is what is on
    /// the disk after it.
    fn there_and_back(op: &FileOp, there: fn(&FakeDisk) -> bool, cx: &mut TestAppContext) {
        let (disk, explorer, _) = explorer_in_a(cx);
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op.clone(), cx));
        cx.foreground_executor().block_test(task).expect("it works");
        cx.run_until_parked();
        assert!(there(&disk), "{op:?}");
        let (Some(what), None) = next(cx, &explorer) else {
            panic!("{op:?} can be taken back and not be done again")
        };
        for _ in 0..2 {
            undo_now(cx, &explorer, None);
            assert!(!there(&disk), "{op:?} taken back");
            assert_eq!(next(cx, &explorer), (None, Some(what.clone())));
            redo_now(cx, &explorer);
            assert!(there(&disk), "{op:?} done again");
            assert_eq!(next(cx, &explorer), (Some(what.clone()), None));
        }
    }

    #[gpui_kit::test]
    fn redo_does_it_again_and_undo_takes_it_back_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let one = || vec![PathBuf::from("C:\\a\\1.txt")];
        there_and_back(
            &FileOp::Delete {
                paths: one(),
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            },
            |disk| !disk.exists("C:\\a\\1.txt") && disk.exists("C:\\a\\2.txt"),
            cx,
        );
        there_and_back(
            &FileOp::Rename {
                path: "C:\\a\\1.txt".into(),
                name: "one.txt".into(),
            },
            |disk| disk.exists("C:\\a\\one.txt") && !disk.exists("C:\\a\\1.txt"),
            cx,
        );
    }

    /// Does `op` as the person's own change.
    fn change(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, op: FileOp) {
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op, cx));
        cx.foreground_executor().block_test(task).expect("it works");
        cx.run_until_parked();
    }

    /// Bug: the first of two folders of one name went back with what had come into it from the second.
    #[gpui_kit::test]
    fn two_folders_of_one_name_go_back_and_come_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _) = explorer_in_a(cx);
        disk.folder("C:\\", ["a", "b", "c"].map(|name| folder("C:\\", name)).into());
        for (top, name) in [("C:\\a", "deep.txt"), ("C:\\c", "more.txt")] {
            let sub = format!("{top}\\sub");
            disk.folder(top, vec![folder(top, "sub")]);
            disk.folder(&sub, vec![file(&sub, name, 1, 1)]);
        }
        disk.folder("C:\\b", vec![]);
        let both = FileOp::Move {
            sources: vec!["C:\\a\\sub".into(), "C:\\c\\sub".into()],
            dest: "C:\\b".into(),
        };
        change(cx, &explorer, both);
        assert_eq!(next(cx, &explorer).0, Some(UndoWhat::Move(2)));
        for _ in 0..2 {
            assert_eq!(disk.names("C:\\b\\sub"), ["deep.txt", "more.txt"]);
            undo_now(cx, &explorer, None);
            let back = ["C:\\a\\sub", "C:\\c\\sub"].map(|folder| disk.names(folder));
            assert_eq!(back, [["deep.txt"], ["more.txt"]]);
            redo_now(cx, &explorer);
        }
    }

    /// Bug: what was in the folder went to the Recycle Bin as well.
    #[gpui_kit::test]
    fn a_restore_into_a_folder_made_since_is_taken_back_without_what_was_in_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _) = explorer_in_a(cx);
        disk.folder("C:\\a", vec![folder("C:\\a", "sub")]);
        disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)]);
        let recycled = FileOp::Delete {
            paths: vec!["C:\\a\\sub".into()],
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        };
        change(cx, &explorer, recycled);
        let step = explorer.read_with(cx, |e, _| e.ops.undo.last().map(|step| step.action.clone()));
        let Some(UndoAction::Restore(items)) = step else {
            panic!("{step:?}")
        };
        disk.folder("C:\\a", vec![folder("C:\\a", "sub")]);
        disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "theirs.txt", 1, 1)]);
        let taken = Taken::Ask;
        change(cx, &explorer, FileOp::Restore { items, taken });
        assert_eq!(next(cx, &explorer).0, Some(UndoWhat::Restore(1)));
        for _ in 0..2 {
            assert_eq!(disk.names("C:\\a\\sub"), ["deep.txt", "theirs.txt"]);
            assert_eq!(disk.bin_names(), Vec::<String>::new());
            undo_now(cx, &explorer, None);
            assert_eq!(disk.names("C:\\a\\sub"), ["theirs.txt"]);
            assert_eq!(disk.bin_names(), ["deep.txt"]);
            redo_now(cx, &explorer);
        }
    }

    #[gpui_kit::test]
    fn a_new_step_empties_what_can_be_redone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_, explorer, _) = explorer_in_a(cx);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        undo_now(cx, &explorer, None);
        assert_eq!(next(cx, &explorer).1, Some(UndoWhat::BatchRename(2)));
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Link("l".into()), links(), cx));
        assert_eq!(next(cx, &explorer).1, None);
        let told = told_by(cx, &explorer);
        redo_now(cx, &explorer);
        assert_eq!(*told.borrow(), [OpNotice::NothingToRedo]);
    }

    #[gpui_kit::test]
    fn a_batch_and_marks_are_done_again_the_way_they_were(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_, explorer, runner) = explorer_in_a(cx);
        let marks = |label: &str| Marks {
            label: Some(label.into()),
            ..Marks::default()
        };
        let item = |label: &str| ("C:\\a\\1.txt".to_string(), marks(label));
        // Red was given to what was blue.
        runner.marks.lock().expect("no panic").push(vec![item("Red")]);
        let step = UndoAction::Sequence(vec![batch(), UndoAction::Marks(vec![item("Blue")])]);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(1), step, cx));
        undo_now(cx, &explorer, None);
        redo_now(cx, &explorer);
        let put = runner.marks.lock().expect("no panic").clone();
        assert_eq!(put, [[item("Red")], [item("Blue")], [item("Red")]]);
        let batches = runner.batches.lock().expect("no panic").clone();
        let UndoAction::RenameBatch(pairs) = batch() else {
            return;
        };
        let turned: Vec<BatchPair> = pairs.iter().map(|pair| self::pair(&pair.to, &pair.from)).collect();
        assert_eq!(batches, [pairs, turned]);
    }

    #[gpui_kit::test]
    fn what_cannot_be_redone_is_not_offered(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_, explorer, _) = explorer_in_a(cx);
        let mixed = UndoAction::Sequence(vec![batch(), links()]);
        for (what, step) in [(UndoWhat::Link("l".into()), links()), (UndoWhat::Copy(1), mixed)] {
            explorer.update(cx, |e, cx| e.remember_undo(what, step, cx));
            undo_now(cx, &explorer, None);
            assert_eq!(next(cx, &explorer), (None, None));
        }
    }

    #[gpui_kit::test]
    fn a_redo_that_fails_says_so_and_is_used_up(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_, explorer, runner) = explorer_in_a(cx);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        undo_now(cx, &explorer, None);
        let told = told_by(cx, &explorer);
        *runner.fail.lock().expect("no panic") = Some(UndoError::WindowClosed);
        redo_now(cx, &explorer);
        assert!(
            matches!(
                told.borrow().as_slice(),
                [OpNotice::RedoFailed {
                    what: UndoWhat::BatchRename(2),
                    ..
                }]
            ),
            "{told:?}"
        );
        assert_eq!(next(cx, &explorer), (None, None));
    }

    #[gpui_kit::test]
    fn what_was_done_again_before_something_failed_can_be_taken_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _) = explorer_in_a(cx);
        let shift = |names: &[&str]| {
            let moves = names
                .iter()
                .map(|name| (format!("C:\\a\\{name}").into(), format!("C:\\b\\{name}").into()));
            Shift {
                moves: moves.collect(),
                ..Shift::default()
            }
        };
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "1.txt", 1, 1), file("C:\\a", "2.txt", 1, 1)],
        );
        disk.folder("C:\\b", Vec::new());
        explorer
            .update(cx, |e, cx| e.shift(shift(&["1.txt", "2.txt"]), cx))
            .detach();
        cx.run_until_parked();
        assert!(disk.exists("C:\\b\\1.txt") && disk.exists("C:\\b\\2.txt"));
        undo_now(cx, &explorer, None);
        assert!(disk.exists("C:\\a\\1.txt") && !disk.exists("C:\\b\\1.txt"));
        // Something else has the name by now.
        disk.folder("C:\\b", vec![file("C:\\b", "2.txt", 9, 1)]);
        let told = told_by(cx, &explorer);
        redo_now(cx, &explorer);
        assert!(
            matches!(told.borrow().as_slice(), [OpNotice::RedoFailed { message, .. }] if message.starts_with("2.txt: ")),
            "{told:?}"
        );
        assert!(disk.exists("C:\\b\\1.txt") && disk.exists("C:\\a\\2.txt"));
        undo_now(cx, &explorer, None);
        assert!(disk.exists("C:\\a\\1.txt") && disk.exists("C:\\b\\2.txt"));
    }

    #[gpui_kit::test]
    fn a_name_that_was_skipped_when_done_again_is_said(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _) = explorer_in_a(cx);
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "1.txt", 1, 1), file("C:\\a", "2.txt", 1, 1)],
        );
        disk.folder("C:\\b", Vec::new());
        let op = FileOp::Move {
            sources: vec!["C:\\a\\1.txt".into(), "C:\\a\\2.txt".into()],
            dest: "C:\\b".into(),
        };
        explorer.update(cx, |_, cx| Explorer::file_op(op, cx)).detach();
        cx.run_until_parked();
        undo_now(cx, &explorer, None);
        disk.folder("C:\\b", vec![file("C:\\b", "2.txt", 9, 1)]);
        let told = told_by(cx, &explorer);
        redo_now(cx, &explorer);
        assert!(
            matches!(told.borrow().as_slice(), [OpNotice::RedoFailed { .. }]),
            "{told:?}"
        );
        undo_now(cx, &explorer, None);
        assert!(disk.exists("C:\\a\\1.txt") && disk.exists("C:\\a\\2.txt"));
    }
}
