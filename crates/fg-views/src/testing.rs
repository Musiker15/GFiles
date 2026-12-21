//! A window with one of this crate's views on a fake disk, for the headless tests.

use glint_explorer::explorer::fake::FakeDisk;
use glint_explorer::explorer::{self, NavOptions};
use glint_kit::kit::prelude::{AppContext as _, Entity, Render, Window};
use glint_model::location::Location;
use glint_views::testing;
use gpui_kit::{App, TestAppContext, VisualTestContext};

/// A window showing the view `build` makes, its explorer on `path` of `disk`, mirrored for right to left when `rtl`.
pub(crate) fn open<V: Render>(
    cx: &mut TestAppContext,
    disk: &FakeDisk,
    path: &str,
    rtl: bool,
    build: impl FnOnce(&mut Window, &mut gpui_kit::Context<V>) -> V + 'static,
) -> (VisualTestContext, Entity<V>) {
    cx.update(testing::init);
    // After the kit's start, which sets left to right whatever Windows speaks.
    testing::set_rtl(rtl);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    cx.update(fg_theme::init);
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, view) = testing::open_window(cx, |window, cx: &mut App| cx.new(|cx| build(window, cx)));
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    (visual, view)
}

/// Lets the explorer's work and a frame finish.
pub(crate) fn frame(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    visual.update(gpui_kit::test::TestWindowExt::render_frame);
}

/// Runs `act` on the explorer, then lets its work and a frame finish.
pub(crate) fn on_explorer(
    visual: &mut VisualTestContext,
    act: impl FnOnce(&mut explorer::Explorer, &mut gpui_kit::Context<explorer::Explorer>),
) {
    visual.update(|_, cx| explorer::explorer(cx).update(cx, act));
    frame(visual);
}

/// Whether the control with this id says it can't be used.
pub(crate) fn greyed(visual: &mut VisualTestContext, id: &'static str) -> bool {
    testing::by_id(visual, id).disabled() == Some(true)
}
