//! Which tabs have a second pane. In Files a tab has two panes of its own (`Views/ShellPanesPage.xaml.cs`); Glint's
//! explorer has one second pane for the window. So the second pane of the active tab is Glint's, and those of the
//! other tabs are parked (`glint_explorer`'s `explorer/beside.rs`); this says whose they are. `fg-shell` keeps it.

use glint_explorer::explorer::TabId;
use glint_kit::kit::prelude::*;
use std::collections::HashMap;

/// A tab's second pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    /// The tab in it.
    pub second: TabId,
    /// Side by side ([`Axis::Horizontal`]; Files calls it split vertically), or one over the other.
    pub axis: Axis,
    /// How much of the room the first pane has, 0 to 1.
    pub share: f32,
    /// Whether the keyboard was in the second pane when the tab was last shown.
    pub second_active: bool,
}

impl Pair {
    /// `second` beside the first, half and half.
    #[must_use]
    pub fn with(second: TabId) -> Self {
        Self {
            second,
            axis: Axis::Horizontal,
            share: 0.5,
            second_active: false,
        }
    }
}

/// Every tab with two panes, by the tab in its first one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairs(HashMap<TabId, Pair>);

impl Global for Pairs {}

impl Pairs {
    /// The second pane of `tab`.
    #[must_use]
    pub fn of(cx: &App, tab: TabId) -> Option<Pair> {
        cx.try_global::<Self>()?.0.get(&tab).copied()
    }

    /// All of them.
    #[must_use]
    pub fn all(cx: &App) -> HashMap<TabId, Pair> {
        cx.try_global::<Self>().map(|pairs| pairs.0.clone()).unwrap_or_default()
    }

    /// Changes them, and tells who draws them if they did change.
    pub fn change(cx: &mut App, change: impl FnOnce(&mut HashMap<TabId, Pair>)) {
        let mut pairs = cx.try_global::<Self>().cloned().unwrap_or_default();
        change(&mut pairs.0);
        if cx.try_global::<Self>() != Some(&pairs) {
            cx.set_global(pairs);
        }
    }
}
