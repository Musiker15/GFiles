//! What one pane shows: the home page, the list, the tiles, the columns, the disk map or Time Machine
//! (`glint_views::components::shown` says which). After `PaneViews`, `build_pane` and `follow_panes` in
//! `glint-ui/src/workspace/mod.rs`, without the flights between them: Files has none.
//!
//! The list is made with the pane; the others when they are first shown, and kept from then on.

use crate::git::GitLine;
use crate::window::FilesWindow;
use fg_views::choices::choices;
use fg_views::clouds::CloudBar;
use fg_views::home::HomePage;
use fg_views::network::NetworkPage;
use fg_views::settings;
use glint_explorer::explorer::{self, TabId};
use glint_explorer::platform::file_dialog;
use glint_explorer::state;
use glint_kit::kit::fitted;
use glint_kit::kit::prelude::*;
use glint_kit::stage;
use glint_model::entries::FileEntry;
use glint_model::store::ViewMode;
use glint_views::components::columns_view::ColumnsView;
use glint_views::components::compare_bar::CompareBar;
use glint_views::components::disk_usage::DiskUsage;
use glint_views::components::file_grid::FileGrid;
use glint_views::components::file_list::{DragFromArchive, FileList};
use glint_views::components::gallery_months::GalleryMonths;
use glint_views::components::pane_bars::PaneBars;
use glint_views::components::pane_head::PaneHead;
use glint_views::components::readme::{ReadmeCard, readme_of};
use glint_views::components::shown::{Shown, shown_in};
use glint_views::components::time_machine::TimeMachineView;
use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

/// The view of a pane.
#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    /// Glint's way to show a place.
    Place(Shown),
    /// The settings, whose tab is on This PC.
    Settings,
}

impl View {
    fn of(pane: usize, cx: &App) -> Option<Self> {
        let tab = explorer::explorer(cx).read(cx).pane_tab(pane)?;
        if settings::shows(tab, cx) {
            return Some(Self::Settings);
        }
        shown_in(pane, cx).map(Self::Place)
    }

    fn draws_list(self) -> bool {
        matches!(self, Self::Place(shown) if shown.draws_list())
    }
}

/// The folder or search a pane is on, and the view it has it in.
#[derive(Clone, Debug, PartialEq)]
struct Showing {
    tab: TabId,
    key: String,
    shown: View,
}

impl Showing {
    fn of(pane: usize, cx: &App) -> Option<Self> {
        let shown = View::of(pane, cx)?;
        let tab = explorer::explorer(cx).read(cx).pane_tab(pane)?;
        Some(Self {
            tab: tab.id,
            key: tab.view_key(),
            shown,
        })
    }
}

/// The listing a README was looked for in, and which file that is.
type Looked = (Weak<[FileEntry]>, Option<FileEntry>);

/// One pane's views.
pub(crate) struct PaneViews {
    pane: usize,
    pub(crate) home: Entity<HomePage>,
    network: Option<Entity<NetworkPage>>,
    pub(crate) list: Entity<FileList>,
    /// Shared with the pane's spotter, which must not read the window: it is asked while the window works.
    pub(crate) grid: Rc<OnceCell<Entity<FileGrid>>>,
    columns: Option<Entity<ColumnsView>>,
    usage: Option<Entity<DiskUsage>>,
    time_machine: Option<Entity<TimeMachineView>>,
    /// Over the view while the panes are compared; it draws nothing else.
    compare: Entity<CompareBar>,
    /// Over that: what a search found and how to go on with it. It draws nothing where a folder is listed from the disk.
    bars: Entity<PaneBars>,
    /// Says that `OneDrive` doesn't run, over its folders.
    cloud: Entity<CloudBar>,
    /// The folder's head, where one is wanted.
    head: Entity<PaneHead>,
    /// The Gallery's months.
    months: Entity<GalleryMonths>,
    readme: Option<Entity<ReadmeCard>>,
    looked: Option<Looked>,
    /// What its status line says of its repository.
    pub(crate) git: Entity<GitLine>,
    showing: Option<Showing>,
    /// Where the zoom asked the next view to be: at the item it was over.
    anchor: Option<stage::Anchor>,
    /// Which view the zoom went out of to the list, and in which tab and folder: it goes back into that one.
    zoomed_out: Option<(TabId, String, ViewMode)>,
    subscriptions: Vec<Subscription>,
}

