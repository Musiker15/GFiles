//! Groups closed and opened in the window: by the arrow at their heads, by the head's menu and in the palette.

use super::commands::choose_in_palette;
use super::menu::{choose, right_click};
use super::pairs::act;
use super::*;
use glint_model::groups::GroupBy;
use glint_model::store::ViewMode;

const LAYOUTS: [ViewMode; 5] = [
    ViewMode::List,
    ViewMode::Grid,
    ViewMode::Names,
    ViewMode::Cards,
    ViewMode::Photos,
];

/// `C:\x` grouped by kind: a folder, two texts and a picture.
fn grouped(cx: &mut TestAppContext) -> VisualTestContext {
    let disk = FakeDisk::new();
    let files = ["a.txt", "b.txt", "c.png"].map(|name| file("C:\\x", name, 1, 0));
    disk.folder("C:\\x", [folder("C:\\x", "sub")].into_iter().chain(files).collect());
    let mut visual = open(cx, &disk, "C:\\x");
    act(&mut visual, |e, cx| e.set_group(GroupBy::Kind, cx));
    frame(&mut visual);
    visual
}

fn names(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| {
        let rows = &e.active_tab().expect("a tab").rows;
        rows.iter().map(|entry| entry.name.clone()).collect()
    })
}

fn selected(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.active_tab().expect("a tab").selection.len())
}

fn heads(visual: &mut VisualTestContext) -> usize {
    (0..9usize)
        .filter(|&group| testing::has_id(visual, ("file-group", group)))
        .count()
}

/// The group of the texts.
fn texts(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| {
        let rows = &e.active_tab().expect("a tab").rows;
        let heads = &rows.groups().expect("groups").headers;
        heads.iter().position(|head| head.count == 2).expect("the texts")
    })
}

#[gpui_kit::test]
fn the_arrow_of_a_head_closes_its_group_and_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = grouped(cx);
    let group = texts(&mut visual);
    for view in LAYOUTS {
        act(&mut visual, |e, cx| e.set_view(view, None, cx));
        frame(&mut visual);
        testing::click(&mut visual, ("file-group", group));
        assert_eq!(selected(&mut visual), 2, "{view:?}: the head selects the group");
        testing::click(&mut visual, ("file-group-arrow", group));
        frame(&mut visual);
        assert_eq!(names(&mut visual), ["sub", "c.png"], "{view:?}");
        assert_eq!(selected(&mut visual), 0, "{view:?}");
        assert_eq!(heads(&mut visual), 3, "{view:?}: the head stays");
        assert!(
            testing::has(&mut visual, "4 items"),
            "{view:?}: all of them are counted"
        );
        press(&mut visual, "ctrl-a");
        assert_eq!(selected(&mut visual), 2, "{view:?}");
        // Anywhere on the head of a closed one.
        testing::click(&mut visual, ("file-group", group));
        frame(&mut visual);
        assert_eq!(names(&mut visual).len(), 4, "{view:?}");
    }
}

#[gpui_kit::test]
fn all_groups_close_and_open_from_the_menu_and_the_palette(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = grouped(cx);
    for view in LAYOUTS {
        act(&mut visual, |e, cx| e.set_view(view, None, cx));
        frame(&mut visual);
        let menu = |visual: &mut VisualTestContext| {
            // The shapes of the pictures are read on another thread, and Photos is laid out anew with them.
            testing::settle(visual, "the head is drawn", |visual| {
                testing::has_id(visual, ("file-group", 0usize))
            });
            let at = testing::by_id(visual, ("file-group", 0usize)).bounds().center();
            right_click(visual, at);
        };
        menu(&mut visual);
        choose(&mut visual, "Collapse all groups");
        frame(&mut visual);
        assert_eq!(names(&mut visual), [] as [String; 0]);
        assert_eq!(heads(&mut visual), 3, "{view:?}: and it isn't an empty folder");
        assert!(!testing::has(&mut visual, "This folder is empty"), "{view:?}");
        press(&mut visual, "down");
        menu(&mut visual);
        choose(&mut visual, "Expand group");
        frame(&mut visual);
        assert_eq!(names(&mut visual), ["sub"], "{view:?}");
        choose_in_palette(&mut visual, "Expand all groups");
        frame(&mut visual);
        assert_eq!(names(&mut visual).len(), 4, "{view:?}");
    }
    choose_in_palette(&mut visual, "Collapse all groups");
    assert_eq!(names(&mut visual), [] as [String; 0]);
}
