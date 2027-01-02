//! Headless tests of the tree (`tree.rs`): folders that open in place.

use super::fake::*;
use super::tab::Selection;
use super::*;
use glint_kit::testing;
use glint_model::entries::{Sort, SortKey};
use glint_model::location::Location;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

const TOP: &str = "C:\\t";
const DOCS: &str = "C:\\t\\docs";
const OLD: &str = "C:\\t\\docs\\old";
const PICS: &str = "C:\\t\\pics";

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

impl GoSettles for Rig {}

/// `C:\t` shown as a tree: `docs` (with `old` and two files in it), `pics` (with a picture) and a file.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "t")]);
    disk.folder(
        TOP,
        vec![folder(TOP, "docs"), folder(TOP, "pics"), file(TOP, "z.txt", 5, 1)],
    );
    disk.folder(
        DOCS,
        vec![
            folder(DOCS, "old"),
            file(DOCS, "a.txt", 1, 1),
            file(DOCS, "b.txt", 9, 1),
        ],
    );
    disk.folder(OLD, vec![file(OLD, "deep.txt", 1, 1)]);
    disk.folder(PICS, vec![file(PICS, "sun.jpg", 1, 1)]);
    let rig = Rig { explorer, disk, events };
    assert!(rig.go(cx, TOP));
    rig.run(cx, |e, cx| e.set_view(ViewMode::Tree, None, cx));
    rig
}

impl Rig {
    fn toggle(&self, cx: &mut TestAppContext, path: &str) {
        self.run(cx, |e, cx| {
            let tab = e.active_tab_id();
            e.toggle_branch(tab, Path::new(path), cx);
        });
    }

    /// The rows, each indented by a dot for every folder it is in.
    fn tree(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            let row = |i| format!("{}{}", ".".repeat(rows.depth(i)), rows.get(i).expect("a row").name);
            (0..rows.len()).map(row).collect()
        })
    }
}

#[gpui_kit::test]
fn a_folder_opens_under_its_own_row_and_closes_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    assert_eq!(r.tree(cx), ["docs", "pics", "z.txt"]);
    r.toggle(cx, DOCS);
    assert_eq!(r.tree(cx), ["docs", ".old", ".a.txt", ".b.txt", "pics", "z.txt"]);
    r.toggle(cx, OLD);
    r.toggle(cx, PICS);
    assert_eq!(
        r.tree(cx),
        [
            "docs",
            ".old",
            "..deep.txt",
            ".a.txt",
            ".b.txt",
            "pics",
            ".sun.jpg",
            "z.txt"
        ]
    );
    assert_eq!(r.path(cx), TOP, "the tab stays where it is");
    let parents: Vec<_> = r.read(cx, |e| {
        let rows = &e.active_tab().expect("a tab").rows;
        (0..rows.len()).map(|i| rows.parent_row(i)).collect()
    });
    assert_eq!(parents, [None, Some(0), Some(1), Some(0), Some(0), None, Some(5), None]);
    // What is open further down goes with the folder.
    r.toggle(cx, DOCS);
    assert_eq!(r.tree(cx), ["docs", "pics", ".sun.jpg", "z.txt"]);
}

#[gpui_kit::test]
fn each_level_is_sorted_and_narrowed_by_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.toggle(cx, OLD);
    let by_size = Sort {
        key: SortKey::Size,
        desc: true,
    };
    r.run(cx, |e, cx| e.set_sort(by_size, cx));
    let tree = r.tree(cx);
    let at = |name: &str| tree.iter().position(|row| row == name).expect("a row");
    assert!(at(".b.txt") < at(".a.txt"), "{tree:?}");
    assert_eq!(at("..deep.txt"), at(".old") + 1, "{tree:?}");
    // The folders on the way to a match stay; the others go.
    r.run(cx, |e, cx| e.set_filter("deep", None, cx));
    assert_eq!(r.tree(cx), ["docs", ".old", "..deep.txt"]);
    r.run(cx, |e, cx| e.set_filter("pics", None, cx));
    assert_eq!(r.tree(cx), ["pics"]);
}

#[gpui_kit::test]
fn a_folder_that_closes_takes_the_selection_out_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\t\\docs\\b.txt")), cx));
    r.toggle(cx, DOCS);
    assert_eq!(r.selected(cx), ["docs"]);
    // One that isn't in it stays.
    r.toggle(cx, DOCS);
    r.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\t\\z.txt")), cx));
    r.toggle(cx, DOCS);
    assert_eq!(r.selected(cx), ["z.txt"]);
}

