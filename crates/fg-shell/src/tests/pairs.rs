//! Two panes that belong to a tab.

use super::*;
use fg_views::pairs::{Pair, Pairs};
use glint_explorer::explorer::TabId;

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

/// The folders on screen, a pane each.
pub(super) fn folders(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| {
        let tabs = e.visible_tabs().into_iter().filter_map(|id| e.tab(id));
        tabs.map(|tab| tab.location.text().into_owned()).collect()
    })
}

/// The tabs in the bar.
pub(super) fn bar(visual: &mut VisualTestContext) -> Vec<TabId> {
    read(visual, |e| e.panes()[0].tabs.clone())
}

fn tabs_in_all(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.tabs().count())
}

pub(super) fn pair_of(visual: &mut VisualTestContext, tab: TabId) -> Option<Pair> {
    visual.update(|_, cx| Pairs::of(cx, tab))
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
        read(&mut visual, |e| e.panes()[0].tabs[0]),
        read(&mut visual, Explorer::active_tab_id)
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
}

#[gpui_kit::test]
fn open_in_other_pane_makes_a_pair(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    let first = bar(&mut visual)[0];
    let second = read(&mut visual, |e| e.panes()[1].active);
    assert_eq!(pair_of(&mut visual, first), Some(Pair::with(second)));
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
    assert_eq!(pair_of(&mut visual, second).map(|pair| pair.second), Some(first));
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
fn settling_twice_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    let state = |visual: &mut VisualTestContext| {
        let pairs = visual.update(|_, cx| cx.try_global::<Pairs>().cloned());
        (
            pairs,
            read(visual, |e| (e.panes().to_vec(), e.active_pane(), e.tabs().count())),
        )
    };
    let before = state(&mut visual);
    assert!(before.0.is_some());
    for _ in 0..2 {
        visual.update(|_, cx| crate::pairs::settle(true, cx));
        frame(&mut visual);
        assert_eq!(state(&mut visual), before);
    }
}

#[gpui_kit::test]
fn a_narrow_window_has_one_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    beside(&mut visual, "C:\\y");
    press(&mut visual, "f6");
    visual.simulate_resize(size(px(750.), px(600.)));
    frame(&mut visual);
    assert_eq!(
        (folders(&mut visual), shown(&mut visual)),
        (vec!["C:\\x".to_string()], "C:\\x".to_string())
    );
    press(&mut visual, "ctrl-shift-s");
    assert_eq!(folders(&mut visual), ["C:\\x"], "there is no room to split");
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
    assert_eq!(shown(&mut visual), "C:\\x", "the keyboard stays where it is");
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
    let (session, scrolls) = read(&mut visual, Explorer::workspace_layout);
    let workspace = glint_model::store::Workspace {
        id: "ws-1".into(),
        name: "two".into(),
        session,
        dual_split: None,
        scrolls,
    };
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