impl PaneViews {
    pub(crate) fn new(pane: usize, home: Entity<HomePage>, window: &mut Window, cx: &mut Context<FilesWindow>) -> Self {
        let list = cx.new(|cx| FileList::new(pane, window, cx));
        let grid: Rc<OnceCell<Entity<FileGrid>>> = Rc::default();
        // Where the pane draws an item, for what opens out of one (Quick Look).
        let (rows, tiles) = (list.clone(), grid.clone());
        stage::set_spotter(
            cx,
            pane,
            Rc::new(move |path, window, cx| match shown_in(pane, cx) {
                Some(Shown::List | Shown::Columns) => rows.read(cx).spot_of(path, window),
                Some(Shown::Grid) => tiles.get()?.read(cx).spot_of(path),
                _ => None,
            }),
        );
        let subscriptions = vec![
            cx.subscribe_in(&list, window, move |this, _, event, window, cx| {
                this.on_list(pane, event, window, cx);
            }),
            cx.subscribe_in(&home, window, |this, _, event, window, cx| {
                this.on_home(event, window, cx);
            }),
            cx.subscribe_in(&list, window, |_, _, event: &DragFromArchive, _, cx| {
                FilesWindow::drag_from_archive(event.paths.clone(), None, cx);
            }),
        ];
        Self {
            pane,
            home,
            network: None,
            list,
            grid,
            columns: None,
            usage: None,
            time_machine: None,
            compare: cx.new(|cx| CompareBar::new(pane, window, cx)),
            bars: cx.new(|cx| PaneBars::new(pane, window, cx)),
            cloud: cx.new(|cx| CloudBar::new(pane, cx)),
            head: cx.new(|cx| PaneHead::new(pane, window, cx)),
            months: cx.new(|cx| GalleryMonths::new(pane, window, cx)),
            readme: None,
            looked: None,
            git: cx.new(GitLine::new),
            showing: None,
            anchor: None,
            zoomed_out: None,
            subscriptions,
        }
    }

    /// Asks the view the zoom goes on to for `anchor`.
    pub(crate) fn zoom_to(&mut self, anchor: Option<stage::Anchor>) {
        self.anchor = anchor;
    }

    /// The zoom goes from `view` to the list, in `tab` at the place `key`.
    pub(crate) fn zooms_out(&mut self, tab: TabId, key: String, view: ViewMode) {
        self.zoomed_out = Some((tab, key, view));
    }

    /// The view the zoom goes back into from the list in `tab` at the place `key`: the one it came out of there, or the grid.
    pub(crate) fn zooms_in(&mut self, tab: TabId, key: &str) -> ViewMode {
        let left = self.zoomed_out.take();
        left.filter(|(of, there, _)| *of == tab && there == key)
            .map_or(ViewMode::Grid, |(.., view)| view)
    }

    /// Makes `shown`'s view, the first time it is wanted.
    fn make(&mut self, shown: View, window: &mut Window, cx: &mut Context<FilesWindow>) {
        let pane = self.pane;
        let View::Place(shown) = shown else {
            settings::view(window, cx);
            return;
        };
        match shown {
            Shown::Grid if self.grid.get().is_none() => {
                let grid = cx.new(|cx| FileGrid::new(pane, window, cx));
                self.subscriptions
                    .push(cx.subscribe_in(&grid, window, move |this, _, event, window, cx| {
                        this.on_grid(pane, event, window, cx);
                    }));
                self.grid.set(grid).ok();
            }
            Shown::Network if self.network.is_none() => {
                let network = cx.new(|cx| NetworkPage::new(pane, cx));
                self.subscriptions
                    .push(cx.subscribe_in(&network, window, |this, _, event, window, cx| {
                        this.on_home(event, window, cx);
                    }));
                self.network = Some(network);
            }
            Shown::Columns if self.columns.is_none() => {
                let columns = cx.new(|cx| ColumnsView::new(pane, window, cx));
                // The columns draw the pane's own list between the folder above and the one selected.
                let list = self.list.clone();
                columns.update(cx, |columns, cx| columns.set_center(list.into(), cx));
                self.columns = Some(columns);
            }
            Shown::DiskUsage if self.usage.is_none() => {
                let usage = cx.new(|cx| DiskUsage::new(pane, window, cx));
                self.subscriptions
                    .push(cx.subscribe_in(&usage, window, move |this, _, event, window, cx| {
                        this.on_usage(pane, event, window, cx);
                    }));
                self.usage = Some(usage);
            }
            Shown::TimeMachine if self.time_machine.is_none() => {
                let moments = cx.new(|cx| TimeMachineView::new(pane, window, cx));
                self.subscriptions
                    .push(cx.subscribe_in(&moments, window, |_, _, event, window, cx| {
                        FilesWindow::on_time_machine(event, window, cx);
                    }));
                self.time_machine = Some(moments);
            }
            _ => {}
        }
    }

