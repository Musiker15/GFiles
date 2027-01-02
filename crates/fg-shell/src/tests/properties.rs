//! When the properties window opens, for which items, and when Windows' own is asked for.

use super::{disk, frame, open, press, read};
use crate::properties;
use fg_views::properties::when_saved;
use fg_views::sidebar::id_of;
use glint_explorer::explorer::FileOp;
use glint_explorer::explorer::fake::{FakeDisk, file};
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::*;
use glint_model::file_types::folder_icons;
use glint_model::location::Location;
use glint_views::components::menus::{self, MenuEvent};
use glint_views::testing;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// The items each open window is about.
fn about(visual: &mut VisualTestContext) -> Vec<Vec<PathBuf>> {
    visual.update(|_, cx| properties::shown(cx))
}

/// How often Windows was asked: without a real window its dialog can't come, which the window says.
fn asked_windows(visual: &mut VisualTestContext) -> usize {
    visual.update(|window, cx| window.notifications(cx).len())
}

#[gpui_kit::test]
fn properties_opens_a_window_with_the_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "down");
    press(&mut visual, "alt-enter");
    let selected = read(&mut visual, |e| e.active_tab().map(|tab| tab.location.to_path_buf()));
    assert!(selected.is_some());
    assert_eq!(cx.windows().len(), 2);
    assert_eq!(about(&mut visual), [vec![PathBuf::from("C:\\x\\docs")]]);
    assert_eq!(asked_windows(&mut visual), 0);
}

#[gpui_kit::test]
fn the_same_item_opens_no_second_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-a");
    press(&mut visual, "alt-enter");
    press(&mut visual, "alt-enter");
    assert_eq!(cx.windows().len(), 2);
    let all = ["docs", "alpha.txt", "beta.md"].map(|name| PathBuf::from("C:\\x").join(name));
    assert_eq!(about(&mut visual), [all.to_vec()], "all that is selected");
    // Closed, it can be opened again.
    let other = cx
        .windows()
        .into_iter()
        .find(|window| *window != visual.window_handle())
        .expect("open");
    other.update(cx, |_, window, _| window.remove_window()).expect("open");
    frame(&mut visual);
    assert_eq!(about(&mut visual).len(), 0);
    press(&mut visual, "alt-enter");
    assert_eq!(cx.windows().len(), 2);
}

#[gpui_kit::test]
fn without_a_selection_the_folder_is_meant(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x\\docs");
    press(&mut visual, "alt-enter");
    assert_eq!(about(&mut visual), [vec![PathBuf::from("C:\\x\\docs")]]);
}

#[gpui_kit::test]
fn alt_shift_enter_asks_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "down");
    press(&mut visual, "alt-shift-enter");
    assert_eq!(asked_windows(&mut visual), 1);
    assert_eq!(cx.windows().len(), 1);
}

#[gpui_kit::test]
fn the_recycle_bin_keeps_its_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        let bin = Location::parse(glint_model::paths::RECYCLE_BIN);
        explorer::explorer(cx).update(cx, |e, cx| e.navigate(bin, NavOptions::default(), cx));
    });
    frame(&mut visual);
    press(&mut visual, "alt-enter");
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(asked_windows(&mut visual), 0);
}

/// What has no path files are opened by is Windows' to show.
#[gpui_kit::test]
fn a_phone_is_left_to_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let phone = PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\phone");
    visual.update(|window, cx| properties::open(vec![phone], window, cx));
    frame(&mut visual);
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(asked_windows(&mut visual), 1);
}

#[gpui_kit::test]
fn the_windows_go_with_the_main_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "alt-enter");
    assert_eq!(cx.windows().len(), 2);
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

/// A file of the real disk, which the properties read, that the made up one has too, which renames it. It is gone when
/// this is dropped.
struct Real(PathBuf);

