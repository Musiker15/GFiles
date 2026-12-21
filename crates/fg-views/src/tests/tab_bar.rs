//! The tab bar: named tabs in a tab list, opening, closing, many tabs, long names, right to left.

use crate::pairs::{Pair, Pairs};
use crate::tab_bar::TabBar;
use crate::testing::{frame, on_explorer, open};
use glint_explorer::explorer::{
    self,
    fake::{FakeDisk, file, folder},
};
use glint_kit::kit::prelude::Role;
use glint_model::location::Location;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{MouseButton, TestAppContext, VisualTestContext, px};

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "a.txt", 1, 0)]);
    disk.folder("C:\\x\\docs", vec![]);
    disk
}

fn tab_ids(visual: &mut VisualTestContext) -> Vec<u32> {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .panes()
            .first()
            .map(|pane| pane.tabs.iter().map(|id| id.0).collect())
            .unwrap_or_default()
    })
}

fn tab_id(id: u32) -> (&'static str, usize) {
    ("fg-tab", usize::try_from(id).unwrap_or_default())
}

#[gpui_kit::test]
fn each_tab_is_a_named_tab_in_a_tab_list(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    assert_eq!(glint::by_id(&mut visual, "fg-tabs").role(), Some(Role::TabList));
    let ids = tab_ids(&mut visual);
    assert_eq!(ids.len(), 2);
    let first = glint::by_id(&mut visual, tab_id(ids[0]));
    let second = glint::by_id(&mut visual, tab_id(ids[1]));
    assert_eq!(first.role(), Some(Role::Tab));
    assert_eq!(first.label(), Some("x"));
    assert_eq!(second.label(), Some("docs"));
    assert_eq!(second.selected(), Some(true), "the new tab is the one shown");
    assert_ne!(first.selected(), Some(true));
}

#[gpui_kit::test]
fn the_plus_opens_a_tab_and_activates_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    visual.update(|window, cx| window.click("fg-new-tab", cx));
    frame(&mut visual);
    let ids = tab_ids(&mut visual);
    assert_eq!(ids.len(), 2);
    let active = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id().0);
    assert_eq!(active, ids[1]);
}

#[gpui_kit::test]
fn the_close_button_closes_its_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    visual.update(|window, cx| window.click(("fg-tab-close", usize::try_from(ids[1]).unwrap_or_default()), cx));
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), vec![ids[0]]);
}

#[gpui_kit::test]
fn a_middle_click_closes_a_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    let at = glint::by_id(&mut visual, tab_id(ids[0])).bounds().center();
    visual.simulate_mouse_down(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Middle, gpui_kit::Modifiers::default());
    frame(&mut visual);
    assert_eq!(tab_ids(&mut visual), vec![ids[1]]);
}

#[gpui_kit::test]
fn forty_tabs_keep_the_window_buttons_free(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    for _ in 0..39 {
        on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    }
    assert_eq!(tab_ids(&mut visual).len(), 40);
    let width = visual.update(|window, _| window.viewport_size().width);
    let plus = glint::by_id(&mut visual, "fg-new-tab").bounds();
    let last = *tab_ids(&mut visual).last().unwrap();
    let shown = glint::by_id(&mut visual, tab_id(last)).bounds();
    assert!(
        shown.right() <= plus.origin.x + px(1.),
        "the tab shown is scrolled to: {shown:?}"
    );
    assert!(
        shown.size.width >= px(100.),
        "no tab is narrower than WinUI's least: {shown:?}"
    );
    assert!(
        plus.right() <= width - crate::tab_bar::CAPTION_ROOM,
        "the + ends at {:?} of {width:?}",
        plus.right()
    );
}

#[gpui_kit::test]
fn a_very_long_name_is_cut_to_the_widest_tab(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let long = format!("C:\\{}", "n".repeat(200));
    let disk = disk();
    disk.folder(&long, vec![]);
    let (mut visual, _bar) = open(cx, &disk, &long, false, TabBar::new);
    let ids = tab_ids(&mut visual);
    let tab = glint::by_id(&mut visual, tab_id(ids[0])).bounds();
    assert!(tab.size.width <= px(240.), "{:?}", tab.size.width);
}

#[gpui_kit::test]
fn the_tabs_mirror_for_right_to_left(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", true, TabBar::new);
    on_explorer(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    let ids = tab_ids(&mut visual);
    let first = glint::by_id(&mut visual, tab_id(ids[0])).bounds();
    let second = glint::by_id(&mut visual, tab_id(ids[1])).bounds();
    glint::set_rtl(false);
    assert!(first.origin.x > second.origin.x, "first {first:?}, second {second:?}");
}

#[gpui_kit::test]
fn closing_the_last_tab_closes_the_window(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    let ids = tab_ids(&mut visual);
    visual.update(|window, cx| window.click(("fg-tab-close", usize::try_from(ids[0]).unwrap_or_default()), cx));
    visual.run_until_parked();
    assert_eq!(cx.windows(), Vec::new(), "the window went with its last tab");
}

#[gpui_kit::test]
fn a_tab_is_reached_and_shown_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\x\\docs")), cx);
    });
    let first = tab_id(tab_ids(&mut visual)[0]);
    assert_ne!(glint::by_id(&mut visual, first).selected(), Some(true));
    // The bar's first stop is its first tab.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.focus_next(cx);
        window.press("enter", cx);
    });
    frame(&mut visual);
    assert_eq!(glint::by_id(&mut visual, first).selected(), Some(true));
}

#[gpui_kit::test]
fn a_split_tab_is_named_after_both(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _bar) = open(cx, &disk(), "C:\\x", false, TabBar::new);
    on_explorer(&mut visual, |e, cx| {
        e.open_in_other_pane(Location::parse("C:\\x\\docs"), None, cx).detach();
    });
    frame(&mut visual);
    visual.update(|_, cx| {
        let [first, second] = explorer::explorer(cx).read(cx).visible_tabs()[..] else {
            panic!("two panes")
        };
        Pairs::change(cx, |pairs| {
            pairs.insert(first, Pair::with(second));
        });
    });
    frame(&mut visual);
    assert!(glint::has(&mut visual, "x | docs"));
}
