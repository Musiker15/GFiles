//! The second pane's tab, kept aside: for an app whose tabs each have two panes of their own, where only the active
//! tab's second pane is on screen. A parked tab is among the explorer's tabs but in no pane; it keeps its folder, its
//! history and its selection, and isn't watched.

use super::model::Explorer;
use super::tab::Tab;
use super::types::{ExplorerEvent, Pane, TabId, ViewMode};
use glint_model::grid::TileSize;
use glint_model::location::Location;
use gpui_kit::{Axis, Context};

/// How a tab's two panes stand: along which axis, and the first one's share of the room.
pub type Stand = (Axis, f32);

/// A second pane that closed with its tab.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClosedBeside {
    location: Location,
    view: ViewMode,
    tiles: Option<TileSize>,
    stand: Stand,
}

impl Explorer {
    /// Takes the second pane off the screen and gives back its tab, which is parked. The first pane has the keyboard.
    pub fn park_beside(&mut self, cx: &mut Context<Self>) -> Option<TabId> {
        let beside = self.panes.get(1)?.active;
        self.gather_beside(beside, cx);
        self.panes.truncate(1);
        self.dual_view.shown = false;
        self.dual_view.compare = false;
        self.dual_view.diff_only = false;
        let had_keyboard = std::mem::take(&mut self.active_pane) > 0;
        if had_keyboard {
            self.set_quick_look(false, cx);
            self.editing_address = false;
            self.remember_current_folder(cx);
            cx.emit(ExplorerEvent::PaneFocused);
        }
        self.sync_watches();
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
        Some(beside)
    }

    /// Shows the parked tab `id` in a second pane; the keyboard stays in the first. False, with nothing changed, when
    /// there is a second pane already or `id` isn't parked.
    pub fn bring_beside(&mut self, id: TabId, cx: &mut Context<Self>) -> bool {
        if self.panes.len() != 1 || !self.is_parked(id) {
            return false;
        }
        self.panes.push(Pane {
            tabs: vec![id],
            active: id,
        });
        self.dual_view.shown = true;
        self.show_tab(id, cx);
        self.sync_watches();
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
        true
    }

    /// The tabs on screen in the two panes trade places, and the other tabs stay where they are. The keyboard goes with
    /// its folder.
    pub fn trade_beside(&mut self, cx: &mut Context<Self>) {
        let [first, second] = self.panes.as_mut_slice() else {
            return;
        };
        let (one, other) = (first.active, second.active);
        for (pane, gone, come) in [(first, one, other), (second, other, one)] {
            for tab in &mut pane.tabs {
                if *tab == gone {
                    *tab = come;
                }
            }
            pane.active = come;
        }
        self.active_pane = usize::from(self.active_pane == 0);
        self.editing_address = false;
        cx.emit(ExplorerEvent::TabsChanged);
        cx.emit(ExplorerEvent::PaneFocused);
        self.changed(cx);
    }

    /// Every tab of the second pane but `keep` goes to the first pane, after the tab shown there. The one that was on
    /// screen in the second pane is so in the first, with the keyboard if the second pane had it.
    pub fn gather_beside(&mut self, keep: TabId, cx: &mut Context<Self>) {
        let [first, second] = self.panes.as_mut_slice() else {
            return;
        };
        if second.tabs.len() < 2 || !second.tabs.contains(&keep) {
            return;
        }
        let shown = second.active;
        let come: Vec<TabId> = second.tabs.iter().copied().filter(|&tab| tab != keep).collect();
        *second = Pane {
            tabs: vec![keep],
            active: keep,
        };
        let after = first
            .tabs
            .iter()
            .position(|&tab| tab == first.active)
            .map_or(first.tabs.len(), |at| at + 1);
        first.tabs.splice(after..after, come);
        if shown != keep {
            first.active = shown;
            self.active_pane = 0;
        }
        self.sync_watches();
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
    }

    /// One pane again: the second pane's tab becomes a tab of the first, after the one shown there, and is the one
    /// shown. It isn't read again, so a folder it is still opening opens.
    pub fn join_beside(&mut self, cx: &mut Context<Self>) {
        if self.panes.len() < 2 {
            return;
        }
        let Some(beside) = self.panes.pop() else { return };
        if let Some(first) = self.panes.first_mut() {
            let after = first
                .tabs
                .iter()
                .position(|&tab| tab == first.active)
                .map_or(first.tabs.len(), |at| at + 1);
            first.tabs.splice(after..after, beside.tabs);
            first.active = beside.active;
        }
        self.dual_view.shown = false;
        self.dual_view.compare = false;
        self.dual_view.diff_only = false;
        self.active_pane = 0;
        self.set_quick_look(false, cx);
        self.editing_address = false;
        self.sync_watches();
        self.remember_current_folder(cx);
        cx.emit(ExplorerEvent::TabsChanged);
        cx.emit(ExplorerEvent::PaneFocused);
        self.changed(cx);
    }

    /// Closes the parked tab `id`, with the search and the measuring it still has.
    pub fn forget_parked(&mut self, id: TabId, cx: &mut Context<Self>) {
        if !self.is_parked(id) {
            return;
        }
        let tab = self.tabs.remove(&id);
        self.let_tab_go(id, tab, cx);
        self.changed(cx);
    }

    /// Closes the parked tab `id`, the second pane of `first`. If `first` was closed too, both come back together
    /// ([`Self::reopen_with_beside`]).
    pub fn forget_beside_of(&mut self, first: TabId, id: TabId, stand: Stand, cx: &mut Context<Self>) {
        if !self.is_parked(id) {
            return;
        }
        if let Some(tab) = self.tabs.get(&id)
            && let Some(closed) = self.closed_tabs.iter_mut().rev().find(|closed| closed.id == first)
        {
            closed.beside = Some(ClosedBeside {
                location: tab.location.clone(),
                view: tab.usual.view(),
                tiles: tab.tiles,
                stand,
            });
        }
        self.forget_parked(id, cx);
    }

    /// Ctrl+Shift+T where tabs have their own second pane: the last closed tab, and its second pane if it had one, which
    /// is parked. Gives back both and how they stood.
    pub fn reopen_with_beside(&mut self, cx: &mut Context<Self>) -> Option<(TabId, TabId, Stand)> {
        let beside = self.closed_tabs.last_mut()?.beside.take();
        self.reopen_closed_tab(cx);
        let ClosedBeside {
            location,
            view,
            tiles,
            stand,
        } = beside?;
        let first = self.active_tab_id();
        let id = self.new_tab_id();
        self.tabs
            .insert(id, Tab::blank(id, location, view, None).with_tiles(tiles));
        Some((first, id, stand))
    }

    /// Whether `id` is a tab that no pane has.
    #[must_use]
    pub fn is_parked(&self, id: TabId) -> bool {
        self.tabs.contains_key(&id) && self.pane_of(id).is_none()
    }
}
