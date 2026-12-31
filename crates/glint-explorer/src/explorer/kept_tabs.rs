//! Tabs that are pinned, and names given to tabs. Pinned tabs stand before the others of their list and stay when the
//! others are closed, and they come back at every start. A tab keeps its name wherever it goes.

use super::model::Explorer;
use super::saved_sets::open_list;
use super::tab::Tab;
use super::types::{ExplorerEvent, Pane, TabId};
use glint_core::fsx::in_locked_folder;
use glint_model::location::Location;
use glint_model::store::{Session, SessionPane, clean_pin_name};
use gpui_kit::Context;
use std::collections::{HashMap, HashSet};

/// What a person gave a tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Given {
    pub pinned: bool,
    pub name: Option<String>,
    /// The folder with a password that the tab showed when it got its name. What someone calls a tab there can say what is
    /// in the folder, so it is never written down, wherever the tab goes.
    pub secret_of: Option<Location>,
}

/// Whether nothing about `folder` may be written down.
fn is_locked(folder: &Location) -> bool {
    in_locked_folder(&folder.to_path_buf())
}

/// What the tabs of `pane` were given, as `saved` says, which it was made from.
fn given_in(saved: &SessionPane, pane: &Pane) -> HashMap<TabId, Given> {
    let of = |(at, &id): (usize, &TabId)| {
        let given = Given {
            pinned: at < saved.pinned,
            name: saved.name_of(at).map(clean_pin_name).filter(|name| !name.is_empty()),
            secret_of: None,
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
        let secret_of = self.places_of(id).find(|place| is_locked(place)).cloned();
        self.give(
            id,
            |given| {
                given.secret_of = secret_of.filter(|_| name.is_some());
                given.name = name;
            },
            cx,
        );
    }

    /// The folder of tab `id`, or those of its set.
    fn places_of(&self, id: TabId) -> impl Iterator<Item = &Location> {
        let lead = self.lead_of(id);
        let tabs = self.set_of(lead).map_or_else(|| vec![lead], |set| set.laid.panes());
        tabs.into_iter()
            .filter_map(|tab| self.tabs.get(&tab).map(|tab| &tab.location))
    }

    /// `folder` gets a password: the tabs in it lose the names they have, and so do the ones that were closed there.
    pub fn forget_names_in(&mut self, folder: &str, cx: &mut Context<Self>) {
        let ids: Vec<TabId> = self.given.keys().copied().collect();
        for id in ids {
            if self.places_of(id).any(|place| place.is_in(folder)) {
                self.name_tab(id, "", cx);
            }
        }
        for closed in &mut self.closed_tabs {
            if closed.folders.iter().any(|there| there.location.is_in(folder)) {
                closed.given.name = None;
            }
        }
        self.forget_secrets_of(folder, cx);
    }

    /// `folder` is locked: the names that tabs were given in it go, wherever those tabs are now.
    pub(super) fn forget_secrets_of(&mut self, folder: &str, cx: &mut Context<Self>) {
        let is_of = |given: &Given| given.secret_of.as_ref().is_some_and(|place| place.is_in(folder));
        for closed in self.closed_tabs.iter_mut().filter(|closed| is_of(&closed.given)) {
            closed.given.name = None;
        }
        let named: Vec<TabId> = self
            .given
            .iter()
            .filter(|(_, given)| is_of(given))
            .map(|(id, _)| *id)
            .collect();
        for id in named {
            self.name_tab(id, "", cx);
        }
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

    /// Writes down in `saved` what the tabs of `pane` were given, but for names that can say what is in a folder with a
    /// password.
    pub(super) fn save_given(&self, pane: &Pane, saved: &mut SessionPane) {
        let is_pinned = |id: &&TabId| self.given.get(id).is_some_and(|given| given.pinned);
        saved.pinned = pane.tabs.iter().filter(is_pinned).count();
        let name = |&id: &TabId| {
            let given = self.given.get(&id)?;
            let is_secret = given.secret_of.is_some() || self.places_of(id).any(is_locked);
            given.name.clone().filter(|_| !is_secret)
        };
        let names: Vec<Option<String>> = pane.tabs.iter().map(name).collect();
        saved.names = names.iter().any(Option::is_some).then_some(names);
    }

    /// Has the tabs of the lists, just made from `session`, be what they were.
    pub(super) fn take_given(&mut self, session: &Session) {
        let saved = session.panes.iter().filter(|pane| !pane.paths.is_empty());
        let given = saved.zip(&self.panes).flat_map(|(saved, pane)| given_in(saved, pane));
        self.given = given.collect();
    }

    /// Puts the pinned tabs of `session` before the ones there are, for a start that doesn't bring all of them back. Those of
    /// a list that isn't there now go to the last one.
    pub(super) fn bring_pinned_back(&mut self, session: &Session) {
        for (at, saved) in session.panes.iter().enumerate() {
            let list = self.lists.get(at).or_else(|| self.lists.last()).copied();
            let (Some(list), Some(saved)) = (list, saved.pinned_alone()) else {
                continue;
            };
            let mut tabs = HashMap::new();
            let opened = open_list(&saved, |wanted| {
                let id = self.new_tab_id();
                let tab = Tab::blank(id, wanted.location.clone(), wanted.view, None)
                    .with_tiles(wanted.tiles)
                    .brought_back();
                tabs.insert(id, tab);
                id
            });
            let Some((opened, sets)) = opened else { continue };
            self.tabs.extend(tabs);
            self.sets.extend(sets);
            if let Some(pane) = self.panes.get_mut(list) {
                let behind = pane.tabs.iter().take_while(|id| self.given.contains_key(id)).count();
                pane.tabs.splice(behind..behind, opened.tabs.iter().copied());
            }
            self.given.extend(given_in(&saved, &opened));
        }
    }
}