    /// The explorer changed: the view the pane shows now is there, one that went out of sight lets go of what it
    /// kept, and between the rows and the tiles the same item stays in view. None when the pane shows the view it did;
    /// else whether the one that gave way had the keyboard.
    pub(crate) fn follow(&mut self, window: &mut Window, cx: &mut Context<FilesWindow>) -> Option<bool> {
        let now = Showing::of(self.pane, cx);
        if now == self.showing {
            return None;
        }
        let before = std::mem::replace(&mut self.showing, now.clone());
        let was = before.as_ref().map(|before| before.shown);
        let is = now.as_ref().map(|now| now.shown);
        if was == is {
            return None;
        }
        let had_keyboard = was.is_some_and(|was| self.has_keyboard(was, window, cx));
        if let Some(is) = is {
            self.make(is, window, cx);
        }
        if is == Some(View::Place(Shown::Network)) {
            NetworkPage::shown(cx);
        }
        let zoomed = self.anchor.take();
        let same_place = matches!((&before, &now), (Some(a), Some(b)) if a.tab == b.tab && a.key == b.key);
        let rows = |shown: Option<View>| shown.is_some_and(View::draws_list);
        let grid_view = Some(View::Place(Shown::Grid));
        if let Some(grid) = self.grid.get().cloned() {
            if rows(was) && is == grid_view && same_place {
                let anchor = zoomed.or_else(|| self.list.read(cx).anchor_at(None, window));
                grid.update(cx, |grid, cx| grid.arrive(anchor, None, cx));
            } else if was == grid_view {
                if rows(is) && same_place {
                    let anchor = zoomed.or_else(|| grid.read(cx).anchor_at(None));
                    self.list.update(cx, |list, cx| list.arrive(anchor, None, cx));
                }
                // It holds the tiles' pictures until it is told to let go.
                grid.update(cx, FileGrid::pause);
            }
        }
        if rows(was) && !rows(is) {
            self.list.update(cx, FileList::pause);
        }
        Some(had_keyboard)
    }

    /// The card with the folder's README is there where the settings want one and the folder has one that is listed from
    /// the disk (`Workspace::sync_readmes`).
    pub(crate) fn follow_readme(&mut self, cx: &mut Context<FilesWindow>) {
        // A window that answers a dialog keeps its room for the files.
        let wanted = state::settings(cx).folder.show_readme
            && !file_dialog::is_one(cx)
            && matches!(View::of(self.pane, cx), Some(View::Place(Shown::List | Shown::Grid)));
        let explorer = explorer::explorer(cx).read(cx);
        let listed = explorer
            .pane_tab(self.pane)
            .filter(|tab| wanted && tab.find.is_none() && tab.location.is_folder_path())
            .and_then(|tab| tab.listing.as_ref())
            .filter(|listing| !listing.from_index)
            .map(|listing| listing.entries.clone());
        let found = listed.and_then(|entries| match &self.looked {
            // Every key pressed comes by here: the same listing is looked through once.
            Some((seen, found)) if std::ptr::addr_eq(Weak::as_ptr(seen), Arc::as_ptr(&entries)) => found.clone(),
            _ => {
                let found = readme_of(&entries).cloned();
                self.looked = Some((Arc::downgrade(&entries), found.clone()));
                found
            }
        });
        match (found, &self.readme) {
            (Some(entry), Some(card)) => card.update(cx, |card, cx| card.set_entry(entry, cx)),
            (Some(entry), None) => self.readme = Some(cx.new(|cx| ReadmeCard::new(entry, cx))),
            (None, _) => self.readme = None,
        }
    }

    /// Whether the view `shown` has the keyboard.
    fn has_keyboard(&self, shown: View, window: &Window, cx: &App) -> bool {
        let View::Place(shown) = shown else {
            return settings::drawn(cx).is_some_and(|view| view.read(cx).focus_handle().contains_focused(window, cx));
        };
        let handle = match shown {
            Shown::List | Shown::Columns => Some(self.list.focus_handle(cx)),
            Shown::Grid => self.grid.get().map(|grid| grid.read(cx).focus_handle().clone()),
            Shown::DiskUsage => self.usage.as_ref().map(|usage| usage.read(cx).focus_handle().clone()),
            Shown::TimeMachine => self
                .time_machine
                .as_ref()
                .map(|view| view.read(cx).focus_handle().clone()),
            Shown::ThisPc => Some(self.home.read(cx).focus_handle().clone()),
            Shown::Network => self.network.as_ref().map(|page| page.read(cx).focus_handle().clone()),
        };
        handle.is_some_and(|handle| handle.contains_focused(window, cx))
    }