impl Real {
    fn new(disk: &FakeDisk) -> Self {
        let folder = std::env::temp_dir().join(format!("fg-shell-properties-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("made");
        std::fs::write(folder.join("a.txt"), "a").expect("written");
        let text = folder.to_str().expect("text");
        disk.folder(text, vec![file(text, "a.txt", 1, 0)]);
        Self(folder)
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// The lists keep a folder's icon until they hear that something was saved.
#[gpui_kit::test]
fn what_was_saved_has_the_folders_icons_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let real = Real::new(&disk);
    let mut visual = open(cx, &disk, real.0.to_str().expect("text"));
    let before = folder_icons();
    assert_ne!(before, 0, "GFiles shows them");
    let flag = id_of("fg-properties-flag", "read-only");
    press(&mut visual, "down");
    press(&mut visual, "alt-enter");
    let main = visual.window_handle();
    let other = cx.windows().into_iter().find(|window| *window != main).expect("open");
    let mut properties = VisualTestContext::from_window(other, cx);
    testing::settle(&mut properties, "the file is read", |window| {
        testing::has_id(window, flag.clone())
    });
    assert_eq!(folder_icons(), before);
    // Folded, it makes room for the attributes.
    testing::click(&mut properties, id_of("fg-properties-fold", "details"));
    testing::click(&mut properties, flag);
    // The window closes, so it can't be drawn again as after another key.
    properties.update(|window, cx| window.dispatch_keystroke(Keystroke::parse("ctrl-s").expect("a key"), cx));
    testing::settle(&mut visual, "it is saved", |_| folder_icons() != before);
    // So that it can be deleted.
    let path = real.0.join("a.txt");
    let mut permissions = std::fs::metadata(&path).expect("there").permissions();
    assert!(permissions.readonly());
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "it is Windows' attribute, and the file is made up"
    )]
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("set");
}

/// "From a file…" of the dialog for a folder's icon leads to the page with the icons, also where the window is open.
#[gpui_kit::test]
fn an_icon_from_a_file_is_chosen_in_the_properties(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let real = Real::new(&disk);
    let folder = real.0.join("Trip");
    std::fs::create_dir(&folder).expect("made");
    let mut visual = open(cx, &disk, real.0.to_str().expect("text"));
    for again in [false, true] {
        let event = MenuEvent::FolderIcon { folder: folder.clone() };
        visual.update(|_, cx| menus::run(event, cx));
        testing::settle(&mut visual, "the folder was looked at", |window| {
            testing::has_id(window, "folder-icon-file")
                && testing::by_id(window, "folder-icon-file").disabled() != Some(true)
        });
        testing::click(&mut visual, "folder-icon-file");
        frame(&mut visual);
        assert_eq!(about(&mut visual), [vec![folder.clone()]], "one window, {again}");
        let main = visual.window_handle();
        let other = cx.windows().into_iter().find(|window| *window != main).expect("open");
        let mut properties = VisualTestContext::from_window(other, cx);
        testing::settle(&mut properties, "the icons are shown", |window| {
            testing::has_id(window, "fg-properties-icon-default")
        });
        testing::click(&mut properties, id_of("fg-properties-page", "general"));
        frame(&mut properties);
        assert!(!testing::has_id(&mut properties, "fg-properties-icon-default"));
    }
}

/// A name that is being saved is saved to its end, though the main window is closed and the app is to end.
#[gpui_kit::test]
fn quitting_waits_for_a_save_that_runs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let real = Real::new(&disk);
    let mut visual = open(cx, &disk, real.0.to_str().expect("text"));
    press(&mut visual, "down");
    press(&mut visual, "alt-enter");
    let main = visual.window_handle();
    let other = cx.windows().into_iter().find(|window| *window != main).expect("open");
    let mut properties = VisualTestContext::from_window(other, cx);
    testing::settle(&mut properties, "the file is read", |window| {
        testing::has_id(window, "fg-properties-name")
    });
    let ended = Rc::new(Cell::new(0));
    let when_ended = |cx: &mut App| {
        let ended = ended.clone();
        when_saved(cx, move |_| ended.set(ended.get() + 1));
    };
    properties.update(|_, cx| when_ended(cx));
    assert_eq!(ended.get(), 1, "a window that is only open keeps nobody");

    let held = disk.hold_ops();
    // Shift+Tab from the window goes to its last control, so the name is pressed.
    let name = testing::by_id(&mut properties, "fg-properties-name").bounds().center();
    properties.simulate_click(name, Modifiers::default());
    press(&mut properties, "home");
    properties.simulate_input("new ");
    press(&mut properties, "ctrl-s");
    properties.update(|_, cx| when_ended(cx));
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!((cx.windows().len(), ended.get()), (1, 1), "it is still being saved");

    drop(held);
    cx.run_until_parked();
    assert_eq!((cx.windows().len(), ended.get()), (0, 2));
    assert!(matches!(disk.ops().last(), Some(FileOp::Rename { .. })));
}
