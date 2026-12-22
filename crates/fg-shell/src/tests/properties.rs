//! When the properties window opens, for which items, and when Windows' own is asked for.

use super::{disk, frame, open, press, read};
use crate::properties;
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_views::testing;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;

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
