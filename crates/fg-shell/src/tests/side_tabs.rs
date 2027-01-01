//! The tabs below each other at the side of the window: where they stand, and that everything goes as it does above.

use super::pairs::{act, bar, drawn};
use super::*;
use fg_views::choices;
use fg_views::tab_column;
use glint_explorer::explorer::TabId;

/// Puts the tabs at the side, or back at the top.
fn aside(visual: &mut VisualTestContext, aside: bool) {
    visual.update(|_, cx| choices::change(cx, |choices| choices.side_tabs = aside));
    frame(visual);
}

/// A window on `C:\\x` with its tabs at the side, `more` more of them on `C:\\one`. The last one is shown.
fn with_tabs(cx: &mut TestAppContext, more: usize, rtl: bool) -> (VisualTestContext, Vec<TabId>) {
    let mut visual = open_in(cx, &disk(), "C:\\x", rtl);
    visual.simulate_resize(size(px(1200.), px(700.)));
    aside(&mut visual, true);
    for _ in 0..more {
        act(&mut visual, |e, cx| {
            e.new_tab(Some(Location::parse("C:\\one")), cx);
        });
    }
    frame(&mut visual);
    let tabs = bar(&mut visual);
    (visual, tabs)
}

fn key(tab: TabId) -> (&'static str, usize) {
    ("fg-tab", usize::try_from(tab.0).unwrap())
}

fn tab_at(visual: &mut VisualTestContext, tab: TabId) -> Bounds<Pixels> {
    testing::by_id(visual, key(tab)).bounds()
}

/// Drags the tab `from` to `to`, and lets it go there.
fn drag(visual: &mut VisualTestContext, from: TabId, to: Point<Pixels>) {
    let start = tab_at(visual, from).center();
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    for at in [start + point(px(0.), px(8.)), to, to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        frame(visual);
    }
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    frame(visual);
}

/// The menu of `tab`, open.
fn menu_of(visual: &mut VisualTestContext, tab: TabId) {
    let at = tab_at(visual, tab).center();
    visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    frame(visual);
}

#[gpui_kit::test]
fn they_stand_below_each_other_at_the_start_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, tabs) = with_tabs(cx, 2, rtl);
        let [nav, side, column] =
            ["fg-nav", "fg-sidebar", "fg-tab-column"].map(|id| testing::bounds_of(&mut visual, id));
        let rows: Vec<_> = tabs.iter().map(|&tab| tab_at(&mut visual, tab)).collect();
        testing::set_rtl(false);
        assert!(rows.windows(2).all(|two| two[0].bottom() <= two[1].top()), "{rows:?}");
        assert!(rows.iter().all(|row| column.contains(&row.center())));
        assert!(nav.bottom() <= column.top(), "{nav:?} {column:?}");
        if rtl {
            assert!(
                column.left() >= side.right() && column.right() == px(1200.),
                "{column:?} {side:?}"
            );
        } else {
            assert!(
                column.right() <= side.left() && column.left() == px(0.),
                "{column:?} {side:?}"
            );
        }
    }
}

#[gpui_kit::test]
fn the_command_moves_them_there_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let high = testing::bounds_of(&mut visual, "fg-nav").top();
    assert!(!testing::has_id(&mut visual, "fg-tab-column"));
    commands::choose_in_palette(&mut visual, "Tabs at the side, or at the top");
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, "fg-tab-column"));
    assert_eq!(
        testing::bounds_of(&mut visual, "fg-nav").top(),
        high - px(10.),
        "the title bar is lower"
    );
    commands::choose_in_palette(&mut visual, "Tabs at the side, or at the top");
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "fg-tab-column"));
    assert_eq!(testing::bounds_of(&mut visual, "fg-nav").top(), high);
    assert!(testing::has_id(&mut visual, "fg-tabs"));
}

#[gpui_kit::test]
fn a_dragged_tab_goes_between_two_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 3, false);
    // Past the middle of the second, and not past that of the third.
    let to = tab_at(&mut visual, tabs[2]);
    drag(&mut visual, tabs[0], point(to.center().x, to.top() + px(4.)));
    assert_eq!(bar(&mut visual), [tabs[1], tabs[0], tabs[2], tabs[3]]);
    // Below the last there is nothing but the column.
    let last = tab_at(&mut visual, tabs[3]);
    drag(&mut visual, tabs[1], point(last.center().x, last.bottom() + px(120.)));
    assert_eq!(bar(&mut visual), [tabs[0], tabs[2], tabs[3], tabs[1]]);
    // A pinned one stays among those.
    act(&mut visual, |e, cx| e.pin_tab(tabs[2], true, cx));
    frame(&mut visual);
    let last = tab_at(&mut visual, tabs[1]);
    drag(&mut visual, tabs[2], last.center());
    assert_eq!(bar(&mut visual)[0], tabs[2]);
}

