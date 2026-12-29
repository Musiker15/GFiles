//! Closed groups: only their heads are shown. What is in one is no row, so nothing in it is selected, and no command on
//! the selection reaches it.

use super::Explorer;
use super::rows::group_name;
use super::tab::{PathSet, Selection, Tab, folder_key};
use super::types::TabId;
use glint_kit::kit::prelude::*;
use glint_model::groups::{DateUnit, GroupBy, Grouping};
use glint_model::location::{Location, Moves};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The closed groups of one folder or search, grouped in one way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClosedIn {
    /// [`Tab::view_key`].
    place: String,
    by: GroupBy,
    /// By a date, how long each group is.
    unit: DateUnit,
    /// Their [`group_name`]s.
    names: Arc<BTreeSet<String>>,
}

impl ClosedIn {
    pub(super) fn follow(&mut self, moves: &Moves) {
        if let Some(there) = self.place.strip_prefix("dir:").and_then(|folder| moves.text(folder)) {
            self.place = folder_key(&Location::from_path(there));
        }
    }
}

impl Tab {
    /// The names of the groups that are closed in what it shows.
    pub(super) fn closed_groups(&self) -> Arc<BTreeSet<String>> {
        let Grouping { by, unit, .. } = self.heads_by();
        if by == GroupBy::None || self.closed.is_empty() {
            return Arc::default();
        }
        let place = self.view_key();
        let here = self
            .closed
            .iter()
            .find(|closed| (closed.by, closed.unit) == (by, unit) && closed.place == place);
        here.map(|closed| closed.names.clone()).unwrap_or_default()
    }

    fn set_closed_groups(&mut self, names: BTreeSet<String>) {
        let Grouping { by, unit, .. } = self.heads_by();
        let place = self.view_key();
        self.closed
            .retain(|closed| (closed.by, closed.unit) != (by, unit) || closed.place != place);
        if !names.is_empty() {
            let names = Arc::new(names);
            self.closed.push(ClosedIn { place, by, unit, names });
        }
    }
}

/// `selected` without what is in `goes`.
fn without(selected: &Selection, goes: &HashSet<&Path>) -> Selection {
    let stays = |path: Option<&Path>| path.filter(|path| !goes.contains(path)).map(Path::to_path_buf);
    Selection {
        paths: if selected.iter().any(|path| goes.contains(path)) {
            Arc::new(selected.iter().filter(|path| !goes.contains(path)).collect::<PathSet>())
        } else {
            selected.paths.clone()
        },
        anchor: stays(selected.anchor()),
        focus: stays(selected.focus()),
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

    /// Closes the group called `name` of the active tab, or opens it. A menu goes by the name, as the groups may be others
    /// by the time something is chosen in it.
    pub fn close_group_called(&mut self, name: &str, close: bool, cx: &mut Context<Self>) {
        let group = self.active_tab().and_then(|tab| {
            let headers = &tab.rows.groups()?.headers;
            headers.iter().position(|header| group_name(header) == name)
        });
        if let Some(group) = group {
            self.close_group(group, close, cx);
        }
    }

    /// Takes what is in a closed group out of the selection. It got there with the rows: grouped another way, or by a
    /// change that moved a file into the group.
    fn leave_closed(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else { return };
        let now = &tab.selection;
        if !tab.rows.has_closed() || (now.is_empty() && now.focus().is_none() && now.anchor().is_none()) {
            return;
        }
        let is_in = |path: &Path| now.contains(path) || now.focus() == Some(path) || now.anchor() == Some(path);
        let hidden = tab.rows.in_closed().map(|entry| entry.path.as_path());
        let hidden: HashSet<&Path> = hidden.filter(|path| is_in(path)).collect();
        if !hidden.is_empty() {
            let selection = without(now, &hidden);
            self.apply_selection(id, selection, cx);
        }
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
        let selection = without(&tab.selection, &goes);
        self.update_tab(id, |tab| tab.set_closed_groups(names));
        self.apply_selection(id, selection, cx);
        self.rebuild_rows(id, cx);
        cx.notify();
    }

    /// Opens the closed groups around what a tab is to show: what was just made, pasted or looked for is seen.
    pub(super) fn open_around_wanted(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else { return };
        let wanted: HashSet<PathBuf> = std::mem::take(&mut tab.wanted).into_iter().collect();
        let around = tab.rows.closed_around(&wanted);
        if around.is_empty() {
            self.leave_closed(id, cx);
            return;
        }
        let names = &*tab.closed_groups() - &around;
        tab.set_closed_groups(names);
        self.rebuild_rows(id, cx);
        cx.notify();
    }
}
