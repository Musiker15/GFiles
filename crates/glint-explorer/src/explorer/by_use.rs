//! Ctrl+Tab in the order the tabs were used, where that is the habit: once goes to the tab before, and each further press
//! while Ctrl is held goes one further back. The order stays as it was until Ctrl is let go, or the second press would
//! only go back to where the first began.

use super::model::Explorer;
use super::types::TabId;
use gpui_kit::Context;

/// The tabs as they were used, and the way through them that is under way.
#[derive(Debug, Default)]
pub(super) struct ByUse {
    /// The tabs that were in front, the last one first.
    used: Vec<TabId>,
    walk: Option<Walk>,
}

/// The tabs that Ctrl+Tab goes through until Ctrl is let go.
#[derive(Debug)]
struct Walk {
    order: Vec<TabId>,
    at: usize,
}

impl ByUse {
    /// `tab` is in front now. On a way through the tabs that went to it, the order stays; anything else ends that way at
    /// the tab it had come to.
    pub(super) fn came_to(&mut self, tab: TabId) {
        if self
            .walk
            .as_ref()
            .is_some_and(|walk| walk.order.get(walk.at) == Some(&tab))
        {
            return;
        }
        self.stop();
        self.used.retain(|&used| used != tab);
        self.used.insert(0, tab);
    }

    /// `front` was in front until now. One that a session or a workspace put there is heard of only here.
    pub(super) fn left(&mut self, front: TabId) {
        if self.walk.is_none() {
            self.came_to(front);
        }
    }

    /// `new` stands for what `old` stood for until now.
    pub(super) fn hand_on(&mut self, old: TabId, new: TabId) {
        self.used.retain(|&used| used != new);
        let walked = self.walk.iter_mut().flat_map(|walk| walk.order.iter_mut());
        for tab in self.used.iter_mut().chain(walked) {
            if *tab == old {
                *tab = new;
            }
        }
    }

    /// The tab that is `step` further back than `front`, of the `tabs` of a list in their order there.
    fn go(&mut self, tabs: &[TabId], front: TabId, step: isize) -> Option<TabId> {
        let goes_on = |walk: &Walk| {
            walk.order.get(walk.at) == Some(&front)
                && walk.order.len() == tabs.len()
                && walk.order.iter().all(|tab| tabs.contains(tab))
        };
        let mut walk = self.walk.take().filter(goes_on).unwrap_or_else(|| {
            let mut order = vec![front];
            // Those that weren't in front yet come after the others, as they stand in the list.
            for tab in self.used.iter().chain(tabs) {
                if tabs.contains(tab) && !order.contains(tab) {
                    order.push(*tab);
                }
            }
            Walk { order, at: 0 }
        });
        let count = isize::try_from(walk.order.len()).ok()?;
        let to = (isize::try_from(walk.at).ok()? + step).rem_euclid(count);
        walk.at = usize::try_from(to).ok()?;
        let tab = walk.order.get(walk.at).copied();
        self.walk = Some(walk);
        tab
    }

    /// The way through the tabs is over: the tab it ended on was used last.
    fn stop(&mut self) {
        if let Some(tab) = self.walk.take().and_then(|walk| walk.order.get(walk.at).copied()) {
            self.came_to(tab);
        }
    }
}

impl Explorer {
    /// Goes `step` tabs further back in the order they were used, in the active pane's list.
    pub(super) fn cycle_by_use(&mut self, step: isize, cx: &mut Context<Self>) {
        let list = self.list_of(self.active_pane);
        let Some(pane) = self.panes.get(list) else { return };
        let (tabs, front) = (pane.tabs.clone(), pane.active);
        self.by_use.used.retain(|tab| self.tabs.contains_key(tab));
        if let Some(tab) = self.by_use.go(&tabs, front, step) {
            self.activate_tab(tab, cx);
        }
    }

    /// No key is held any more that could go on with Ctrl+Tab: the tab in front is the one used last.
    pub fn end_tab_cycle(&mut self) {
        self.by_use.stop();
    }
}