#[gpui_kit::test]
fn an_open_folder_is_watched_and_read_again_when_it_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    assert!(r.disk.watched().contains(&DOCS.into()), "{:?}", r.disk.watched());
    r.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\t\\docs\\a.txt")), cx));
    r.disk
        .folder(DOCS, vec![file(DOCS, "a.txt", 1, 1), file(DOCS, "new.txt", 1, 1)]);
    r.run(cx, |e, cx| e.reload_folder(DOCS, cx));
    assert_eq!(r.tree(cx), ["docs", ".a.txt", ".new.txt", "pics", "z.txt"]);
    assert_eq!(r.selected(cx), ["a.txt"], "it is still there");
    r.disk.folder(DOCS, vec![file(DOCS, "new.txt", 1, 1)]);
    r.run(cx, |e, cx| e.reload_folder(DOCS, cx));
    assert!(r.selected(cx).is_empty(), "it is gone");
    // The folder around it is read again: what is open in it stays open, and selected.
    r.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\t\\docs\\new.txt")), cx));
    r.run(cx, |e, cx| e.reload_folder(TOP, cx));
    assert_eq!(r.tree(cx), ["docs", ".new.txt", "pics", "z.txt"]);
    assert_eq!(r.selected(cx), ["new.txt"]);
    // Closed, or shown as a list, it isn't watched.
    r.toggle(cx, DOCS);
    assert!(!r.disk.watched().contains(&DOCS.into()));
    r.toggle(cx, DOCS);
    r.run(cx, |e, cx| e.set_view(ViewMode::List, None, cx));
    assert!(!r.disk.watched().contains(&DOCS.into()));
    assert_eq!(r.tree(cx), ["docs", "pics", "z.txt"]);
}

#[gpui_kit::test]
fn a_folder_deleted_on_disk_leaves_the_tree(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.disk.remove(DOCS);
    r.disk.folder(TOP, vec![folder(TOP, "pics"), file(TOP, "z.txt", 5, 1)]);
    r.run(cx, |e, cx| e.reload_folder(TOP, cx));
    assert_eq!(r.tree(cx), ["pics", "z.txt"]);
    let open = r.read(cx, |e| e.active_tab().expect("a tab").has_branch(Path::new(DOCS)));
    assert!(!open);
}

#[gpui_kit::test]
fn an_item_further_down_is_renamed_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    let renamed = r.task(cx, |e, cx| {
        e.begin_rename(Some(Path::new("C:\\t\\docs\\b.txt")), cx);
        e.commit_rename("c.txt", cx)
    });
    assert!(renamed);
    assert_eq!(r.tree(cx), ["docs", ".old", ".a.txt", ".c.txt", "pics", "z.txt"]);
    assert_eq!(r.selected(cx), ["c.txt"]);
}

#[gpui_kit::test]
fn what_was_open_is_open_again_on_the_way_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    assert!(r.go(cx, PICS));
    assert_eq!(r.tree(cx), ["sun.jpg"]);
    assert!(r.task(cx, Explorer::go_back));
    cx.run_until_parked();
    assert_eq!(r.tree(cx), ["docs", ".old", ".a.txt", ".b.txt", "pics", "z.txt"]);
}

#[gpui_kit::test]
fn a_folder_that_cannot_be_read_says_so_and_stays_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.deny(DOCS);
    r.toggle(cx, DOCS);
    assert_eq!(r.tree(cx), ["docs", "pics", "z.txt"]);
    let said = r
        .events()
        .iter()
        .any(|event| matches!(event, ExplorerEvent::Notice(Notice::CannotOpen { path, .. }) if path == DOCS));
    assert!(said, "{:?}", r.events());
    let open = r.read(cx, |e| e.active_tab().expect("a tab").has_branch(Path::new(DOCS)));
    assert!(!open);
}

#[gpui_kit::test]
fn a_search_has_no_tree_and_leaves_it_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.task(cx, |e, cx| {
        e.set_filter("deep", None, cx);
        e.run_find("deep", &Wider::default(), cx)
    });
    assert_eq!(r.tree(cx), ["deep.txt"]);
    r.run(cx, |e, cx| {
        let tab = e.active_tab_id();
        e.clear_find_in(tab, cx);
    });
    assert_eq!(r.tree(cx), ["docs", ".old", ".a.txt", ".b.txt", "pics", "z.txt"]);
}

#[gpui_kit::test]
fn a_late_answer_of_a_folder_closed_meanwhile_is_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let gate = r.disk.hold(DOCS);
    r.toggle(cx, DOCS);
    assert_eq!(r.tree(cx), ["docs", "pics", "z.txt"]);
    r.toggle(cx, DOCS);
    gate.close();
    cx.run_until_parked();
    assert_eq!(r.tree(cx), ["docs", "pics", "z.txt"]);
}

