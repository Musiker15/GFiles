//! Whether a tab shows its folder as a list, as tiles (a grid, names or cards) or in columns.
//!
//! With Settings → "Each folder keeps its own view" a list or tiles are the folder's, as its sort, its grouping and its
//! columns are: chosen in a folder, that is how it opens from then on, in any tab, and the other folders stay as they
//! are. A folder with none of its own opens as its kind does, the Gallery as a grid and the others as lists. An app can
//! have it open some other way ([`FirstLayout`]), as suits what is in it too: that is decided as the folder opens, and
//! files that come or go later don't turn the view. Two things are the tab's all the same ([`Usual`]):
//!
//! - Columns are a way to walk from folder to folder, so they stay from one to the next until something else is
//!   chosen.
//! - A tab that showed every folder as tiles, as tabs do while no folder keeps its own, goes on with them for the
//!   folders without a view of their own until a list is chosen in it (unless [`FirstLayout`] says how those open).
//!
//! A search's results are shown as the folder was, or as chosen for them alone; the folder is as before once they are
//! left. Without the setting a tab shows everything one way.

use super::history::{Visit, same_location};
use super::model::{Explorer, Prefs};
use super::tab::Tab;
use super::types::{ExplorerEvent, TabId, ViewMode};
use glint_model::format::now_ms;
use glint_model::grid::TileSize;
use glint_model::habits::{FirstLayout, habits};
use glint_model::location::Location;
use glint_model::store::FolderViewPatch;
use gpui_kit::{App, Context};

/// How a tab shows the folders that have no view of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Usual {
    /// As lists, as trees or as some kind of tiles, never [`ViewMode::Columns`].
    rest: ViewMode,
    /// In columns, as it does the folders that have their own.
    columns: bool,
}

impl Usual {
    /// As the session, a workspace or another tab has it ([`Usual::view`]).
    pub(super) fn of(view: ViewMode) -> Usual {
        Usual {
            rest: if view == ViewMode::Columns {
                ViewMode::List
            } else {
                view
            },
            columns: view == ViewMode::Columns,
        }
    }

    /// What the session and the workspaces keep of it, and what a new tab takes over.
    pub(super) fn view(self) -> ViewMode {
        if self.columns { ViewMode::Columns } else { self.rest }
    }

    /// `view` was chosen in the tab. Tiles that the folder keeps (`kept`) say nothing about the other folders.
    fn choose(&mut self, view: ViewMode, kept: bool) {
        self.columns = view == ViewMode::Columns;
        match view {
            ViewMode::List => self.rest = ViewMode::List,
            ViewMode::Grid | ViewMode::Names | ViewMode::Cards | ViewMode::Photos | ViewMode::Tree if !kept => {
                self.rest = view;
            }
            _ => {}
        }
    }
}

/// Settings → "Each folder keeps its own view".
pub(super) fn views_per_folder(cx: &App) -> bool {
    Prefs::one(cx, |settings| settings.folder.per_folder_views)
}

impl Explorer {
    /// Shows the active tab's items as tiles of `size`: as the photos they are, which have the same sizes, or as a grid.
    pub fn show_tiles(&mut self, size: TileSize, cx: &mut Context<Self>) {
        self.set_tile_size(size, None, cx);
        if !self.active_tab().is_some_and(|tab| tab.view.zooms()) {
            self.set_view(ViewMode::Grid, None, cx);
        }
    }

