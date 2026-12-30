//! When the window for a database opens, and for which files.

use super::{disk, frame, open, press};
use crate::database;
use crate::keys::EditDatabase;
use glint_explorer::explorer::fake::file;
use glint_kit::kit::prelude::*;
use glint_views::testing;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;

fn shown(visual: &mut VisualTestContext) -> Vec<PathBuf> {
    visual.update(|_, cx| database::shown(cx))
}

fn edit(visual: &mut VisualTestContext) {
    visual.update(|window, cx| window.dispatch_action(Box::new(EditDatabase), cx));
    frame(visual);
}

#[gpui_kit::test]
fn a_database_has_one_window_that_goes_with_the_main_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The window's database is read on threads of its own.
    cx.executor().allow_parking();
    let disk = disk();
    disk.folder("C:\\y", vec![file("C:\\y", "shop.sqlite", 9, 1)]);
    let mut visual = open(cx, &disk, "C:\\y");
    edit(&mut visual);
    assert_eq!(cx.windows().len(), 1, "nothing is selected");
    press(&mut visual, "down");
    edit(&mut visual);
    let path = ["C:\\y\\shop.sqlite"].map(PathBuf::from);
    assert_eq!(shown(&mut visual), path);
    edit(&mut visual);
    assert_eq!(shown(&mut visual), path, "it has one already");
    let other_case = PathBuf::from("C:\\Y\\SHOP.sqlite");
    visual.update(|window, cx| database::open(other_case, window, cx));
    assert_eq!(cx.windows().len(), 2);
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}

#[gpui_kit::test]
fn what_is_no_database_opens_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-a");
    edit(&mut visual);
    assert_eq!(cx.windows().len(), 1);
}