#[gpui_kit::test]
fn what_is_in_a_selected_folder_is_not_taken_a_second_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.toggle(cx, OLD);
    r.run(cx, |e, cx| {
        let rows = e.active_tab().expect("a tab").rows.clone();
        e.select_all(&rows, cx);
    });
    let taken = |r: &Rig, cx: &TestAppContext| r.read(cx, Explorer::selected_paths);
    assert_eq!(taken(&r, cx), [DOCS, PICS, "C:\\t\\z.txt"].map(PathBuf::from));
    // Without their folder, they are taken themselves.
    r.run(cx, |e, cx| {
        let two = ["C:\\t\\docs\\old", "C:\\t\\docs\\old\\deep.txt", "C:\\t\\docs\\b.txt"];
        let selection = Selection {
            paths: Arc::new(two.iter().map(Path::new).collect()),
            anchor: None,
            focus: None,
        };
        let tab = e.active_tab_id();
        e.apply_selection(tab, selection, cx);
    });
    assert_eq!(taken(&r, cx), [OLD, "C:\\t\\docs\\b.txt"].map(PathBuf::from));
}

#[gpui_kit::test]
fn an_old_link_to_the_folder_it_is_in_opens_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    // As Windows' own "Application Data": nobody may list it, so what it points to is read, with the paths there.
    r.disk.folder(
        DOCS,
        vec![folder(TOP, "docs"), folder(TOP, "pics"), file(TOP, "z.txt", 5, 1)],
    );
    r.toggle(cx, DOCS);
    assert_eq!(r.tree(cx), ["docs", ".docs", ".pics", ".z.txt", "pics", "z.txt"]);
    let inner = r.read(cx, |e| {
        e.active_tab()
            .and_then(|tab| tab.rows.get(3))
            .map(|row| row.path.clone())
    });
    assert_eq!(inner, Some(PathBuf::from("C:\\t\\docs\\z.txt")));
}

#[gpui_kit::test]
fn several_items_are_renamed_without_what_is_in_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    let asked = |r: &Rig| {
        let mut asked = r.events().into_iter().filter_map(|event| match event {
            ExplorerEvent::BatchRename(paths) => Some(paths),
            _ => None,
        });
        asked.next_back().unwrap_or_default()
    };
    r.run(cx, Explorer::batch_rename_folder);
    assert_eq!(asked(&r), [DOCS, PICS, "C:\\t\\z.txt"]);
    r.run(cx, |e, cx| {
        let rows = e.active_tab().expect("a tab").rows.clone();
        e.select_all(&rows, cx);
        e.begin_rename(None, cx);
    });
    assert_eq!(asked(&r), [DOCS, PICS, "C:\\t\\z.txt"]);
}

#[gpui_kit::test]
fn the_row_after_a_deleted_folder_is_none_of_those_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    let beside = |r: &Rig, cx: &mut TestAppContext, paths: &[&str]| {
        let chosen = Selection::of(paths.iter().map(Path::new));
        r.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            rows.beside(&chosen).map(|row| row.name.clone())
        })
    };
    assert_eq!(beside(&r, cx, &[DOCS]).as_deref(), Some("pics"));
    assert_eq!(beside(&r, cx, &[OLD]).as_deref(), Some("a.txt"));
    assert_eq!(beside(&r, cx, &["C:\\t\\z.txt"]).as_deref(), Some("pics"));
    assert_eq!(beside(&r, cx, &[DOCS, PICS, "C:\\t\\z.txt"]), None);
    assert_eq!(beside(&r, cx, &[]), None);
}

#[gpui_kit::test]
fn whoever_goes_on_is_not_called_back_to_a_renamed_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    let gate = r.disk.hold(DOCS);
    r.run(cx, |e, cx| {
        e.begin_rename(Some(Path::new("C:\\t\\docs\\b.txt")), cx);
        e.commit_rename("c.txt", cx).detach();
    });
    r.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\t\\z.txt")), cx));
    gate.close();
    cx.run_until_parked();
    assert_eq!(r.tree(cx), ["docs", ".old", ".a.txt", ".c.txt", "pics", "z.txt"]);
    assert_eq!(r.selected(cx), ["z.txt"]);
}

#[gpui_kit::test]
fn what_was_open_is_watched_no_longer_somewhere_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    assert!(r.go(cx, PICS));
    assert!(!r.disk.watched().contains(&DOCS.into()), "{:?}", r.disk.watched());
}

