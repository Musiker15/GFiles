//! What GFiles' rules make of a folder's files, done as one step of Undo: some are moved or get another name, others
//! go to the Recycle Bin.

use super::model::{Explorer, Prefs, mover};
use super::ops::{done_before, marks_left, way_back};
use super::ops_types::{Confirmation, Deleting, FileOp, MoveItem, OpNotice, Performed, Working};
use super::types::{ExplorerEvent, Notice};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::shift::Shift;
use gpui_kit::{Context, Task};
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;

/// What becomes of some files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidy {
    /// Where each file is, and where it goes, on any drive. The folder has to be there, and nothing in that place: else
    /// the file stays.
    pub moves: Vec<(PathBuf, PathBuf)>,
    /// Those that go to the Recycle Bin.
    pub recycle: Vec<PathBuf>,
}

/// What became of a [`Tidy`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidied {
    /// How many files went where they were to go.
    pub done: usize,
    /// Those that stayed, and why, where Windows says so.
    pub left: Vec<(PathBuf, String)>,
}

impl Explorer {
    /// Does all of `tidy`, as far as it can be done, and offers to take it back.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn tidy(&mut self, tidy: Tidy, cx: &mut Context<Self>) -> Task<Tidied> {
        let Tidy { moves, recycle } = tidy;
        let all: Vec<PathBuf> = moves
            .iter()
            .map(|(from, _)| from.clone())
            .chain(recycle.clone())
            .collect();
        if all.is_empty() {
            return Task::ready(Tidied::default());
        }
        let mover = Prefs::one(cx, mover);
        let busy = self.begin_busy(Working::Moving(all.len()), cx);
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let mut went = HashSet::new();
            let mut why = Vec::new();
            // Taken back from its end.
            let mut back = Vec::new();
            let mut ops: Vec<(FileOp, Performed)> = Vec::new();
            let mut uncarried = Vec::new();
            let mut elsewhere = Vec::new();
            if !moves.is_empty() {
                // No folder is made: the place of one that isn't there can be that of one that is only closed.
                let shift = Shift {
                    make: Vec::new(),
                    moves: moves.clone(),
                    remove: Vec::new(),
                };
                match source.shift(shift).await {
                    Ok(done) => {
                        went.extend(done.back.moves.iter().map(|(_, was)| was.clone()));
                        if done.back != Shift::default() {
                            back.push(UndoAction::Shift(done.back));
                        }
                        uncarried = done.uncarried;
                        for (path, error) in done.failed {
                            if error.kind() == io::ErrorKind::CrossesDevices {
                                elsewhere.push(path);
                            } else {
                                why.push((
                                    path,
                                    crate::i18n::os_reason(&error).unwrap_or_else(|| error.to_string()),
                                ));
                            }
                        }
                    }
                    Err(error) => why.extend(all.iter().map(|path| (path.clone(), error.to_string()))),
                }
            }
            // A name alone doesn't bring a file to another drive.
            let across = across(&moves, &elsewhere);
            let deletes = (!recycle.is_empty()).then_some(FileOp::Delete {
                paths: recycle,
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            });
            // What takes long comes last: until then a file could become another one.
            for op in deletes.into_iter().chain(across) {
                let performed = match source.file_op(op.clone(), mover).await {
                    Ok(performed) => performed,
                    Err(error) => {
                        // Those of them that went are told of by where they are.
                        why.extend(files_of(&op).map(|path| (path, error.to_string())));
                        done_before(&error)
                    }
                };
                back.extend(way_back(&op, &performed));
                went.extend(
                    performed
                        .items
                        .iter()
                        .filter(|item| item.to.is_some())
                        .map(|item| item.from.clone()),
                );
                ops.push((op, performed));
            }
            let done = all.iter().filter(|path| went.contains(*path)).count();
            // Each that stayed is told once, with Windows' reason if there is one.
            let reason = |path: &PathBuf| why.iter().find(|(own, _)| own == path).map(|(_, why)| why.clone());
            let left = all
                .iter()
                .filter(|path| !went.contains(*path))
                .map(|path| (path.clone(), reason(path).unwrap_or_default()))
                .collect();
            uncarried.extend(
                ops.iter()
                    .flat_map(|(_, performed)| performed.uncarried.iter().cloned()),
            );
            let said = marks_left(&uncarried);
            this.update(cx, |this, cx| {
                this.end_busy(busy, cx);
                this.tidied(done, back, &ops, cx);
                if let Some(said) = said {
                    cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
                }
            })
            .ok();
            Tidied { done, left }
        })
    }

    /// Follows what went, offers to take it back and reads the folders again. `done` files went, by `ops` among others,
    /// and `back` takes it back.
    fn tidied(&mut self, done: usize, back: Vec<UndoAction>, ops: &[(FileOp, Performed)], cx: &mut Context<Self>) {
        for moved in back.iter().flat_map(UndoAction::moved) {
            self.take_along(&moved, cx);
        }
        for (op, performed) in ops {
            self.follow(op, performed, cx);
        }
        if done > 0 {
            let undo = self.remember_undo(UndoWhat::Rules(done), UndoAction::Sequence(back), cx);
            cx.emit(ExplorerEvent::Operation(OpNotice::Tidied { count: done, undo }));
        }
        self.reload(None, cx).detach();
        self.reload_recycle_bins(cx);
    }
}

/// Those of `moves` whose file is among `elsewhere`, for Windows to carry to another drive.
fn across(moves: &[(PathBuf, PathBuf)], elsewhere: &[PathBuf]) -> Option<FileOp> {
    let items: Vec<MoveItem> = moves
        .iter()
        .filter(|(from, _)| elsewhere.contains(from))
        .filter_map(|(from, to)| MoveItem::back(to, from.clone()))
        .collect();
    (!items.is_empty()).then_some(FileOp::MoveBack { items })
}

