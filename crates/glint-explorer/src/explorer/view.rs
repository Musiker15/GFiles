//! What the views ask of the explorer besides opening and selecting one item: the keyboard's focus on its own, the
//! marquee's selection, the list's columns and grouping, a folder's own view, the address bar's editing flag, and
//! ejecting a drive.

use super::errors::EjectError;
use super::model::{Explorer, Prefs};
use super::rows::Rows;
use super::tab::{PathSet, Selection, Tab};
use super::types::{ExplorerEvent, NavOptions, TabId};
use super::view_mode::views_per_folder;
use glint_model::columns::ColumnId;
use glint_model::format::now_ms;
use glint_model::groups::{DateUnit, GroupBy, Grouping};
use glint_model::habits::habits;
use glint_model::location::{Location, Place};
use glint_model::store::{FolderView, FolderViewPatch, Settings};
use glint_win::network::Mapping;
use gpui_kit::{Context, Task};
use std::path::Path;
use std::sync::Arc;

impl Explorer {
    /// Moves the keyboard's focus in the active tab without touching the selection (Ctrl+arrows; a press on one
    /// item of a multi-selection, which keeps the others selected until the button comes up). `anchor`, when
    /// given, is where a Shift-selection will grow from; `None` leaves the anchor where it is. A path is
    /// not checked against the rows.
    pub fn set_focus(&mut self, path: Option<&Path>, anchor: Option<&Path>, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let focus = path.map(Path::to_path_buf);
        let anchor = anchor.map(Path::to_path_buf).or_else(|| tab.selection.anchor.clone());
        if focus == tab.selection.focus && anchor == tab.selection.anchor {
            return;
        }
        let selection = Selection {
            paths: Arc::clone(&tab.selection.paths),
            anchor,
            focus,
        };
        self.apply_selection(id, selection, cx);
    }

