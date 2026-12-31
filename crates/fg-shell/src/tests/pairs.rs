//! Two panes that belong to a tab.

use super::*;
use crate::pairs;
use fg_views::tab_bar;
use glint_explorer::explorer::TabId;
use glint_model::mosaic;

pub(super) fn two_folders() -> FakeDisk {
    let disk = disk();
    disk.folder("C:\\y", vec![file("C:\\y", "why.txt", 1, 0)]);
    disk.folder("C:\\z", vec![file("C:\\z", "zed.txt", 1, 0)]);
    disk
}

pub(super) fn act(visual: &mut VisualTestContext, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    visual.update(|_, cx| explorer::explorer(cx).update(cx, act));
    frame(visual);
}

pub(super) fn beside(visual: &mut VisualTestContext, path: &str) {
    act(visual, |e, cx| {
        e.open_in_other_pane(Location::parse(path), None, cx).detach();
    });
}

/// The panes that are drawn.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    /// In reading order.
    pub(super) panes: Vec<usize>,
    /// Which of them has the keyboard.
    pub(super) active: usize,
    pub(super) axis: Axis,
    /// How much of the room the first one has.
    pub(super) share: f32,
}

pub(super) fn drawn(visual: &mut VisualTestContext) -> Shown {
    visual.update(|window, cx| {
        let mosaic = pairs::shown(pairs::has_room(window, cx), cx);
        let (panes, here) = (mosaic.panes(), explorer::explorer(cx).read(cx).active_pane());
        let first = panes[0];
        Shown {
            active: panes
                .iter()
                .position(|pane| *pane == here)
                .expect("one has the keyboard"),
            axis: match mosaic.along(first).map(mosaic::Side::axis) {
                Some(mosaic::Axis::Column) => Axis::Vertical,
                _ => Axis::Horizontal,
            },
            share: mosaic.share_of(first).unwrap_or(0.5),
            panes,
        }
    })
}

/// The folders that are drawn, a pane each, in reading order.
pub(super) fn folders(visual: &mut VisualTestContext) -> Vec<String> {
    let panes = drawn(visual).panes;
    read(visual, |e| {
        let tabs = panes.into_iter().filter_map(|pane| e.pane_tab(pane));
        tabs.map(|tab| tab.location.text().into_owned()).collect()
    })
}

/// The tabs in the bar.
pub(super) fn bar(visual: &mut VisualTestContext) -> Vec<TabId> {
    read(visual, |e| {
        tab_bar::in_bar(e).map(|(tabs, _)| tabs.to_vec()).unwrap_or_default()
    })
}

fn tabs_in_all(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.tabs().count())
}

/// The two panes of a tab in the bar.
#[derive(Debug, PartialEq)]
pub(super) struct Pair {
    pub(super) panes: [TabId; 2],
    pub(super) axis: Axis,
    pub(super) share: f32,
}

pub(super) fn pair_of(visual: &mut VisualTestContext, tab: TabId) -> Option<Pair> {
    read(visual, |e| {
        let laid = &e.set_of(tab)?.laid;
        let [first, second] = laid.panes()[..] else { return None };
        let side = laid.along(first)?;
        Some(Pair {
            panes: [first, second],
            axis: match side.axis() {
                mosaic::Axis::Row => Axis::Horizontal,
                mosaic::Axis::Column => Axis::Vertical,
            },
            share: laid.share_of(first)?,
        })
    })
}

fn workspace(visual: &mut VisualTestContext) -> glint_model::store::Workspace {
    let (session, scrolls) = read(visual, Explorer::workspace_layout);
    glint_model::store::Workspace {
        id: "ws-1".into(),
        name: "two".into(),
        session,
        dual_split: None,
        scrolls,
    }
}

