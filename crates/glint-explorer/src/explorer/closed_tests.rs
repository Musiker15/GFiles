//! Headless tests of closed groups (`closed.rs`).

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use gpui_kit::{Entity, TestAppContext};
use std::path::{Path, PathBuf};

const DIR: &str = "C:\\d";
const OTHER: &str = "C:\\o";

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Rig {}

/// `C:\d` with a folder, two texts and two pictures, grouped by kind, and `C:\o` with the same.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, _) = explorer_on_disk(cx);
    disk.folder("C:\\", vec![folder("C:\\", "d"), folder("C:\\", "o")]);
    let rig = Rig { explorer, disk };
    for dir in [DIR, OTHER] {
        rig.fill(dir, &[]);
    }
    rig.go(cx, DIR);
    rig.run(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    rig
}

impl Rig {
    /// A folder, two texts and two pictures, and files named `more`.
    fn fill(&self, dir: &str, more: &[&str]) {
        let files = ["a.txt", "b.jpg", "c.txt", "d.jpg"];
        let files = files.iter().chain(more).map(|name| file(dir, name, 1, 1));
        self.disk
            .folder(dir, [folder(dir, "sub")].into_iter().chain(files).collect());
    }

    fn names(&self, cx: &TestAppContext) -> Vec<String> {
        tab_names(&self.explorer, cx)
    }

    /// The group that `name` is in.
    fn group_of(&self, cx: &TestAppContext, name: &str) -> usize {
        self.read(cx, |e| {
            let rows = &e.active_tab().expect("a tab").rows;
            let heads = rows.groups().expect("groups").headers.len();
            (0..heads)
                .find(|&group| rows.of_group(group).iter().any(|entry| entry.name == name))
                .expect("its group")
        })
    }

    fn close(&self, cx: &mut TestAppContext, name: &str, close: bool) {
        let group = self.group_of(cx, name);
        self.run(cx, |e, cx| e.close_group(group, close, cx));
    }

    fn select_all(&self, cx: &mut TestAppContext) {
        self.run(cx, |e, cx| {
            let rows = e.active_tab().expect("a tab").rows.clone();
            e.select_all(&rows, cx);
        });
    }

    fn selected(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            let mut names: Vec<String> = tab
                .selection
                .iter()
                .map(|path| glint_model::paths::into_text(path.file_name().expect("a name")))
                .collect();
            names.sort();
            names
        })
    }
}

#[gpui_kit::test]
fn nothing_in_a_closed_group_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.select_all(cx);
    assert_eq!(rig.selected(cx).len(), 5);
    rig.close(cx, "a.txt", true);
    assert_eq!(rig.selected(cx), ["b.jpg", "d.jpg", "sub"], "they leave the selection");
    rig.select_all(cx);
    assert_eq!(rig.selected(cx), ["b.jpg", "d.jpg", "sub"], "nor does Ctrl+A take them");
    // Nor does its head, whether other rows come after it or not.
    rig.close(cx, "sub", true);
    for name in ["a.txt", "sub"] {
        let group = rig.group_of(cx, name);
        rig.run(cx, |e, cx| {
            let rows = e.active_tab().expect("a tab").rows.clone();
            e.select_group(&rows, group, false, cx);
        });
        assert_eq!(rig.selected(cx), ["b.jpg", "d.jpg"], "{name}");
    }
    rig.close(cx, "sub", false);
    rig.select_all(cx);
    rig.close(cx, "a.txt", false);
    assert_eq!(rig.selected(cx), ["b.jpg", "d.jpg", "sub"], "nor are they as it opens");
    // The keyboard was on one that goes.
    rig.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\d\\a.txt")), cx));
    rig.close(cx, "a.txt", true);
    rig.read(cx, |e| {
        let selection = &e.active_tab().expect("a tab").selection;
        assert!(selection.is_empty() && selection.focus().is_none() && selection.anchor().is_none());
    });
}

#[gpui_kit::test]
fn each_folder_keeps_its_closed_groups_while_the_tab_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.run(cx, |e, cx| e.close_groups(true, cx));
    assert_eq!(rig.names(cx), [] as [String; 0]);
    rig.close(cx, "sub", false);
    assert_eq!(rig.names(cx), ["sub"]);
    // Read again, and with something new in it.
    rig.fill(DIR, &["e.txt"]);
    rig.run(cx, |e, cx| e.reload(None, cx).detach());
    assert_eq!(rig.names(cx), ["sub"]);
    rig.go(cx, OTHER);
    assert_eq!(rig.names(cx).len(), 5, "another folder has its own");
    rig.go(cx, DIR);
    assert_eq!(rig.names(cx), ["sub"]);
    // Grouped another way they are other groups.
    rig.run(cx, |e, cx| e.set_group(GroupBy::Name, cx));
    assert_eq!(rig.names(cx).len(), 6);
    rig.run(cx, |e, cx| e.set_group(GroupBy::None, cx));
    assert_eq!(rig.names(cx).len(), 6);
    rig.run(cx, |e, cx| e.set_group(GroupBy::Kind, cx));
    assert_eq!(rig.names(cx), ["sub"]);
    rig.run(cx, |e, cx| e.close_groups(false, cx));
    assert_eq!(rig.names(cx).len(), 6);
    // Another tab shows them all.
    rig.run(cx, |e, cx| e.close_groups(true, cx));
    rig.run(cx, |e, cx| {
        e.new_tab(Some(Location::parse(DIR)), cx);
    });
    assert_eq!(rig.names(cx).len(), 6);
}

#[gpui_kit::test]
fn what_was_just_made_opens_its_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    rig.run(cx, |e, cx| e.close_groups(true, cx));
    rig.run(cx, |e, cx| e.new_folders(&[PathBuf::from("made")], cx).detach());
    assert_eq!(rig.names(cx), ["made", "sub"], "the others stay closed");
    assert_eq!(rig.selected(cx), ["made"]);
}

#[gpui_kit::test]
fn frozen_with_a_closed_group_the_order_stays_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let down = glint_model::entries::Sort {
        key: glint_model::entries::SortKey::Name,
        desc: true,
    };
    rig.run(cx, |e, cx| e.set_sort(down, cx));
    let before = rig.names(cx);
    rig.close(cx, "a.txt", true);
    rig.run(cx, |e, cx| e.set_frozen(None, true, cx));
    rig.close(cx, "a.txt", false);
    assert_eq!(rig.names(cx), before);
}