    /// Selects the items under the head `group` of `rows`, the first of them the anchor and the focus: instead of what
    /// was selected, or with `add` (Ctrl) too. Does nothing if there is no such head. The active tab's.
    pub fn select_group(&mut self, rows: &Rows, group: usize, add: bool, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let head = rows.groups().and_then(|groups| groups.headers.get(group));
        let (Some(tab), Some(head)) = (self.tabs.get(&id), head) else {
            return;
        };
        // Nothing in a closed one is selected.
        if rows.is_closed(group) {
            return;
        }
        let (Some(last), Some(first)) = ((head.first + head.count).checked_sub(1), rows.get(head.first)) else {
            return;
        };
        let paths = if add {
            let mut paths = PathSet::clone(&tab.selection.paths);
            for row in (head.first..=last).filter_map(|i| rows.get(i)) {
                paths.insert(&row.path);
            }
            paths
        } else {
            PathSet::of_rows(rows, head.first, last)
        };
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: Some(first.path.clone()),
            focus: Some(first.path.clone()),
        };
        self.apply_selection(id, selection, cx);
    }

    /// Selects exactly `paths`, with the anchor and the focus given (the marquee: dragging a rectangle over empty
    /// space selects what it covers). The active tab's. Nothing is raised when nothing changes, so a marquee
    /// can call it on every pointer move.
    pub fn set_selection<S: AsRef<Path>>(
        &mut self,
        paths: impl IntoIterator<Item = S>,
        anchor: Option<&Path>,
        focus: Option<&Path>,
        cx: &mut Context<Self>,
    ) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let mut set = PathSet::default();
        for path in paths {
            set.insert(path.as_ref());
        }
        let (anchor, focus) = (anchor.map(Path::to_path_buf), focus.map(Path::to_path_buf));
        let current = &tab.selection;
        let same = current.anchor == anchor
            && current.focus == focus
            && current.len() == set.len()
            && set.iter().all(|p| current.contains(p));
        if same {
            return;
        }
        let selection = Selection {
            paths: Arc::new(set),
            anchor,
            focus,
        };
        self.apply_selection(id, selection, cx);
    }

    /// Chooses the columns the active tab's list shows (the header menu's Columns): a folder keeps its own
    /// (with Settings → "Each folder keeps its own view"), otherwise every folder shows these.
    ///
    /// Where an app offers every column, a search's results have their own as long as they are shown, and the Recycle
    /// Bin has its own for good.
    pub fn set_columns(&mut self, columns: Vec<ColumnId>, cx: &mut Context<Self>) {
        let own = FolderViewPatch {
            columns: Some(columns.clone()),
            ..Default::default()
        };
        let id = self.active_tab_id();
        let tab = self.tabs.get(&id).filter(|_| habits().all_columns);
        if tab.is_some_and(|tab| tab.find.is_some()) {
            self.update_tab(id, |t| t.results_columns = Some(columns));
        } else if let Some(tab) = tab.filter(|tab| tab.location.is_recycle_bin()) {
            self.memory.set_folder_view(&tab.location, Some(own), now_ms());
            cx.emit(ExplorerEvent::MemoryChanged);
        } else if !self.keep_in_folder(id, own, cx) {
            crate::state::update(cx, |settings| settings.list_columns = columns);
        }
        self.refresh_views(cx);
        // What draws from the explorer as a whole, such as the other pane on the same folder, draws it again.
        cx.notify();
    }

    /// Puts the column `id` of the active tab's list before `before`, or behind the others, for whichever keeps its
    /// columns ([`set_columns`](Self::set_columns)).
    pub fn move_column(&mut self, id: ColumnId, before: Option<ColumnId>, cx: &mut Context<Self>) {
        let Some(shown) = self.tabs.get(&self.active_tab_id()).map(|tab| &tab.columns) else {
            return;
        };
        let columns = glint_model::columns::moved(shown, id, before);
        if columns != *shown {
            self.set_columns(columns, cx);
        }
    }

    /// Groups the active tab's list by `group` (Group by in the header's menu, the folder's and the palette): a folder
    /// keeps its own grouping (with Settings → "Each folder keeps its own view"), otherwise every folder is grouped so.
    /// What is chosen for a search's results is theirs alone.
    pub fn set_group(&mut self, group: GroupBy, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        if self.keeps_results(id, cx) {
            self.update_tab(id, |t| {
                t.results_group = Some(Grouping { by: group, ..t.group });
            });
        } else {
            let own = FolderViewPatch {
                group_by: Some(group),
                ..Default::default()
            };
            let kept = self.keep_in_folder(id, own, cx);
            // The folders without a grouping of their own share Settings'. It is left from when there was one for every
            // folder, and each would have to be ungrouped by itself: Nothing, chosen in any of them, is for all these.
            let shared = Prefs::one(cx, |settings| settings.group_by);
            if group != shared && (!kept || (group == GroupBy::None && !self.keeps_its_own(id))) {
                crate::state::update(cx, |settings| settings.group_by = group);
            }
        }
        self.refresh_views(cx);
        cx.notify();
    }

    /// Makes each group by a date as long a stretch as `unit` says, in the folder shown or in all of them, as
    /// [`set_group`](Self::set_group) does.
    pub fn set_group_unit(&mut self, unit: DateUnit, cx: &mut Context<Self>) {
        let own = FolderViewPatch {
            group_unit: Some(unit),
            ..Default::default()
        };
        self.change_grouping(
            own,
            |group| group.unit = unit,
            |settings| settings.group_unit = unit,
            cx,
        );
    }

    /// Puts the groups from the last to the first (`desc`), or from the first to the last, as [`set_group_unit`](Self::set_group_unit)
    /// does.
    pub fn set_group_desc(&mut self, desc: bool, cx: &mut Context<Self>) {
        let own = FolderViewPatch {
            group_desc: Some(desc),
            ..Default::default()
        };
        self.change_grouping(
            own,
            |group| group.desc = Some(desc),
            |settings| settings.list.groups_desc = Some(desc),
            cx,
        );
    }

    /// Changes how the active tab is grouped, for whichever keeps it: a search's results, the folder or Settings.
    fn change_grouping(
        &mut self,
        own: FolderViewPatch,
        of_results: impl FnOnce(&mut Grouping),
        shared: impl FnOnce(&mut Settings),
        cx: &mut Context<Self>,
    ) {
        let id = self.active_tab_id();
        if self.keeps_results(id, cx) {
            self.update_tab(id, |t| {
                let mut group = t.group;
                of_results(&mut group);
                t.results_group = Some(group);
            });
        } else if !self.keep_in_folder(id, own, cx) {
            crate::state::update(cx, shared);
        }
        self.refresh_views(cx);
        cx.notify();
    }

    /// Gives each of these folders its view as it is, and with none takes away the one it has, as an import and its Undo
    /// do. Says what each had.
    pub fn put_folder_views(
        &mut self,
        views: Vec<(Location, Option<FolderView>)>,
        cx: &mut Context<Self>,
    ) -> Vec<(Location, Option<FolderView>)> {
        let had = self.memory.put_folder_views(views);
        cx.emit(ExplorerEvent::MemoryChanged);
        for (folder, _) in &had {
            self.show_folder_as_kept(folder, cx);
        }
        self.refresh_views(cx);
        cx.notify();
        had
    }

    /// Whether tab `id` shows the Recycle Bin and that keeps its own view, whatever the other folders do: where an app
    /// offers every column, it can be sorted and grouped by what says nothing elsewhere.
    pub(super) fn keeps_its_own(&self, id: TabId) -> bool {
        habits().all_columns && self.tabs.get(&id).is_some_and(|tab| tab.location.is_recycle_bin())
    }

    /// Whether tab `id` shows a search's results and what is chosen for them is theirs alone.
    fn keeps_results(&self, id: TabId, cx: &Context<Self>) -> bool {
        self.tabs.get(&id).is_some_and(|tab| tab.find.is_some()) && (views_per_folder(cx) || habits().all_columns)
    }

    /// Keeps `change` in the own view of the folder that tab `id` shows. Returns false, having changed nothing, where
    /// no folder keeps one: without Settings → "Each folder keeps its own view", on This PC and in a search's results.
    pub(super) fn keep_in_folder(&mut self, id: TabId, change: FolderViewPatch, cx: &mut Context<Self>) -> bool {
        let keeps = |t: &&Tab| t.find.is_none() && !t.is_this_pc() && (views_per_folder(cx) || self.keeps_its_own(id));
        let Some(tab) = self.tabs.get(&id).filter(keeps) else {
            return false;
        };
        self.memory.set_folder_view(&tab.location, Some(change), now_ms());
        cx.emit(ExplorerEvent::MemoryChanged);
        true
    }

    /// "Like other folders again": clears the columns, sort, grouping and view kept for `folder`.
    pub fn reset_folder_view(&mut self, folder: &Location, cx: &mut Context<Self>) {
        self.memory.set_folder_view(folder, None, now_ms());
        cx.emit(ExplorerEvent::MemoryChanged);
        self.show_folder_as_kept(folder, cx);
        self.refresh_views(cx);
        cx.notify();
    }

    /// The address bar is being typed in, or isn't any more. Anything that changes the folder shown ends it too.
    pub fn set_editing_address(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.editing_address == on {
            return;
        }
        self.editing_address = on;
        cx.notify();
    }

    /// Ejects a drive: a USB drive made safe to remove, a mounted disc image, a disc. Windows shows its own messages;
    /// the task says whether it worked, or why not. The tabs on it show This PC then.
    #[must_use = "dropping the task cancels waiting for it; `.detach()` it to let it run"]
    pub fn eject(&mut self, path: &str, cx: &mut Context<Self>) -> Task<Result<(), EjectError>> {
        let ejecting = self.source.eject(path);
        let root = path.to_string();
        cx.spawn(async move |this, cx| {
            let ejected = ejecting.await;
            if ejected.is_ok() {
                this.update(cx, |this, cx| this.leave_drive(&root, cx)).ok();
            }
            ejected
        })
    }

    /// Takes the letter off a network drive, unless something on it is open. The tabs on it show This PC then.
    #[must_use = "dropping the task cancels waiting for it; `.detach()` it to let it run"]
    pub fn unmap_drive(&mut self, path: &str, cx: &mut Context<Self>) -> Task<Result<(), EjectError>> {
        let taking = self.source.unmap_drive(path);
        let root = path.to_string();
        cx.spawn(async move |this, cx| {
            let taken = taking.await;
            if taken.is_ok() {
                this.update(cx, |this, cx| this.leave_drive(&root, cx)).ok();
            }
            taken
        })
    }

    /// Gives a share a drive letter, and reads the list of drives again. Whether it has it: not when the person closed
    /// Windows' question for the account.
    #[must_use = "dropping the task cancels waiting for it; `.detach()` it to let it run"]
    pub fn map_drive(&mut self, mapping: Mapping, cx: &mut Context<Self>) -> Task<Result<bool, EjectError>> {
        let mapping = self.source.map_drive(mapping);
        cx.spawn(async move |this, cx| {
            let mapped = mapping.await?;
            if mapped && let Ok(reading) = this.update(cx, Self::refresh_drives) {
                reading.await;
            }
            Ok(mapped)
        })
    }

    /// Shows This PC in each tab that is on the drive with this `root`, such as `E:\`, which was ejected.
    pub(super) fn leave_drive(&mut self, root: &str, cx: &mut Context<Self>) {
        let on_it: Vec<TabId> = self
            .tabs
            .values()
            .filter(|tab| tab.location.is_folder_path() && is_on(&tab.location.text(), root))
            .map(|tab| tab.id)
            .collect();
        for tab in on_it {
            self.navigate(Location::Place(Place::ThisPc), NavOptions::in_tab(tab), cx);
        }
    }
}

/// Whether `path` is on the drive with this `root`, both with their letters first.
pub(super) fn is_on(path: &str, root: &str) -> bool {
    let letter = |path: &str| {
        path.get(..2)
            .filter(|drive| drive.ends_with(':'))
            .map(str::to_uppercase)
    };
    letter(path).is_some_and(|drive| letter(root) == Some(drive))
}