/// The files that `op`, one of those above, is for.
fn files_of(op: &FileOp) -> impl Iterator<Item = PathBuf> {
    let files = match op {
        FileOp::MoveBack { items } => items.iter().map(|item| item.path.clone()).collect(),
        FileOp::Delete { paths, .. } => paths.clone(),
        _ => Vec::new(),
    };
    files.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::*;
    use crate::testing;
    use gpui_kit::{Entity, TestAppContext};
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Rig {
        explorer: Entity<Explorer>,
        disk: FakeDisk,
        events: Rc<RefCell<Vec<ExplorerEvent>>>,
    }

    impl ExplorerRig for Rig {
        fn explorer(&self) -> &Entity<Explorer> {
            &self.explorer
        }
    }

    impl EventRig for Rig {
        fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
            &self.events
        }
    }

    fn rig(cx: &mut TestAppContext) -> Rig {
        let (explorer, disk, events) = explorer_on_disk(cx);
        disk.folder("C:\\", vec![folder("C:\\", "Down"), folder("C:\\", "Docs")]);
        let sizes = [("a.txt", 1), ("b.txt", 2), ("c.txt", 3), ("d.txt", 400)];
        let files = sizes.map(|(name, size)| file("C:\\Down", name, size, 1));
        disk.folder("C:\\Down", files.to_vec());
        disk.folder("C:\\Docs", vec![file("C:\\Docs", "taken.txt", 9, 1)]);
        disk.folder("D:\\", vec![folder("D:\\", "Far")]);
        disk.folder("D:\\Far", Vec::new());
        Rig { explorer, disk, events }
    }

    fn tidy(moves: &[(&str, &str)], recycle: &[&str]) -> Tidy {
        let own = |name: &str| PathBuf::from("C:\\Down").join(name);
        Tidy {
            moves: moves.iter().map(|(from, to)| (own(from), to.into())).collect(),
            recycle: recycle.iter().map(|name| own(name)).collect(),
        }
    }

    fn there(rig: &Rig) -> Vec<bool> {
        let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
        names
            .iter()
            .map(|name| rig.disk.exists(&format!("C:\\Down\\{name}")))
            .collect()
    }

    #[gpui_kit::test]
    fn all_that_rules_do_is_one_step_of_undo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        let work = tidy(
            &[
                ("a.txt", "C:\\Docs\\a.txt"),
                ("b.txt", "D:\\Far\\b (2).txt"),
                ("c.txt", "C:\\Down\\Named c.txt"),
            ],
            &["d.txt"],
        );
        let done = rig.task(cx, |e, cx| e.tidy(work, cx));
        assert_eq!(
            done,
            Tidied {
                done: 4,
                left: Vec::new()
            }
        );
        assert_eq!(there(&rig), [false; 4]);
        for path in ["C:\\Docs\\a.txt", "D:\\Far\\b (2).txt", "C:\\Down\\Named c.txt"] {
            assert!(rig.disk.exists(path), "{path}");
        }
        assert_eq!(rig.disk.bin_names(), ["d.txt"]);
        let (undo, what) = rig.next_undo(cx).expect("a step");
        assert_eq!(what, UndoWhat::Rules(4));
        assert_eq!(rig.operations(), [OpNotice::Tidied { count: 4, undo }]);
        rig.task(cx, |e, cx| e.undo(None, cx));
        assert_eq!(there(&rig), [true; 4]);
        assert_eq!(rig.disk.bin_names(), Vec::<String>::new());
        assert_eq!(rig.next_undo(cx), None);
    }

    #[gpui_kit::test]
    fn what_stays_is_told_and_the_rest_goes(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        rig.disk.set_bin_limit(150);
        let work = tidy(
            &[
                ("a.txt", "C:\\Docs\\taken.txt"),
                ("b.txt", "C:\\Docs\\b.txt"),
                ("c.txt", "C:\\Gone\\c.txt"),
            ],
            &["d.txt"],
        );
        let done = rig.task(cx, |e, cx| e.tidy(work, cx));
        assert_eq!(done.done, 1, "{done:?}");
        let left: Vec<_> = done
            .left
            .iter()
            .filter_map(|(path, _)| path.file_name()?.to_str())
            .collect();
        assert_eq!(left, ["a.txt", "c.txt", "d.txt"]);
        assert!(!rig.disk.exists("C:\\Gone"), "no folder is made");
        assert!(done.left.iter().all(|(_, why)| !why.is_empty()), "{done:?}");
        assert_eq!(there(&rig), [true, false, true, true]);
        rig.task(cx, |e, cx| e.undo(None, cx));
        assert_eq!(there(&rig), [true; 4]);
        // Nothing done is nothing to take back.
        let work = tidy(&[("a.txt", "C:\\Docs\\taken.txt")], &[]);
        rig.task(cx, |e, cx| e.tidy(work, cx));
        assert_eq!(rig.next_undo(cx), None);
        assert_eq!(rig.task(cx, |e, cx| e.tidy(Tidy::default(), cx)), Tidied::default());
    }

    /// What rules did with one file has nothing to do with the next.
    #[gpui_kit::test]
    fn undo_goes_on_where_one_part_cannot_be_taken_back(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        let work = tidy(&[("a.txt", "C:\\Docs\\a.txt"), ("b.txt", "D:\\Far\\b.txt")], &[]);
        assert_eq!(rig.task(cx, |e, cx| e.tidy(work, cx)).done, 2);
        rig.disk.folder("D:\\Far", Vec::new());
        rig.task(cx, |e, cx| e.undo(None, cx));
        assert_eq!(there(&rig), [true, false, true, true]);
    }
}