#[gpui_kit::test]
fn duplicating_puts_each_copy_beside_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    let (inside, outside) = ("C:\\t\\docs\\a.txt", "C:\\t\\z.txt");
    r.run(cx, |e, cx| e.set_selection([inside, outside], None, None, cx));
    r.task(cx, Explorer::duplicate);
    let copies = ["C:\\t\\docs\\a - Copy.txt", "C:\\t\\z - Copy.txt"];
    assert!(copies.iter().all(|copy| r.disk.exists(copy)));
    assert!(r.disk.exists(inside) && r.disk.exists(outside));
    // Those right in the folder shown are selected, and where there are none, the ones in the open branches.
    assert_eq!(r.selected(cx), ["z - Copy.txt"]);
    assert_eq!(
        r.tree(cx),
        [
            "docs",
            ".old",
            ".a - Copy.txt",
            ".a.txt",
            ".b.txt",
            "pics",
            "z - Copy.txt",
            "z.txt"
        ]
    );
    r.run(cx, |e, cx| e.set_selection([inside], None, None, cx));
    r.task(cx, Explorer::duplicate);
    assert_eq!(r.selected(cx), ["a - Copy (2).txt"]);
    // Another copy gets another name, and replaces nothing.
    r.run(cx, |e, cx| e.set_selection([outside], None, None, cx));
    r.task(cx, Explorer::duplicate);
    assert!(r.disk.exists(copies[1]) && r.disk.exists("C:\\t\\z - Copy (2).txt"));
}

#[gpui_kit::test]
fn a_copy_that_fails_stops_duplicating_and_leaves_no_step_of_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.run(cx, |e, cx| {
        e.set_selection(["C:\\t\\docs\\a.txt", "C:\\t\\z.txt"], None, None, cx);
    });
    r.disk.fail_next("The disk is full");
    r.task(cx, Explorer::duplicate);
    assert!(!r.disk.exists("C:\\t\\z - Copy.txt"), "the other folder isn't tried");
    let failed = |event: &ExplorerEvent| matches!(event, ExplorerEvent::Operation(OpNotice::Failed { .. }));
    assert_eq!(r.events().iter().filter(|event| failed(event)).count(), 1);
    assert!(r.next_undo(cx).is_none());
}

/// A folder that GFiles gives another name stays open, with those open in it, and is open on the way back too.
#[gpui_kit::test]
fn an_open_folder_that_gets_another_name_stays_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.toggle(cx, OLD);
    assert_eq!(
        r.tree(cx),
        ["docs", ".old", "..deep.txt", ".a.txt", ".b.txt", "pics", "z.txt"]
    );
    assert!(r.task(cx, |e, cx| {
        e.begin_rename(Some(Path::new(DOCS)), cx);
        e.commit_rename("notes", cx)
    }));
    let renamed = ["notes", ".old", "..deep.txt", ".a.txt", ".b.txt", "pics", "z.txt"];
    assert_eq!(r.tree(cx), renamed);
    assert!(r.go(cx, "C:\\"));
    assert!(r.go(cx, TOP));
    assert_eq!(r.tree(cx), renamed);
}

/// So does one in a tab that isn't on screen.
#[gpui_kit::test]
fn a_tree_behind_another_tab_follows_a_rename_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.toggle(cx, OLD);
    let hidden = r.read(cx, Explorer::active_tab_id);
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(TOP)), cx));
    assert_ne!(r.read(cx, Explorer::active_tab_id), hidden);
    assert!(r.task(cx, |e, cx| {
        e.begin_rename(Some(Path::new(DOCS)), cx);
        e.commit_rename("notes", cx)
    }));
    r.run(cx, |e, cx| e.activate_tab(hidden, cx));
    assert_eq!(
        r.tree(cx),
        ["notes", ".old", "..deep.txt", ".a.txt", ".b.txt", "pics", "z.txt"]
    );
}

/// What is deleted further down leaves the tree before the folder it was in is read again.
#[gpui_kit::test]
fn what_is_deleted_in_an_open_folder_leaves_the_tree_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.toggle(cx, DOCS);
    r.toggle(cx, OLD);
    let gates = [TOP, DOCS, OLD].map(|folder| r.disk.hold(folder));
    let delete = |cx: &mut TestAppContext, path: &str| {
        r.run(cx, |e, cx| {
            e.delete_paths(vec![path.into()], Deleting::ToRecycleBin, None, cx)
                .detach();
        });
    };
    delete(cx, "C:\\t\\docs\\a.txt");
    assert_eq!(r.tree(cx), ["docs", ".old", "..deep.txt", ".b.txt", "pics", "z.txt"]);
    delete(cx, OLD);
    assert_eq!(r.tree(cx), ["docs", ".b.txt", "pics", "z.txt"]);
    drop(gates);
    cx.run_until_parked();
    assert_eq!(r.tree(cx), ["docs", ".b.txt", "pics", "z.txt"]);
}