#[gpui_kit::test]
fn each_tab_has_its_own_second_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    assert_eq!(shown(&mut visual), "C:\\y");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    assert_eq!(folders(&mut visual), ["C:\\z"]);
    let [a, b] = bar(&mut visual)[..] else {
        panic!("two tabs in the bar")
    };
    press(&mut visual, "ctrl-tab");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
    assert_eq!(
        shown(&mut visual),
        "C:\\y",
        "the keyboard is back in the pane it was in"
    );
    press(&mut visual, "ctrl-tab");
    assert_eq!(folders(&mut visual), ["C:\\z"], "also from the second pane");
    assert!(pair_of(&mut visual, a).is_some() && pair_of(&mut visual, b).is_none());
}

#[gpui_kit::test]
fn closing_a_split_tab_takes_its_second_pane_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (at_front, keys) in [(true, "ctrl-w"), (true, "ctrl-f4"), (false, "")] {
        let mut visual = open(cx, &two_folders(), "C:\\x");
        beside(&mut visual, "C:\\y");
        act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
        let [split, _] = bar(&mut visual)[..] else {
            panic!("two tabs")
        };
        if at_front {
            act(&mut visual, |e, cx| e.activate_tab(split, cx));
            press(&mut visual, "f6");
            press(&mut visual, keys);
        } else {
            act(&mut visual, |e, cx| e.close_tab(Some(split), cx));
        }
        assert_eq!(folders(&mut visual), ["C:\\z"], "{keys}");
        assert_eq!(tabs_in_all(&mut visual), 1, "nothing is left behind");
        assert_eq!(pair_of(&mut visual, split), None);
        visual.update(|window, _| window.remove_window());
        visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn closing_the_left_pane_leaves_the_right_one_in_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    let first = bar(&mut visual)[0];
    for _ in 0..2 {
        act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    }
    act(&mut visual, |e, cx| e.activate_tab(first, cx));
    beside(&mut visual, "C:\\y");
    press(&mut visual, "ctrl-alt-w");
    assert_eq!(folders(&mut visual), ["C:\\y"]);
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (3, 3));
    assert_eq!(
        bar(&mut visual)[0],
        read(&mut visual, Explorer::active_tab_id),
        "at the place the tab had"
    );
}

#[gpui_kit::test]
fn closing_the_second_pane_keeps_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    press(&mut visual, "ctrl-alt-w");
    assert_eq!(folders(&mut visual), ["C:\\x"]);
    assert_eq!(tabs_in_all(&mut visual), 1);
    // The switch keeps the pane with the keyboard.
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(folders(&mut visual), ["C:\\y"]);
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(folders(&mut visual), ["C:\\y", "C:\\y"]);
}

#[gpui_kit::test]
fn a_reopened_tab_joins_the_tab_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    press(&mut visual, "ctrl-alt-w");
    beside(&mut visual, "C:\\z");
    // It was closed in the second pane, and there is one again.
    press(&mut visual, "ctrl-shift-t");
    assert_eq!(folders(&mut visual), ["C:\\y"]);
    assert_eq!(bar(&mut visual).len(), 2);
    press(&mut visual, "ctrl-tab");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\z"]);
}

#[gpui_kit::test]
fn a_tab_opened_from_the_second_pane_joins_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    act(&mut visual, |e, cx| e.open_in_new_tab(Location::parse("C:\\z"), cx));
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"], "in the background");
    assert_eq!((bar(&mut visual).len(), shown(&mut visual)), (2, "C:\\y".to_string()));
    // The next one goes after it, as from the first pane.
    let [split, first] = bar(&mut visual)[..] else {
        panic!("two tabs")
    };
    act(&mut visual, |e, cx| {
        e.open_in_new_tab(Location::parse("C:\\x\\docs"), cx);
    });
    assert_eq!(bar(&mut visual)[..2], [split, first]);
}