#[gpui_kit::test]
fn the_menu_says_above_and_below(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        for (row, left) in [("Close tabs above", [2, 3]), ("Close tabs below", [0, 1])] {
            let (mut visual, tabs) = with_tabs(cx, 3, rtl);
            let clicked = if row.ends_with("above") { 2 } else { 1 };
            menu_of(&mut visual, tabs[clicked]);
            assert!(!testing::has(&mut visual, "Close tabs to the left"));
            testing::click_label(&mut visual, row);
            frame(&mut visual);
            testing::set_rtl(false);
            assert_eq!(bar(&mut visual), left.map(|at: usize| tabs[at]), "{row}, {rtl}");
        }
    }
}

#[gpui_kit::test]
fn narrow_they_are_their_pictures_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 1, false);
    let close = ("fg-tab-close", key(tabs[0]).1);
    assert!(testing::has_id(&mut visual, close));
    visual.update(|_, cx| tab_column::set_width(cx, px(60.)));
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, close));
    let tab = tab_at(&mut visual, tabs[0]);
    assert!(tab.size.width < px(50.), "{tab:?}");
    assert_eq!(
        testing::by_id(&mut visual, key(tabs[0])).label(),
        Some("x"),
        "it says its name"
    );
    visual.simulate_click(tab.center(), Modifiers::default());
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\x");
    let plus = testing::bounds_of(&mut visual, "fg-new-tab");
    let column = testing::bounds_of(&mut visual, "fg-tab-column");
    assert!(plus.left() >= column.left() && plus.right() <= column.right());
}

#[gpui_kit::test]
fn the_edge_is_dragged_and_a_double_click_puts_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (rtl, to, wide) in [(false, 300., 300.), (true, 900., 300.), (false, 20., 52.)] {
        let (mut visual, _) = with_tabs(cx, 0, rtl);
        visual.update(|_, cx| tab_column::set_width(cx, px(220.)));
        frame(&mut visual);
        let edge = testing::bounds_of(&mut visual, "fg-tabs-handle").center();
        let to = point(px(to), edge.y);
        visual.simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
        for at in [edge + point(px(6.), px(0.)), to, to] {
            visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
            frame(&mut visual);
        }
        visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        frame(&mut visual);
        testing::set_rtl(false);
        assert_eq!(
            testing::bounds_of(&mut visual, "fg-tab-column").size.width,
            px(wide),
            "{to:?}"
        );
    }
}

#[gpui_kit::test]
fn sixty_tabs_scroll_and_the_button_for_a_new_one_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 59, false);
    let last = tab_at(&mut visual, tabs[59]);
    let plus = testing::bounds_of(&mut visual, "fg-new-tab");
    assert!(
        last.bottom() <= plus.top() && plus.bottom() <= px(700.),
        "{last:?} {plus:?}"
    );
    act(&mut visual, |e, cx| e.activate_tab(tabs[0], cx));
    frame(&mut visual);
    frame(&mut visual);
    let first = tab_at(&mut visual, tabs[0]);
    let all = testing::bounds_of(&mut visual, "fg-tabs");
    assert!(
        first.top() >= all.top(),
        "the one shown is scrolled to: {first:?} {all:?}"
    );
}

/// Two panes need the room that the tabs take.
#[gpui_kit::test]
fn the_files_have_the_rest_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = with_tabs(cx, 0, false);
    visual.simulate_resize(size(px(900.), px(700.)));
    visual.update(|_, cx| tab_column::set_width(cx, px(52.)));
    act(&mut visual, |e, cx| {
        e.open_in_other_pane(Location::parse("C:\\one"), None, cx).detach();
    });
    frame(&mut visual);
    let panes = |visual: &mut VisualTestContext| drawn(visual).panes.len();
    assert_eq!(panes(&mut visual), 2);
    visual.update(|_, cx| tab_column::set_width(cx, px(300.)));
    frame(&mut visual);
    assert_eq!(panes(&mut visual), 1);
    aside(&mut visual, false);
    assert_eq!(panes(&mut visual), 2);
}

/// It is scrolled to, along the other way than before.
#[gpui_kit::test]
fn the_tab_shown_stays_in_sight_when_they_move(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 29, false);
    for side in [false, true, false] {
        aside(&mut visual, side);
        frame(&mut visual);
        frame(&mut visual);
        let shown = tab_at(&mut visual, tabs[29]);
        let list = testing::bounds_of(&mut visual, "fg-tabs");
        assert!(list.contains(&shown.center()), "{side}: {shown:?} in {list:?}");
    }
}