    /// Shows a tab's items (the active tab's by default) as a list, as tiles or in columns: from now on in the folder
    /// it is in, in the results it shows, or in all of the tab, as the module's notes say.
    pub fn set_view(&mut self, view: ViewMode, tab: Option<TabId>, cx: &mut Context<Self>) {
        // Columns are for walking about. A window that answers a program's dialog has none, and lists what it asks for.
        if view == ViewMode::Columns && self.choosing().is_some() {
            return;
        }
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let per_folder = views_per_folder(cx);
        let followed = self.follows_the_folder(Some(id), cx);
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let (shown, was) = (tab.view, tab.usual);
        let mut usual = was;
        // Results keep to themselves what is chosen for them.
        if !per_folder || tab.find.is_none() {
            let kept = per_folder && view != ViewMode::Columns && !tab.location.is_this_pc();
            if kept && self.memory.folder_view(&tab.location).and_then(|own| own.view) != Some(view) {
                self.memory.set_folder_view(
                    &tab.location,
                    Some(FolderViewPatch {
                        view: Some(view),
                        ..Default::default()
                    }),
                    now_ms(),
                );
                cx.emit(ExplorerEvent::MemoryChanged);
            }
            usual.choose(view, kept);
        }
        if (shown, was) == (view, usual) {
            if followed {
                // It looks the same, but was chosen now.
                self.tab_changed(id, cx);
            }
            return;
        }
        self.update_tab(id, |t| {
            t.view = view;
            t.usual = usual;
        });
        if shown != view {
            // Not every view has group headers: the rows can change with it.
            self.rebuild_rows(id, cx);
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
        self.tab_changed(id, cx);
    }

    /// Shows a tab's folder as it is kept: as it opens, and again once a search in it is left. `left` is the place Back
    /// or Forward brings back, whose results are shown as they were.
    pub(super) fn show_as_kept(&mut self, id: TabId, left: Option<&Visit>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let view = if !views_per_folder(cx) {
            tab.usual.view()
        } else if let Some(results) = left.filter(|visit| visit.search.is_some()) {
            results.view
        } else {
            self.kept_view(tab, left.map(|visit| visit.view))
        };
        if view != tab.view {
            self.update_tab(id, |t| t.view = view);
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
    }

    /// Whether a tab's folder can go by what is in it: while each folder has a view of its own, and not in results.
    #[must_use]
    pub fn can_follow_the_folder(&self, tab: Option<TabId>, cx: &App) -> bool {
        let tab = self.tabs.get(&tab.unwrap_or_else(|| self.active_tab_id()));
        views_per_folder(cx) && tab.is_some_and(|tab| tab.find.is_none() && !tab.is_this_pc())
    }

    /// Whether a tab shows its folder as suits what is in it.
    #[must_use]
    pub fn follows_the_folder(&self, tab: Option<TabId>, cx: &App) -> bool {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(tab) = self.tabs.get(&id).filter(|_| self.can_follow_the_folder(tab, cx)) else {
            return false;
        };
        let own = self.memory.folder_view(&tab.location);
        !tab.usual.columns
            && own.is_none_or(|own| own.view.is_none())
            && self.first_layout(tab) == FirstLayout::Adaptive
    }

    /// Forgets the view chosen in a tab's folder (the active tab's by default) and shows it as suits what is in it, now
    /// and from then on.
    pub fn follow_the_folder(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        if !self.can_follow_the_folder(tab, cx) {
            return;
        }
        let Some(folder) = self.tabs.get(&id).map(|tab| tab.location.clone()) else {
            return;
        };
        let change = FolderViewPatch {
            adaptive: true,
            ..Default::default()
        };
        self.memory.set_folder_view(&folder, Some(change), now_ms());
        cx.emit(ExplorerEvent::MemoryChanged);
        self.update_tab(id, |tab| {
            tab.usual.columns = false;
            tab.opened_as = tab.kind;
        });
        self.show_folder_as_kept(&folder, cx);
        self.refresh_views(cx);
        self.tab_changed(id, cx);
    }

    /// How a tab's folder opens without a view of its own.
    fn first_layout(&self, tab: &Tab) -> FirstLayout {
        let adaptive = self.memory.folder_view(&tab.location).is_some_and(|own| own.adaptive);
        if adaptive {
            FirstLayout::Adaptive
        } else {
            habits().first_layout
        }
    }

    /// The view that [`Self::first_layout`] means for a tab's folder, or `None` where that is the tab's own way.
    fn first_view(&self, tab: &Tab) -> Option<ViewMode> {
        Some(match self.first_layout(tab) {
            FirstLayout::AsLeft => return None,
            FirstLayout::Adaptive if habits().adaptive_photos && tab.opened_as.suits_photos() => ViewMode::Photos,
            FirstLayout::Adaptive if tab.opened_as.suits_tiles() => ViewMode::Grid,
            // Columns are for walking about, which a program's dialog has none of.
            FirstLayout::Columns if self.choosing().is_none() => ViewMode::Columns,
            FirstLayout::Adaptive | FirstLayout::Details | FirstLayout::Columns => ViewMode::List,
            FirstLayout::Names => ViewMode::Names,
            FirstLayout::Cards => ViewMode::Cards,
            FirstLayout::Grid => ViewMode::Grid,
            FirstLayout::Tree => ViewMode::Tree,
        })
    }

    /// How a tab shows the folder it is in while each folder keeps its own view: as the folder's own, else as its
    /// kind's, else as folders open that have none, else as it was when the tab `left` it, else as the tab shows such
    /// folders.
    fn kept_view(&self, tab: &Tab, left: Option<ViewMode>) -> ViewMode {
        let of_its_kind = tab.kind.def().view;
        if tab.usual.columns && of_its_kind.is_none() {
            return ViewMode::Columns;
        }
        // Columns are never a folder's, though an old saved state can have them as one.
        let a_folders = |view: &ViewMode| *view != ViewMode::Columns;
        self.memory
            .folder_view(&tab.location)
            .and_then(|own| own.view)
            .filter(a_folders)
            .or(of_its_kind)
            .or_else(|| self.first_view(tab))
            .or_else(|| left.filter(a_folders))
            .unwrap_or(tab.usual.rest)
    }

    /// The view kept for `folder` is gone or another one: the tabs on it show it as it is kept now.
    pub(super) fn show_folder_as_kept(&mut self, folder: &Location, cx: &mut Context<Self>) {
        let on_it: Vec<TabId> = self
            .tabs
            .values()
            .filter(|tab| tab.find.is_none() && same_location(&tab.location, folder))
            .map(|tab| tab.id)
            .collect();
        for id in on_it {
            self.show_as_kept(id, None, cx);
        }
    }

    /// "Each folder keeps its own view" was switched in Settings, or came with imported ones. On, each tab shows its
    /// folder as that is kept; off, each goes on as it is, now in every folder.
    pub(super) fn follow_view_setting(&mut self, cx: &mut Context<Self>) {
        let on = views_per_folder(cx);
        if std::mem::replace(&mut self.view_setting, on) == on {
            return;
        }
        let ids: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in ids {
            if !on {
                self.update_tab(id, |t| t.usual = Usual::of(t.view));
            } else if self.tabs.get(&id).is_some_and(|t| t.find.is_none()) {
                self.show_as_kept(id, None, cx);
            }
        }
        self.save_session(cx);
    }
}