#[gpui_kit::test]
fn open_in_other_pane_makes_a_pair(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    let first = bar(&mut visual)[0];
    let pair = pair_of(&mut visual, first).expect("two panes");
    let [_, second] = pair.panes;
    assert_eq!((pair.panes[0], pair.axis, pair.share), (first, Axis::Horizontal, 0.5));
    press(&mut visual, "alt-shift-h");
    assert_eq!(pair_of(&mut visual, first).map(|pair| pair.axis), Some(Axis::Vertical));
    press(&mut visual, "alt-shift-v");
    assert_eq!(
        pair_of(&mut visual, first).map(|pair| pair.axis),
        Some(Axis::Horizontal)
    );
    // They trade places, and the pair with them.
    press(&mut visual, "ctrl-shift-u");
    assert_eq!(folders(&mut visual), ["C:\\y", "C:\\x"]);
    let front = bar(&mut visual)[0];
    assert_eq!(
        pair_of(&mut visual, front).map(|pair| pair.panes),
        Some([second, first])
    );
    assert_eq!(shown(&mut visual), "C:\\x");
}

#[gpui_kit::test]
fn the_last_split_tab_closes_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    let before = visual.windows().len();
    visual.update(|window, cx| window.press("ctrl-w", cx));
    visual.run_until_parked();
    assert_eq!(visual.windows().len(), before - 1);
}

#[gpui_kit::test]
fn a_narrow_window_has_one_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    visual.simulate_resize(size(px(750.), px(600.)));
    frame(&mut visual);
    assert_eq!(folders(&mut visual), ["C:\\y"], "the one with the keyboard");
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(folders(&mut visual), ["C:\\y"], "there is no room to split");
    // What is asked for beside it becomes a tab, and the pane that waits stays its own.
    beside(&mut visual, "C:\\z");
    assert_eq!(
        (folders(&mut visual), bar(&mut visual).len()),
        (vec!["C:\\z".to_string()], 2)
    );
    press(&mut visual, "ctrl-tab");
    visual.simulate_resize(size(px(751.), px(600.)));
    frame(&mut visual);
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
    assert_eq!(shown(&mut visual), "C:\\y", "the keyboard stays where it is");
}

#[gpui_kit::test]
fn a_narrow_window_draws_the_active_pane_and_keeps_both(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    visual.simulate_resize(size(px(700.), px(600.)));
    frame(&mut visual);
    for (key, folder) in [("", "C:\\x"), ("f6", "C:\\y")] {
        if !key.is_empty() {
            press(&mut visual, key);
        }
        assert_eq!(folders(&mut visual), [folder]);
        assert_eq!(drawn(&mut visual).panes.len(), 1);
        assert!(read(&mut visual, Explorer::is_split), "the tab has both");
        // The keys go to the one that is drawn.
        press(&mut visual, "home");
        assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1, "{folder}");
    }
}

#[gpui_kit::test]
fn closing_the_first_pane_leaves_the_second_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "ctrl-alt-w");
    let left = drawn(&mut visual);
    assert_eq!(left.panes.len(), 1, "{left:?}");
    assert_eq!((left.active, shown(&mut visual)), (0, "C:\\y".to_string()));
    press(&mut visual, "home");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
    // And it can be split like any other.
    beside(&mut visual, "C:\\z");
    assert_eq!(folders(&mut visual), ["C:\\y", "C:\\z"]);
    press(&mut visual, "f6");
    assert_eq!(drawn(&mut visual).active, 1);
    press(&mut visual, "home");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
}