#[gpui_kit::test]
fn the_files_keep_their_room_in_a_narrow_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = with_tabs(cx, 1, false);
    for (window, wanted) in [(1200., Some(400.)), (800., Some(245.)), (640., Some(52.)), (560., None)] {
        visual.update(|_, cx| tab_column::set_width(cx, px(400.)));
        visual.simulate_resize(size(px(window), px(700.)));
        frame(&mut visual);
        let has = testing::has_id(&mut visual, "fg-tab-column");
        let column = has.then(|| testing::bounds_of(&mut visual, "fg-tab-column").size.width);
        assert_eq!(column, wanted.map(px), "{window}");
        let page = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
        assert!(
            page.size.width >= px(290.) && page.right() <= px(window),
            "{window}: {page:?}"
        );
    }
    // It has the width it was given again once there is room.
    visual.simulate_resize(size(px(1200.), px(700.)));
    frame(&mut visual);
    assert_eq!(testing::bounds_of(&mut visual, "fg-tab-column").size.width, px(400.));
}

/// As the small window in front, and that of a program's dialog.
#[gpui_kit::test]
fn some_windows_have_them_at_the_top_all_the_same(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 1, false);
    visual.update(|_, cx| tab_column::never_while(cx, |_| true));
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "fg-tab-column"));
    let (first, second) = (tab_at(&mut visual, tabs[0]), tab_at(&mut visual, tabs[1]));
    assert_eq!(first.top(), second.top());
}

/// The button for a new tab is the end of the list, also while that is scrolled to its start.
#[gpui_kit::test]
fn a_tab_let_go_on_the_plus_goes_to_the_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, tabs) = with_tabs(cx, 39, false);
    act(&mut visual, |e, cx| e.activate_tab(tabs[0], cx));
    frame(&mut visual);
    frame(&mut visual);
    let plus = testing::bounds_of(&mut visual, "fg-new-tab").center();
    drag(&mut visual, tabs[1], plus);
    assert_eq!(bar(&mut visual).last(), Some(&tabs[1]));
}

/// The tabs beside the sidebar give way to it or take the room it leaves, which moves the sidebar under the pointer.
#[gpui_kit::test]
fn the_sidebar_is_as_wide_as_its_edge_was_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The tabs give way to it, are narrower than they were made, show their pictures only, or stand at the top at first.
    for (window, tabs, by) in [
        (900., 220., 140.),
        (800., 400., -30.),
        (660., 220., -40.),
        (600., 220., -40.),
    ] {
        for rtl in [false, true] {
            let (mut visual, _) = with_tabs(cx, 1, rtl);
            visual.update(|_, cx| {
                tab_column::set_width(cx, px(tabs));
                fg_views::sidebar::set_width(cx, px(255.));
            });
            visual.simulate_resize(size(px(window), px(700.)));
            frame(&mut visual);
            let edge = testing::bounds_of(&mut visual, "fg-side-handle").center();
            let to = |by: f32| edge + point(px(if rtl { -by } else { by }), px(0.));
            visual.simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
            let mut drag = |by: f32| {
                visual.simulate_mouse_move(to(by), MouseButton::Left, Modifiers::default());
                frame(&mut visual);
                f32::from(visual.update(|_, cx| fg_views::sidebar::width(cx)))
            };
            // The first moves only begin it.
            drag(4.);
            let from = drag(4.);
            for step in 0..12u8 {
                let further = by + f32::from(step % 2);
                assert!(
                    (drag(further) - from - further + 4.).abs() < 0.5,
                    "{window} {rtl} {step}"
                );
            }
            assert!((drag(4.) - from).abs() < 0.5, "{window} {rtl}: back again");
            visual.simulate_mouse_up(edge, MouseButton::Left, Modifiers::default());
            testing::set_rtl(false);
        }
    }
}

#[gpui_kit::test]
fn the_tabs_have_the_room_of_a_hidden_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = with_tabs(cx, 1, false);
    visual.update(|_, cx| tab_column::set_width(cx, px(400.)));
    visual.simulate_resize(size(px(800.), px(700.)));
    frame(&mut visual);
    let width = |visual: &mut VisualTestContext| testing::bounds_of(visual, "fg-tab-column").size.width;
    assert_eq!(width(&mut visual), px(245.));
    // A key moves the edge from where it is drawn.
    let edge = testing::bounds_of(&mut visual, "fg-tabs-handle").center();
    testing::press_at(&mut visual, edge, 1);
    press(&mut visual, "left");
    assert!(width(&mut visual) < px(245.));
    visual.update(|_, cx| tab_column::set_width(cx, px(400.)));
    // There is no more room, and it is no narrower for that once there is.
    press(&mut visual, "right");
    let wanted = visual.update(|_, cx| tab_column::width(cx));
    assert!(wanted >= px(400.), "{wanted:?}");
    visual.update(|_, cx| tab_column::set_width(cx, px(400.)));
    press(&mut visual, "ctrl-b");
    assert_eq!(width(&mut visual), px(400.));
    press(&mut visual, "ctrl-b");
    assert_eq!(width(&mut visual), px(245.));
    // Left out of the window it takes no room either.
    visual.update(|window, cx| {
        fg_views::sidebar::never_while(cx, |_| true);
        window.refresh();
    });
    frame(&mut visual);
    assert_eq!(width(&mut visual), px(400.));
    let page = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
    assert!(page.size.width >= px(380.), "{page:?}");
}
