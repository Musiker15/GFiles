//! Tabs that are pinned, and names given to tabs. Pinned tabs stand before the others of their list and stay when the
//! others are closed, and they come back at every start. A tab keeps its name wherever it goes.

use super::model::Explorer;
use super::saved_sets::open_list;
use super::tab::Tab;
use super::types::{ExplorerEvent, Pane, TabId};
use glint_model::store::{Session, SessionPane, clean_pin_name};
use gpui_kit::Context;
use std::collections::{HashMap, HashSet};

/// What a person gave a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Given {
    pub pinned: bool,
    pub name: Option<String>,
}

/// What the tabs of `pane` were given, as `saved` says, which it was made from.
fn given_in(saved: &SessionPane, pane: &Pane) -> HashMap<TabId, Given> {
    let of = |(at, &id): (usize, &TabId)| {
        let given = Given {
            pinned: at < saved.pinned,
            name: saved.name_of(at).map(clean_pin_name).filter(|name| !name.is_empty()),
        };
        (given != Given::default()).then_some((id, given))
    };
    pane.tabs.iter().enumerate().filter_map(of).collect()
}

impl Explorer {
    /// Whether tab `id` is pinned, or the one whose folder it is.
    #[must_use]
    pub fn is_pinned(&self, id: TabId) -> bool {
        self.given.get(&self.lead_of(id)).is_some_and(|given| given.pinned)
    }

    /// The name that tab `id` was given, or the one whose folder it is.
    #[must_use]
    pub fn given_name(&self, id: TabId) -> Option<&str> {
        self.given.get(&self.lead_of(id))?.name.as_deref()
    }

    /// Pins tab `id`, which then stands after the ones pinned before, or has it be one like the others again.
    pub fn pin_tab(&mut self, id: TabId, pinned: bool, cx: &mut Context<Self>) {
        if self.choosing.is_none() {
            self.give(id, |given| given.pinned = pinned, cx);
        }
    }

    /// Names tab `id`. Without a word in `name` it is called by its folder again.
    pub fn name_tab(&mut self, id: TabId, name: &str, cx: &mut Context<Self>) {
        let name = Some(clean_pin_name(name)).filter(|name| !name.is_empty());
        self.give(id, |given| given.name = name, cx);
    }

    fn give(&mut self, id: TabId, change: impl FnOnce(&mut Given), cx: &mut Context<Self>) {
        let lead = self.lead_of(id);
        if self.list_with(lead).is_none() {
            return;
        }
        change(self.given.entry(lead).or_default());
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
    }

    /// Puts the pinned tabs of every list first, whatever was opened or dropped between them, and forgets what was given to
    /// tabs that are in no list any more.
    pub(super) fn keep_pinned_first(&mut self) {
        if self.given.is_empty() {
            return;
        }
        let listed: HashSet<TabId> = self
            .lists
            .iter()
            .filter_map(|&list| self.panes.get(list))
            .flat_map(|pane| pane.tabs.iter().copied())
            .collect();
        self.given
            .retain(|id, given| listed.contains(id) && *given != Given::default());
        for &list in &self.lists {
            if let Some(pane) = self.panes.get_mut(list) {
                pane.tabs
                    .sort_by_key(|id| !self.given.get(id).is_some_and(|given| given.pinned));
            }
        }
    }

    /// Writes down in `saved` what the tabs of `pane` were given.
    pub(super) fn save_given(&self, pane: &Pane, saved: &mut SessionPane) {
        let given = || pane.tabs.iter().map(|id| self.given.get(id));
        saved.pinned = given().filter(|given| given.is_some_and(|given| given.pinned)).count();
        let names: Vec<Option<String>> = given().map(|given| given?.name.clone()).collect();
        saved.names = names.iter().any(Option::is_some).then_some(names);
    }

    /// Has the tabs of the lists, just made from `session`, be what they were.
    pub(super) fn take_given(&mut self, session: &Session) {
        let saved = session.panes.iter().filter(|pane| !pane.paths.is_empty());
        let given = saved.zip(&self.panes).flat_map(|(saved, pane)| given_in(saved, pane));
        self.given = given.collect();
    }

    /// Puts the pinned tabs of `session` before the ones there are, for a start that doesn't bring all of them back.
    pub(super) fn bring_pinned_back(&mut self, session: &Session) {
        for (at, list) in self.lists.clone().into_iter().enumerate() {
            let Some(saved) = session.panes.get(at).and_then(SessionPane::pinned_alone) else {
                continue;
            };
            let mut tabs = HashMap::new();
            let opened = open_list(&saved, |wanted| {
                let id = self.new_tab_id();
                let tab = Tab::blank(id, wanted.location.clone(), wanted.view, None).with_tiles(wanted.tiles);
                tabs.insert(id, tab);
                id
            });
            let Some((opened, sets)) = opened else { continue };
            self.tabs.extend(tabs);
            self.sets.extend(sets);
            self.given.extend(given_in(&saved, &opened));
            if let Some(pane) = self.panes.get_mut(list) {
                pane.tabs.splice(0..0, opened.tabs);
            }
        }
    }
}
