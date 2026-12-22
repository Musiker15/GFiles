//! Keeps each tab's own two panes ([`Pairs`]) in step with Glint's explorer, whatever changed its tabs and panes, and
//! what the commands for them do.

use fg_views::pairs::{Pair, Pairs};
use fg_views::split::SplitEvent;
use glint_explorer::explorer::{self, Explorer, TabId};
use glint_kit::kit::prelude::*;
use std::collections::HashMap;

/// Up to this width a window has room for one pane (`Constants.cs:81`, `MultiplePaneWidthThreshold`).
const ONE_PANE_UP_TO: Pixels = px(750.);

/// Whether the window has room for two panes.
pub(crate) fn has_room(window: &Window) -> bool {
    window.viewport_size().width > ONE_PANE_UP_TO
}

/// Puts the panes and the pairs in order again, after the tabs or the window's width changed: the first pane has the
/// window's tabs, and the second one the active tab's own second pane, if it has one and there is room (`wide`). Called
/// again it changes nothing.
pub(crate) fn settle(wide: bool, cx: &mut App) {
    let model = explorer::explorer(cx);
    let mut pairs = Pairs::all(cx);
    model.update(cx, |e, cx| {
        let_go(&mut pairs, e, cx);
        keep_one_beside(&mut pairs, wide, e, cx);
        show(&mut pairs, wide, e, cx);
    });
    Pairs::change(cx, |all| *all = pairs);
}

type All = HashMap<TabId, Pair>;

/// Pairs one of whose tabs has closed are none any more, nor is one whose second tab is in the bar now (a workspace put
/// it there). A second pane goes with its tab, and comes back with it.
fn let_go(pairs: &mut All, e: &mut Explorer, cx: &mut Context<Explorer>) {
    let broken: Vec<(TabId, Pair)> = pairs
        .iter()
        .filter(|&(&first, pair)| {
            e.pane_of(first) != Some(0) || e.tab(pair.second).is_none() || e.pane_of(pair.second) == Some(0)
        })
        .map(|(&first, &pair)| (first, pair))
        .collect();
    for (first, pair) in broken {
        let second = pair.second;
        pairs.remove(&first);
        if e.pane_of(second) == Some(1) {
            e.gather_beside(second, cx);
            e.park_beside(cx);
        }
        e.forget_beside_of(first, second, (pair.axis, pair.share), cx);
    }
}

/// What opened in the second pane is a tab of the window's; a second pane Glint made is the active tab's from now on.
fn keep_one_beside(pairs: &mut All, wide: bool, e: &mut Explorer, cx: &mut Context<Explorer>) {
    let Some(beside) = e.panes().get(1).cloned() else {
        return;
    };
    let own = |id: &TabId| pairs.values().any(|pair| pair.second == *id);
    let keep = beside.tabs.iter().copied().find(own).unwrap_or(beside.active);
    e.gather_beside(keep, cx);
    if own(&keep) {
        return;
    }
    let first = e.pane_tab_id(0);
    if wide && !pairs.contains_key(&first) {
        pairs.insert(first, Pair::with(keep));
    } else {
        // No room to show it, or the tab has a second pane that waits for room.
        e.join_beside(cx);
    }
}

/// Shows the active tab's second pane, if it has one, and no other.
fn show(pairs: &mut All, wide: bool, e: &mut Explorer, cx: &mut Context<Explorer>) {
    let first = e.pane_tab_id(0);
    let beside = e.panes().get(1).map(|pane| pane.active);
    let pair = pairs.get_mut(&first);
    if let Some(pair) = pair
        && wide
    {
        if beside == Some(pair.second) {
            pair.second_active = e.active_pane() == 1;
            return;
        }
        e.park_beside(cx);
        e.bring_beside(pair.second, cx);
        if pair.second_active {
            e.focus_pane(1, cx);
        }
        return;
    }
    if beside.is_some() {
        e.park_beside(cx);
    }
    if let Some(pair) = pairs.get_mut(&first) {
        // Where there is room again, the keyboard stays in the pane that was left.
        pair.second_active = false;
    }
}