    /// Gives the keyboard to the view shown. False when there is none, or when another is about to be: until
    /// [`Self::follow`] has it, the window keeps the keyboard for it.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) -> bool {
        let now = View::of(self.pane, cx);
        if now != self.showing.as_ref().map(|showing| showing.shown) {
            return false;
        }
        let shown = match now {
            Some(View::Settings) => {
                let Some(view) = settings::drawn(cx) else { return false };
                view.update(cx, |view, cx| view.focus(window, cx));
                return true;
            }
            Some(View::Place(shown)) => Some(shown),
            None => None,
        };
        let handle = match shown {
            Some(Shown::List | Shown::Columns) => {
                self.list.update(cx, |list, cx| list.focus(window, cx));
                return true;
            }
            Some(Shown::Grid) => {
                let Some(grid) = self.grid.get() else { return false };
                grid.update(cx, |grid, cx| grid.focus(window, cx));
                return true;
            }
            Some(Shown::DiskUsage) => self.usage.as_ref().map(|usage| usage.read(cx).focus_handle().clone()),
            Some(Shown::TimeMachine) => self
                .time_machine
                .as_ref()
                .map(|view| view.read(cx).focus_handle().clone()),
            Some(Shown::ThisPc) => Some(self.home.read(cx).focus_handle().clone()),
            Some(Shown::Network) => self.network.as_ref().map(|page| page.read(cx).focus_handle().clone()),
            None => None,
        };
        if let Some(handle) = &handle {
            window.focus(handle, cx);
        }
        handle.is_some()
    }

    /// The pane is gone: what says where it draws things lets go of its views.
    pub(crate) fn let_go(pane: usize, cx: &mut App) {
        stage::set_spotter(cx, pane, Rc::new(|_, _, _| None));
    }

    /// The view shown.
    pub(crate) fn view(&self, cx: &App) -> AnyElement {
        let shown = match View::of(self.pane, cx) {
            Some(View::Settings) => {
                let view = settings::drawn(cx).map(IntoElement::into_any_element);
                return div().size_full().children(view).into_any_element();
            }
            Some(View::Place(shown)) => Some(shown),
            None => None,
        };
        let view = match shown {
            Some(Shown::Grid) => self.grid.get().map(|grid| grid.clone().into_any_element()),
            Some(Shown::Columns) => self.columns.as_ref().map(|columns| columns.clone().into_any_element()),
            Some(Shown::DiskUsage) => self.usage.as_ref().map(|usage| usage.clone().into_any_element()),
            Some(Shown::TimeMachine) => self.time_machine.as_ref().map(|view| view.clone().into_any_element()),
            Some(Shown::Network) => self.network.as_ref().map(|page| page.clone().into_any_element()),
            Some(Shown::ThisPc) | None => Some(self.home.clone().into_any_element()),
            Some(Shown::List) => None,
        };
        let view = view.unwrap_or_else(|| self.list.clone().into_any_element());
        let rows = matches!(shown, Some(Shown::List | Shown::Grid));
        let gallery = explorer::explorer(cx)
            .read(cx)
            .pane_tab(self.pane)
            .is_some_and(|tab| tab.location.is_gallery());
        let view = if rows && gallery {
            row_start()
                .size_full()
                .child(div().flex_1().min_w_0().h_full().child(view))
                .child(div().flex_none().h_full().child(self.months.clone()))
                .into_any_element()
        } else {
            view
        };
        let headed = choices(cx).folder_head && !file_dialog::is_one(cx) && (rows || shown == Some(Shown::Columns));
        let head = headed.then(|| div().flex_none().child(self.head.clone()));
        let over = [
            div().flex_none().child(self.bars.clone()),
            div().flex_none().child(self.cloud.clone()),
            div().flex_none().child(self.compare.clone()),
        ];
        let readme = self.readme.clone().filter(|_| rows);
        let told = self.head.read(cx).told();
        // The head is lower in a narrow pane: it is told how wide this one is before it is drawn.
        fitted(move |bounds, _, _| {
            told.set(f32::from(bounds.size.width));
            col()
                .size_full()
                .children(head)
                .children(over)
                .children(readme.map(|card| div().flex_none().child(card)))
                .child(div().flex_1().min_h_0().child(view))
                .into_any_element()
        })
        .size_full()
        .into_any_element()
    }
}