#[gpui_kit::test]
fn a_tab_has_as_many_panes_as_one_wants_up_to_six(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    visual.simulate_resize(size(px(1900.), px(1000.)));
    frame(&mut visual);
    press(&mut visual, "alt-shift-v");
    press(&mut visual, "alt-shift-h");
    assert_eq!(drawn(&mut visual).panes.len(), 2, "two are turned first, as in Files");
    assert_eq!(drawn(&mut visual).axis, Axis::Vertical);
    press(&mut visual, "alt-shift-h");
    act(&mut visual, |e, cx| {
        let spot = e.spot_beside(e.active_pane());
        e.tile_folder(Location::parse("C:\\y"), &spot, cx);
    });
    assert_eq!(drawn(&mut visual).panes.len(), 4);
    for _ in 0..5 {
        press(&mut visual, "alt-shift-v");
        press(&mut visual, "ctrl-alt-up");
    }
    assert_eq!(drawn(&mut visual).panes.len(), pairs::MOST);
    assert_eq!(
        (bar(&mut visual).len(), tabs_in_all(&mut visual)),
        (1, pairs::MOST),
        "no tab of its own"
    );
    // Every one is drawn, and has a view that takes the keyboard.
    let all = drawn(&mut visual).panes;
    for pane in all.clone() {
        let at = testing::by_id(&mut visual, ("fg-page", pane)).bounds();
        assert!(
            at.size.width >= px(100.) && at.size.height >= px(100.),
            "{pane}: {at:?}"
        );
        testing::press_at(&mut visual, at.center(), 1);
        frame(&mut visual);
        assert_eq!(read(&mut visual, Explorer::active_pane), pane);
        press(&mut visual, "ctrl-a");
        assert!(!read(&mut visual, Explorer::selected_paths).is_empty(), "{pane}");
    }
    // One goes, and the others are still there; then all but the one with the keyboard.
    press(&mut visual, "ctrl-alt-w");
    assert_eq!(drawn(&mut visual).panes.len(), pairs::MOST - 1);
    let here = read(&mut visual, Explorer::active_pane);
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(drawn(&mut visual).panes, [here]);
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (1, 1));
}

#[gpui_kit::test]
fn ctrl_alt_and_an_arrow_goes_to_the_pane_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    press(&mut visual, "ctrl-alt-right");
    assert_eq!(folders(&mut visual), ["C:\\x"], "there is none");
    beside(&mut visual, "C:\\y");
    for (keys, folder) in [
        ("ctrl-alt-left", "C:\\x"),
        ("ctrl-alt-right", "C:\\y"),
        ("ctrl-alt-right", "C:\\y"),
        ("ctrl-alt-up", "C:\\y"),
        ("ctrl-alt-left", "C:\\x"),
    ] {
        press(&mut visual, keys);
        assert_eq!(shown(&mut visual), folder, "{keys}");
    }
}

#[gpui_kit::test]
fn a_pane_can_have_the_whole_room_for_a_while(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "ctrl-shift-enter");
    assert_eq!(folders(&mut visual), ["C:\\x"]);
    press(&mut visual, "ctrl-shift-enter");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

#[gpui_kit::test]
fn a_workspace_keeps_the_second_pane_of_every_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    beside(&mut visual, "C:\\x");
    let workspace = workspace(&mut visual);
    press(&mut visual, "ctrl-w");
    press(&mut visual, "ctrl-shift-s");
    act(&mut visual, |e, cx| {
        assert!(e.apply_workspace(&workspace, cx));
    });
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (2, 4));
    assert_eq!(folders(&mut visual), ["C:\\z", "C:\\x"]);
    press(&mut visual, "ctrl-tab");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

#[gpui_kit::test]
fn a_duplicated_tab_has_both_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    press(&mut visual, "ctrl-shift-k");
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (2, 4));
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

#[gpui_kit::test]
fn a_narrow_window_starts_no_comparison(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    visual.simulate_resize(size(px(700.), px(600.)));
    frame(&mut visual);
    press(&mut visual, "ctrl-shift-m");
    assert!(read(&mut visual, |e| e.compared_panes().is_none()));
    visual.simulate_resize(size(px(1200.), px(600.)));
    frame(&mut visual);
    press(&mut visual, "ctrl-shift-m");
    assert!(read(&mut visual, |e| e.compared_panes().is_some()));
    visual.simulate_resize(size(px(700.), px(600.)));
    frame(&mut visual);
    press(&mut visual, "ctrl-shift-m");
    assert!(
        read(&mut visual, |e| e.compared_panes().is_none()),
        "it can still be ended"
    );
}

