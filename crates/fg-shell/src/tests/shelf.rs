//! The Shelf: what comes onto it, what is done with it, and that the files themselves stay.

use super::commands::choose_in_palette;
use super::drops::Dragging;
use super::menu::{choose, right_click};
use super::pairs::{act, two_folders};
use super::*;
use glint_explorer::explorer::JobKind;
use glint_views::drops::STARTED;
use gpui_kit::{Modifiers, MouseButton};
use std::path::PathBuf;

fn held(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| e.basket().to_vec())
}

fn put(visual: &mut VisualTestContext, names: &[&str]) {
    let paths = names.iter().map(|name| format!("C:\\x\\{name}")).collect();
    act(visual, |e, cx| e.add_to_basket(paths, cx));
    frame(visual);
}

fn item(visual: &mut VisualTestContext, at: usize) -> Point<Pixels> {
    testing::by_id(visual, ("fg-shelf-item", at)).bounds().center()
}

fn there(visual: &mut VisualTestContext) -> bool {
    testing::has_id(visual, "fg-shelf")
}

#[gpui_kit::test]
fn the_shelf_keeps_the_selection_of_any_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "end");
    press(&mut visual, "alt-shift-b");
    assert_eq!(testing::notices(&mut visual), 1, "it isn't seen, so it is said");
    assert!(!there(&mut visual));
    press(&mut visual, "alt-b");
    assert_eq!(held(&mut visual), ["C:\\x\\beta.md"]);
    let shelf = testing::by_id(&mut visual, "fg-shelf").bounds();
    let page = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
    assert!(page.right() <= shelf.left(), "{page:?} {shelf:?}");
    // It has the keyboard. Delete takes away only from it, and what the list would do with a key it doesn't.
    for key in ["down", "shift-delete", "f2", "delete"] {
        press(&mut visual, key);
    }
    assert!(held(&mut visual).is_empty() && disk.exists("C:\\x\\beta.md"));
    press(&mut visual, "escape");
    press(&mut visual, "home");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1, "the files have it");
    press(&mut visual, "alt-b");
    assert!(!there(&mut visual));
}

#[gpui_kit::test]
fn files_dropped_on_the_shelf_stay_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "alt-b");
    let at = testing::by_id(&mut visual, "fg-shelf").bounds().center();
    let files = ["C:\\x\\alpha.txt", "C:\\x\\docs"];
    let dragging = Dragging::over(&mut visual, &files, at);
    assert!(dragging.taken());
    dragging.drop(&mut visual, at, None);
    assert_eq!(held(&mut visual), files);
    assert!(disk.exists(files[0]));
    let again = Dragging::over(&mut visual, &files[..1], at);
    assert!(!again.taken(), "it is on it");
}

#[gpui_kit::test]
fn what_is_selected_on_it_is_dragged_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "alt-b");
    put(&mut visual, &["alpha.txt", "beta.md", "docs"]);
    let first = item(&mut visual, 0);
    assert!(testing::drags_out(&mut visual, first));
    STARTED.with(|started| started.borrow_mut().clear());
    let none = Modifiers::default();
    let (first, last) = (item(&mut visual, 0), item(&mut visual, 2));
    visual.simulate_click(first, none);
    visual.simulate_click(last, Modifiers::control());
    visual.simulate_mouse_down(first, MouseButton::Left, none);
    visual.simulate_mouse_move(first + point(px(30.), px(0.)), MouseButton::Left, none);
    frame(&mut visual);
    let dragged: Vec<Vec<PathBuf>> =
        STARTED.with(|started| started.borrow().iter().map(|(paths, _)| paths.clone()).collect());
    assert_eq!(dragged, [["C:\\x\\alpha.txt", "C:\\x\\docs"].map(PathBuf::from)]);
}

#[gpui_kit::test]
fn its_menu_deletes_the_files_and_lets_go_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "alt-b");
    put(&mut visual, &["alpha.txt", "beta.md"]);
    let at = item(&mut visual, 1);
    right_click(&mut visual, at);
    choose(&mut visual, "Delete");
    frame(&mut visual);
    assert!(!disk.exists("C:\\x\\beta.md") && disk.exists("C:\\x\\alpha.txt"));
    assert_eq!(held(&mut visual), ["C:\\x\\alpha.txt"]);
}

#[gpui_kit::test]
fn everything_on_it_can_come_to_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\y");
    put(&mut visual, &["beta.md"]);
    choose_in_palette(&mut visual, "Shelf: move everything here");
    // It goes through the queue, and leaves the Shelf once it has arrived.
    let queued = disk.queued();
    let (kind, sources, dest, _) = &queued[0];
    assert_eq!((*kind, dest.as_path()), (JobKind::Move, Path::new("C:\\y")));
    assert_eq!(sources, &[PathBuf::from("C:\\x\\beta.md")]);
}

#[gpui_kit::test]
fn a_window_without_room_has_no_shelf(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "alt-b");
    visual.simulate_resize(size(px(600.), px(600.)));
    frame(&mut visual);
    assert!(!there(&mut visual));
    visual.simulate_resize(size(px(1200.), px(600.)));
    frame(&mut visual);
    assert!(there(&mut visual));
}

/// The list behind it has a selection of its own, and keys that delete.
#[gpui_kit::test]
fn a_click_on_it_takes_the_keyboard_from_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    press(&mut visual, "alt-b");
    put(&mut visual, &["beta.md", "docs"]);
    let selected = |visual: &mut VisualTestContext| {
        act(visual, |e, cx| e.select_only(Some("C:\\x\\alpha.txt".as_ref()), cx));
        let row = testing::by_id(visual, ("file-row", 1usize)).bounds().center();
        visual.simulate_click(row, Modifiers::default());
        frame(visual);
        assert_eq!(read(visual, |e| e.selected_paths().len()), 1);
    };
    for keys in [["delete", "shift-delete"], ["ctrl-x", "delete"]] {
        selected(&mut visual);
        let at = item(&mut visual, 0);
        visual.simulate_click(at, Modifiers::default());
        frame(&mut visual);
        for key in keys {
            press(&mut visual, key);
        }
    }
    assert_eq!(held(&mut visual), [""; 0]);
    for name in ["alpha.txt", "beta.md", "docs"] {
        assert!(disk.exists(&format!("C:\\x\\{name}")), "{name}");
    }
}

#[gpui_kit::test]
fn enter_on_its_buttons_does_only_what_they_say(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    let mut visual = open(cx, &disk, "C:\\y");
    press(&mut visual, "alt-b");
    put(&mut visual, &["beta.md"]);
    press(&mut visual, "down");
    visual.update(|window, cx| {
        while !window.find("fg-shelf-clear").focused().unwrap_or(false) {
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    press(&mut visual, "enter");
    assert_eq!(shown(&mut visual), "C:\\y");
}
