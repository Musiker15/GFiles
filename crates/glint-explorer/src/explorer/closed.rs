//! Closed groups: only their heads are shown. What is in one is no row, so nothing in it is selected, and no command on
//! the selection reaches it.

use super::Explorer;
use super::rows::group_name;
use super::tab::{PathSet, Selection, Tab};
use super::types::TabId;
use glint_kit::kit::prelude::*;
use glint_model::groups::GroupBy;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;

/// The closed groups of one folder or search, grouped in one way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClosedIn {
    /// [`Tab::view_key`].
    place: String,
    by: GroupBy,
    /// Their [`group_name`]s.
    names: Arc<BTreeSet<String>>,
}

impl Tab {
    /// The names of the groups that are closed in what it shows.
    pub(super) fn closed_groups(&self) -> Arc<BTreeSet<String>> {
        let by = self.heads_by().by;
        if by == GroupBy::None || self.closed.is_empty() {
            return Arc::default();
        }
        let place = self.view_key();
        let here = self
            .closed
            .iter()
            .find(|closed| closed.by == by && closed.place == place);
        here.map(|closed| closed.names.clone()).unwrap_or_default()
    }

    fn set_closed_groups(&mut self, names: BTreeSet<String>) {
        let (by, place) = (self.heads_by().by, self.view_key());
        self.closed.retain(|closed| closed.by != by || closed.place != place);
        if !names.is_empty() {
            let names = Arc::new(names);
            self.closed.push(ClosedIn { place, by, names });
        }
    }
}

impl Explorer {
    /// Closes the group under header `group` of the active tab, or opens it.
    pub fn close_group(&mut self, group: usize, close: bool, cx: &mut Context<Self>) {
        self.close_some(Some(group), close, cx);
    }

    /// Closes every group of the active tab, or opens them all.
    pub fn close_groups(&mut self, close: bool, cx: &mut Context<Self>) {
        self.close_some(None, close, cx);
    }

    fn close_some(&mut self, only: Option<usize>, close: bool, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else { return };
        // A search's parts are none.
        let Some(groups) = tab.rows.groups().filter(|groups| groups.sections.is_none()) else {
            return;
        };
        let mut names = BTreeSet::clone(&tab.closed_groups());
        let mut goes: HashSet<&Path> = HashSet::new();
        for (group, header) in groups.headers.iter().enumerate() {
            if only.is_some_and(|only| only != group) {
                continue;
            }
            if close {
                names.insert(group_name(header).to_owned());
                goes.extend(tab.rows.of_group(group).into_iter().map(|entry| entry.path.as_path()));
            } else {
                names.remove(group_name(header));
            }
        }
        // Those that aren't here now, as with words in the box, open too.
        if only.is_none() && !close {
            names.clear();
        }
        let selected = &tab.selection;
        let stays = |path: Option<&Path>| path.filter(|path| !goes.contains(path)).map(Path::to_path_buf);
        let selection = Selection {
            paths: if selected.iter().any(|path| goes.contains(path)) {
                Arc::new(selected.iter().filter(|path| !goes.contains(path)).collect::<PathSet>())
            } else {
                selected.paths.clone()
            },
            anchor: stays(selected.anchor()),
            focus: stays(selected.focus()),
        };
        self.update_tab(id, |tab| tab.set_closed_groups(names));
        self.apply_selection(id, selection, cx);
        self.rebuild_rows(id, cx);
        cx.notify();
    }

    /// Opens the closed groups around what a tab is to show: what was just made, pasted or looked for is seen.
    pub(super) fn open_around_wanted(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        if tab.wanted.is_empty() {
            return;
        }
        let wanted = std::mem::take(&mut tab.wanted);
        let around = tab.rows.closed_around(&wanted);
        if around.is_empty() {
            return;
        }
        let names = &*tab.closed_groups() - &around;
        tab.set_closed_groups(names);
        self.rebuild_rows(id, cx);
        cx.notify();
    }
}