/// Files keeps both folders and how they stand with a closed tab (`ShellPanesPage.xaml.cs:669-679`).
#[gpui_kit::test]
fn a_split_tab_comes_back_with_both_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "alt-shift-h");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\x\\docs")), cx));
    beside(&mut visual, "C:\\z");
    let [split, plain, other] = bar(&mut visual)[..] else {
        panic!("three tabs")
    };
    act(&mut visual, |e, cx| e.activate_tab(plain, cx));
    act(&mut visual, |e, cx| e.close_other_tabs(plain, cx));
    assert_eq!(tabs_in_all(&mut visual), 1);
    assert!(pair_of(&mut visual, split).is_none() && pair_of(&mut visual, other).is_none());
    // The newest first, each with its own second pane.
    press(&mut visual, "ctrl-shift-t");
    assert_eq!(folders(&mut visual), ["C:\\x\\docs", "C:\\z"]);
    press(&mut visual, "ctrl-shift-t");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
    let first = bar(&mut visual)[0];
    assert_eq!(pair_of(&mut visual, first).map(|pair| pair.axis), Some(Axis::Vertical));
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (3, 5));
}

/// What was the second pane is a tab of its own in the workspace, so the first tab has room for another.
#[gpui_kit::test]
fn a_workspace_that_takes_the_second_pane_into_the_bar_ends_the_pair(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    let first = bar(&mut visual)[0];
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\y")), cx));
    let workspace = workspace(&mut visual);
    press(&mut visual, "ctrl-w");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| {
        assert!(e.apply_workspace(&workspace, cx));
    });
    assert_eq!((bar(&mut visual).len(), tabs_in_all(&mut visual)), (2, 2));
    assert_eq!(pair_of(&mut visual, first), None);
    act(&mut visual, |e, cx| e.activate_tab(first, cx));
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\x"]);
    assert_eq!(bar(&mut visual).len(), 2);
}

/// Files dragged over a tab, hop mode and the keys show it with the same call.
#[gpui_kit::test]
fn the_keys_go_to_the_pane_that_is_active_after_a_tab_changed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    let first = bar(&mut visual)[0];
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    assert_eq!(shown(&mut visual), "C:\\y");
    act(&mut visual, |e, cx| e.activate_tab(first, cx));
    assert_eq!(shown(&mut visual), "C:\\x");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(folders(&mut visual), ["C:\\x\\docs", "C:\\y"]);
}

#[gpui_kit::test]
fn a_click_on_a_tab_gives_the_keyboard_to_its_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    let first = bar(&mut visual)[0];
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    // The second click is on the tab shown already.
    for _ in 0..2 {
        let at = testing::by_id(&mut visual, ("fg-tab", usize::try_from(first.0).unwrap_or_default()))
            .bounds()
            .center();
        testing::press_at(&mut visual, at, 1);
        frame(&mut visual);
        act(&mut visual, |e, cx| e.select_only(None, cx));
        press(&mut visual, "home");
        assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
    }
    press(&mut visual, "enter");
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
}

#[gpui_kit::test]
fn no_pane_is_made_too_small_to_work_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    for (wide, panes) in [(800., 2), (1000., 3)] {
        visual.simulate_resize(size(px(wide), px(600.)));
        frame(&mut visual);
        for _ in 0..5 {
            press(&mut visual, "alt-shift-v");
            frame(&mut visual);
        }
        let all = drawn(&mut visual).panes;
        assert_eq!(all.len(), panes, "{wide}");
        // The sidebar takes its part of the window.
        for pane in all {
            let at = testing::by_id(&mut visual, ("fg-page", pane)).bounds();
            assert!(at.size.width >= px(160.), "{wide}: {at:?}");
        }
    }
    assert_eq!(bar(&mut visual).len(), 1);
}