fn shown(cx: &App) -> Option<(TabId, Option<TabId>)> {
    let panes = explorer::explorer(cx).read(cx).panes();
    Some((panes.first()?.active, panes.get(1).map(|pane| pane.active)))
}

/// Two panes in the active tab, arranged along `axis`; with two there already, only arranged so.
pub(crate) fn split(axis: Axis, window: &Window, cx: &mut App) {
    let Some((first, second)) = shown(cx) else { return };
    if second.is_none() {
        if !has_room(window) {
            return;
        }
        explorer::explorer(cx).update(cx, Explorer::toggle_dual);
    }
    let Some((_, Some(second))) = shown(cx) else { return };
    Pairs::change(cx, |pairs| {
        pairs.entry(first).or_insert_with(|| Pair::with(second)).axis = axis;
    });
}

/// Brings back the last closed tab, with both panes if it had two.
pub(crate) fn reopen(cx: &mut App) {
    let back = explorer::explorer(cx).update(cx, Explorer::reopen_with_beside);
    if let Some((first, second, (axis, share))) = back {
        let pair = Pair {
            axis,
            share,
            ..Pair::with(second)
        };
        Pairs::change(cx, |pairs| {
            pairs.insert(first, pair);
        });
    }
}

/// Two panes in the active tab, or only the one with the keyboard.
pub(crate) fn toggle(window: &Window, cx: &mut App) {
    if matches!(shown(cx), Some((_, Some(_)))) {
        close(false, cx);
    } else {
        split(Axis::Horizontal, window, cx);
    }
}

/// Compares the two panes, or stops; in a tab with one, a second is opened for it.
pub(crate) fn compare(window: &Window, cx: &mut App) {
    if has_room(window) || matches!(shown(cx), Some((_, Some(_)))) {
        explorer::explorer(cx).update(cx, Explorer::toggle_compare_panes);
    }
}

/// The seam between the active tab's panes was moved.
pub(crate) fn on_seam(event: SplitEvent, cx: &mut App) {
    let Some((first, _)) = shown(cx) else { return };
    Pairs::change(cx, |pairs| {
        if let Some(pair) = pairs.get_mut(&first) {
            pair.share = match event {
                SplitEvent::Dragged(share) => share,
                SplitEvent::Evened => 0.5,
            };
        }
    });
}

/// How the active tab's two panes stand, if it has two on screen.
pub(crate) fn pair_shown(cx: &App) -> Option<Pair> {
    let (first, second) = shown(cx)?;
    let second = second?;
    Some(
        Pairs::of(cx, first)
            .filter(|pair| pair.second == second)
            .unwrap_or_else(|| Pair::with(second)),
    )
}

/// Closes the pane with the keyboard, or the other one. The one that stays is the tab's.
pub(crate) fn close(active: bool, cx: &mut App) {
    if !matches!(shown(cx), Some((_, Some(_)))) {
        return;
    }
    let second_has_it = explorer::explorer(cx).read(cx).active_pane() == 1;
    if second_has_it != active {
        trade(cx);
    }
    explorer::explorer(cx).update(cx, |e, cx| e.close_pane(1, cx));
}

/// The two panes trade places; the keyboard stays with its folder.
pub(crate) fn trade(cx: &mut App) {
    let Some((first, Some(second))) = shown(cx) else { return };
    Pairs::change(cx, |pairs| {
        if let Some(pair) = pairs.remove(&first) {
            pairs.insert(second, Pair { second: first, ..pair });
        }
    });
    explorer::explorer(cx).update(cx, Explorer::trade_beside);
}

/// Runs `act` on the window's tabs, which are the first pane's, whichever pane has the keyboard. The tab shown keeps it
/// where it is.
pub(crate) fn on_tabs(cx: &mut App, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    explorer::explorer(cx).update(cx, |e, cx| {
        let (pane, tab) = (e.active_pane(), e.pane_tab_id(0));
        e.focus_pane(0, cx);
        act(e, cx);
        if e.pane_tab_id(0) == tab {
            e.focus_pane(pane, cx);
        }
    });
}
