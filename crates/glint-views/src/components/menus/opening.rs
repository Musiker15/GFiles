//! How the host opens each kind of menu: for the items, a folder's background, a folder and the windows.

use super::folder;
use super::spec::{Entry, Node, Task};
use super::windows::own_run;
use super::{Awaited, FolderHead, LOOK_FIRST, MenuHost, Shown, Waiting, editor_name, folder_entry, kinds};
use super::{Connection, FolderCtx, FolderView, ItemCtx, SidebarSeat, folder_menu, running, shell_menu_fits};
use crate::components::arrange::Arranged;
use crate::components::preview::Cover;
use crate::core_bridge::{self, main_window};
use crate::drops::Asked;
use crate::explorer::DropAction;
use crate::explorer::{same_item, try_explorer};
use crate::kit::prelude::*;
use crate::{aware, persistence, state, t};
use glint_core::shellmenu::Subject;
use glint_model::aware::{Clip, Kind};
use glint_model::entries::{FileEntry, InArchive};
use glint_model::location::Location;
use std::path::Path;

/// The rows for files that were dropped with the right button: what their source allows, what would happen without a
/// question in bold, those of the app (`own`), and a way out.
fn drop_rows(asked: Asked, own: Vec<Node>) -> Vec<Node> {
    let Asked {
        paths,
        folder,
        usual,
        allowed,
    } = asked;
    let shortcuts = if paths.len() == 1 {
        t!("Create shortcut here")
    } else {
        t!("Create shortcuts here")
    };
    let rows = [
        (DropAction::Copy, t!("Copy here"), IconName::Copy),
        (DropAction::Move, t!("Move here"), IconName::FolderInput),
        (DropAction::Link, shortcuts, IconName::Link),
    ];
    let rows = rows.into_iter().filter(|(action, ..)| allowed.contains(action));
    let rows = rows.map(|(action, label, icon)| {
        let (paths, folder) = (paths.clone(), folder.clone());
        let row = Entry::task(label, icon, Task::Drop { paths, folder, action });
        Node::Item(row.usual(action == usual))
    });
    let cancel = Entry::task(t!("Cancel"), IconName::X, Task::Close);
    let divider = (!own.is_empty()).then_some(Node::Separator);
    rows.chain(divider)
        .chain(own)
        .chain([Node::Separator, Node::Item(cancel)])
        .collect()
}

impl MenuHost {
    /// Where a menu asked for with no point goes: the middle of the window, a third of the way down.
    // The file list and grid pass the focused row's place as `at` for the keyboard's menu; this fallback is for
    // a window with no list.
    fn anchor(at: Option<Point<Pixels>>, window: &Window) -> Point<Pixels> {
        at.unwrap_or_else(|| {
            let size = window.viewport_size();
            point(size.width * 0.5, size.height / 3.)
        })
    }

    /// The right-click on a row or on the empty part of the list or grid, or the menu key or Shift+F10 (from
    /// `FileListEvent::ContextMenu`; the grid passes its tile and position).
    ///
    /// `target` is the item pressed (selected already) or the one the keyboard is on; `at` is the pointer, or None
    /// for the keyboard. What is selected gets its menu (the item pressed alone when it isn't part of the
    /// selection); with nothing selected the folder's own menu shows. `shift` is Shift+right-click: Windows' own
    /// menu at once, as in File Explorer, when it has these items or this folder.
    pub fn open_list_menu(
        &mut self,
        pane: usize,
        target: Option<&Path>,
        at: Option<Point<Pixels>>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Self::anchor(at, window);
        let chosen = Self::chosen(pane, target, cx);
        if chosen.is_empty() {
            return self.open_background_menu(pane, Some(at), shift, window, cx);
        }
        // Shift+right-click: Windows' own menu at once.
        if shift && shell_menu_fits(&chosen) {
            let items = Subject::chosen(chosen.iter().map(|e| e.path.clone()).collect());
            return self.show_windows_menu(items, at, window, cx);
        }
        // What the menu says from what is found out and isn't known yet is asked for at once ([`Self::look`]),
        // and the menu waits up to [`LOOK_FIRST`] for it. It opens the moment every item's answers are in, or when
        // the run that looks for them has ended. What is suggested is decided once, when the menu opens. A
        // selection bigger than [`aware::MOST_TO_LOOK_AT`] isn't probed, so its menu opens at once.
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        if let Some(aware) = aware::try_shared(cx).filter(|_| chosen.len() <= aware::MOST_TO_LOOK_AT) {
            aware.update(cx, |aware, cx| Self::look(aware, &chosen, cx));
            if !Self::answered(&aware, &chosen, cx) {
                let turn = self.opening;
                let wake = cx.subscribe_in(&aware, window, move |this, aware, _: &aware::Answered, window, cx| {
                    this.wake(turn, aware, window, cx);
                });
                self.waiting = Some(Waiting {
                    turn,
                    pane,
                    what: Awaited::Items(chosen),
                    at,
                    _wake: wake,
                });
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(LOOK_FIRST).await;
                    this.update_in(cx, |this, window, cx| this.open_waiting(turn, window, cx))
                        .ok();
                })
                .detach();
                return;
            }
        }
        self.open_items(pane, chosen, at, window, cx);
    }

    /// Asks at once about what a menu for `entries` says: everything about one item, and only whether Windows
    /// marked each of several as downloaded (for Unblock).
    fn look(aware: &mut aware::Aware, entries: &[FileEntry], cx: &mut Context<aware::Aware>) {
        if entries.len() == 1 {
            aware.look_now(entries, cx);
        } else {
            aware.look_now_for(entries, Kind::Origin, cx);
        }
    }

    /// Whether what [`Self::look`] asks about `entries` has come in, or can't.
    fn answered(aware: &Entity<aware::Aware>, entries: &[FileEntry], cx: &App) -> bool {
        let aware = aware.read(cx);
        match entries {
            [entry] => aware.answered(entry),
            _ => entries.iter().all(|entry| aware.answered_about(entry, Kind::Origin)),
        }
    }

    /// Aware has kept answers or finished a run: the waiting menu opens if what it waits for is all known.
    fn wake(&mut self, turn: u64, aware: &Entity<aware::Aware>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting.as_ref().filter(|waiting| waiting.turn == turn) else {
            return;
        };
        if waiting
            .what
            .entries()
            .is_some_and(|entries| Self::answered(aware, entries, cx))
        {
            self.open_waiting(turn, window, cx);
        }
    }

    /// The menu that waited is shown, unless another was asked for (or this one closed) since.
    fn open_waiting(&mut self, turn: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening != turn {
            return;
        }
        match self.waiting.take() {
            Some(Waiting {
                pane,
                what: Awaited::Items(chosen),
                at,
                ..
            }) => {
                self.open_items(pane, chosen, at, window, cx);
            }
            Some(Waiting {
                pane,
                what: Awaited::Folder(folder),
                at,
                ..
            }) => self.show_background(pane, at, folder, window, cx),
            None => {}
        }
    }

    /// Shows the item menu for `chosen` (never empty) at `at`.
    fn open_items(
        &mut self,
        pane: usize,
        chosen: Vec<FileEntry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut ctx = self.item_ctx(pane, cx);
        // Tags are read by the path as text, so an item whose path isn't Unicode has none.
        ctx.data.read_tags(cx, chosen.iter().filter_map(|e| e.path.to_str()));
        let nodes = Self::item_nodes(&chosen, &mut ctx, cx);
        let label = t!("Item menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: chosen,
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The item menu for `entries` as they are, at `at`: items the tab's rows don't hold, such as the disk usage
    /// map's items deeper than its folder. With none, the folder's own menu.
    pub fn open_entries_menu(
        &mut self,
        pane: usize,
        entries: Vec<FileEntry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return self.open_background_menu(pane, Some(at), false, window, cx);
        }
        let mut ctx = self.item_ctx(pane, cx);
        // Tags are read by the path as text, so an item whose path isn't Unicode has none.
        ctx.data.read_tags(cx, entries.iter().filter_map(|e| e.path.to_str()));
        let nodes = Self::item_nodes(&entries, &mut ctx, cx);
        let label = t!("Item menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: entries,
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The folder's own menu: right-click on the empty part of the list, the grid, or a folder with nothing
    /// selected for the keyboard. With `shift` it is Windows' own for the folder's empty space.
    ///
    /// For a real folder on a drive, its date is read off the UI thread first
    /// ([`crate::explorer::Explorer::folder_date`]): with it, the folder's own menu and its row in the parent's list
    /// share what Aware finds out until the folder changes. Then what isn't known about it yet (its size, what a build
    /// left in it) is asked for at once, and the menu waits for it as the item menus do (`LOOK_FIRST`, the read
    /// included), so that its Suggested rows can offer "Clean up…" in a project folder; what comes in later, the date
    /// too, still goes into its head.
    pub fn open_background_menu(
        &mut self,
        pane: usize,
        at: Option<Point<Pixels>>,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = Self::anchor(at, window);
        let space = || folder::space_shown(try_explorer(cx)?.read(cx).pane_tab(pane)?);
        if let Some(space) = shift.then(space).flatten() {
            return self.show_windows_menu(space, at, window, cx);
        }
        self.opening = self.opening.wrapping_add(1);
        self.waiting = None;
        if let (Some(aware), Some(explorer), Some(path)) =
            (aware::try_shared(cx), try_explorer(cx), Self::folder_shown(pane, cx))
        {
            let turn = self.opening;
            let wake = cx.subscribe_in(&aware, window, move |this, aware, _: &aware::Answered, window, cx| {
                this.wake(turn, aware, window, cx);
            });
            self.waiting = Some(Waiting {
                turn,
                pane,
                what: Awaited::Folder(None),
                at,
                _wake: wake,
            });
            let date = explorer.read(cx).folder_date(&path);
            cx.spawn_in(window, async move |this, cx| {
                let folder = folder_entry(&path, date.await);
                this.update_in(cx, |this, window, cx| this.dated(turn, folder, window, cx))
                    .ok();
            })
            .detach();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(LOOK_FIRST).await;
                this.update_in(cx, |this, window, cx| this.open_waiting(turn, window, cx))
                    .ok();
            })
            .detach();
            return;
        }
        self.show_background(pane, at, None, window, cx);
    }

    /// The open folder's date was read ([`Self::open_background_menu`]): what isn't known about the folder is
    /// asked for at once. The menu that waits for it opens when that is known, at once if nothing is left to ask;
    /// a menu that opened before the date came in follows what is found out from now on.
    fn dated(&mut self, turn: u64, folder: FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(aware) = aware::try_shared(cx) else { return };
        if let Some(waiting) = self.waiting.as_mut().filter(|waiting| waiting.turn == turn) {
            aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&folder), cx));
            let answered = aware.read(cx).answered(&folder);
            waiting.what = Awaited::Folder(Some(folder));
            if answered {
                self.open_waiting(turn, window, cx);
            }
            return;
        }
        let Some(head) = self
            .open
            .as_mut()
            .and_then(|open| open.folder.as_mut())
            .filter(|head| head.entry.is_none() && same_item(Path::new(&head.path), &folder.path))
        else {
            return;
        };
        aware.update(cx, |aware, cx| aware.look_now(std::slice::from_ref(&folder), cx));
        head.entry = Some(folder);
        self.follow_answers(cx);
    }

    /// The folder `pane` shows, when Aware can find out about it; None when it isn't a plain folder on a drive
    /// (search results, an archive, a phone's folder, a folder with no access, the Recycle Bin, This PC).
    fn folder_shown(pane: usize, cx: &App) -> Option<String> {
        let explorer = try_explorer(cx)?;
        let ex = explorer.read(cx);
        let tab = ex.pane_tab(pane)?;
        let plain =
            tab.find.is_none() && tab.archive().is_none() && tab.no_access().is_none() && !tab.location.is_on_device();
        // Aware and the menus name the folder as text.
        (plain && !tab.is_recycle_bin() && tab.location.is_folder_path()).then(|| tab.location.text().into_owned())
    }

    /// Shows the folder's own menu at `at`, with what is known about the folder now. `dated` is the open folder as
    /// Aware keeps what it finds out about it, once its date has been read.
    fn show_background(
        &mut self,
        pane: usize,
        at: Point<Pixels>,
        dated: Option<FileEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(explorer) = try_explorer(cx) else { return };
        let (folder, view, title, rows) = {
            let ex = explorer.read(cx);
            let settings = state::settings(cx);
            let Some(tab) = ex.pane_tab(pane) else { return };
            let restore_shown = (tab.is_recycle_bin() && !tab.rows.is_empty()).then(|| {
                let label = restore_label(tab.rows.len(), tab.entries().len());
                (label, tab.rows.iter().map(|e| e.path.clone()).collect())
            });
            let look = folder::Look {
                view: tab.view,
                sort: tab.sort,
                group: tab.group.by,
                hidden: settings.show_hidden,
                preview: settings.preview.show_preview_pane,
                tile: tab.tile_size(settings),
            };
            let folder = tab.location.clone();
            // The title names the folder by its text.
            let title = Self::folder_title(&folder.text(), cx);
            (
                folder,
                FolderView {
                    find: tab.find.is_some(),
                    archive: tab.archive().cloned(),
                    no_access: tab.no_access().copied(),
                    from_index: tab.listing.as_ref().is_some_and(|l| l.from_index),
                    tab: Some(tab.id),
                    restore_shown,
                    look,
                    arranged: Arranged::of(tab, cx),
                },
                title,
                tab.rows.count(),
            )
        };
        let mut ctx = self.folder_ctx(&folder, cx);
        ctx.view = Some(view);
        ctx.own_new = super::of_the_app::for_new(cx);
        let nodes = super::of_the_app::with_folders(folder_menu(&folder, true, &ctx), cx);
        let nodes = Self::fitted(nodes, false, cx);
        // The tab may have gone to another folder while the menu waited.
        let follow = Self::folder_shown(pane, cx).map(|path| FolderHead {
            entry: dated.filter(|entry| same_item(&entry.path, Path::new(&path))),
            path,
            title: title.clone(),
            items: Some(rows),
        });
        let probed = follow
            .as_ref()
            .and_then(|head| head.entry.as_ref())
            .and_then(|entry| aware::try_shared(cx)?.read(cx).probed(entry).cloned());
        let nodes = Self::folder_nodes(nodes, title, Some(rows), probed.as_ref(), cx);
        let label = t!("Folder menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: Vec::new(),
                folder: follow,
            },
            window,
            cx,
        );
    }

    /// The menu of the head of group `group` in pane `pane`.
    pub fn open_group_menu(
        &mut self,
        pane: usize,
        group: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(explorer) = try_explorer(cx) else { return };
        let nodes = {
            let Some(rows) = explorer.read(cx).pane_tab(pane).map(|tab| &tab.rows) else {
                return;
            };
            let Some(name) = rows.group_called(group) else { return };
            crate::components::arrange::head_rows(name, rows.is_closed(group))
        };
        let label = t!("Group menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: Vec::new(),
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The menu that asks what to do with files that the right button dropped at `at`.
    pub fn open_drop_menu(&mut self, asked: Asked, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(explorer) = try_explorer(cx) else { return };
        let pane = explorer.read(cx).active_pane();
        let own = super::of_the_app::for_dropped(&asked.paths, &asked.folder, cx);
        self.show(
            Shown {
                nodes: drop_rows(asked, own),
                at,
                pane,
                label: t!("Drop menu"),
                targets: Vec::new(),
                folder: None,
            },
            window,
            cx,
        );
    }

    /// The menu of a folder that isn't the one shown: a tile of This PC, a folder of a path.
    pub fn open_folder_menu(
        &mut self,
        folder: &Location,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_sidebar_menu(folder, SidebarSeat::default(), at, window, cx);
    }

    /// The menu of a place or a folder in the sidebar. `seat` is where it is there.
    pub fn open_sidebar_menu(
        &mut self,
        folder: &Location,
        seat: SidebarSeat,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = try_explorer(cx).map_or(0, |e| e.read(cx).active_pane());
        let mut ctx = self.folder_ctx(folder, cx);
        ctx.seat = seat;
        // A right click on "This PC" in the path is there on This PC too.
        let is_shown = folder.is_this_pc()
            && try_explorer(cx).is_some_and(|e| e.read(cx).current_location() == folder)
            && !super::of_the_app::covered(cx);
        let nodes = super::of_the_app::with_own(folder_menu(folder, is_shown, &ctx), folder, cx);
        let nodes = Self::fitted(nodes, false, cx);
        // The title names the folder by its text.
        // This PC is no folder, and a head would show it as one.
        let nodes = if folder.is_this_pc() {
            nodes
        } else {
            Self::folder_nodes(nodes, Self::folder_title(&folder.text(), cx), None, None, cx)
        };
        let label = t!("Folder menu");
        self.show(
            Shown {
                nodes,
                at,
                pane,
                label,
                targets: Vec::new(),
                folder: None,
            },
            window,
            cx,
        );
    }

    /// Windows' own menu alone for `subject` at `at` in the window: File Explorer's "Show more
    /// options", for Shift+right-click and for the row found by typing. The shell draws and runs it, on the UI thread's
    /// message loop, outside every GPUI callback; what is Glint's own of it (`own_run`) comes back and runs here.
    pub fn show_windows_menu(
        &mut self,
        subject: Subject,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(cx);
        #[cfg(any(test, feature = "test-support"))]
        self.shell_calls.borrow_mut().push((subject.clone(), at));
        // Headless tests can't show the shell's menu.
        if cfg!(any(test, feature = "test-support")) {
            return;
        }
        let Some(main) = main_window(cx) else {
            window.push_notification(
                Notification::error(t!("Windows didn't answer")).title(t!("Couldn't show Windows' menu")),
                cx,
            );
            return;
        };
        let focus = window.focused(cx);
        let (x, y) = (f64::from(f32::from(at.x)), f64::from(f32::from(at.y)));
        let pane = try_explorer(cx).map_or(0, |e| e.read(cx).active_pane());
        let cover = Cover::new(cx);
        cx.spawn_in(window, async move |this, cx| {
            let chosen = core_bridge::call(glint_core::shellmenu::shell_menu(main, subject.clone(), x, y)).await;
            drop(cover);
            this.update_in(cx, |this, window, cx| match chosen {
                Ok(choice) => {
                    let Some(own) = choice.and_then(|choice| own_run(choice, &subject)) else {
                        return;
                    };
                    if let Some(focus) = &focus {
                        focus.focus(window, cx);
                    }
                    this.run(own, pane, at, window, cx);
                }
                Err(reason) => {
                    window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't show Windows' menu")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// The items to act on: what is selected in `pane`, in the order shown, or the item named when it isn't part of the
    /// selection.
    fn chosen(pane: usize, target: Option<&Path>, cx: &App) -> Vec<FileEntry> {
        let Some(explorer) = try_explorer(cx) else {
            return Vec::new();
        };
        let ex = explorer.read(cx);
        let Some(tab) = ex.pane_tab(pane) else {
            return Vec::new();
        };
        let mut chosen: Vec<FileEntry> = if tab.selection.is_empty() {
            Vec::new()
        } else {
            tab.rows.chosen(&tab.selection).into_iter().cloned().collect()
        };
        if let Some(path) = target
            && !chosen.iter().any(|e| e.path == path)
        {
            chosen = tab.rows.iter().find(|e| e.path == path).cloned().into_iter().collect();
        }
        chosen
    }

    /// The facts about `pane` that decide the item menu's items.
    pub(super) fn item_ctx(&self, pane: usize, cx: &App) -> ItemCtx {
        let mut ctx = ItemCtx {
            pane,
            data: self.data.clone(),
            properties_together: running::app_shows_properties(cx),
            ..ItemCtx::default()
        };
        ctx.editor_path = state::editor(cx).unwrap_or_default();
        ctx.editor_name = editor_name(&ctx.editor_path);
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned.clone_from(&app.pinned);
        }
        let Some(explorer) = try_explorer(cx) else { return ctx };
        let ex = explorer.read(cx);
        if let Some(tab) = ex.pane_tab(pane) {
            // The menus name the folder as text.
            ctx.folder = tab.location.text().into_owned();
            ctx.find = tab.find.is_some();
            ctx.archive = tab.archive().cloned();
        }
        ctx.split = ex.is_split();
        ctx.tiles = !ex.is_dual();
        if ctx.split {
            const MOST_TO_PAIR: usize = 64;
            let other = ex.other_pane(ex.active_pane());
            if let Some(tab) = other.and_then(|other| ex.pane_tab(other)) {
                if tab.ready
                    && tab.location.is_folder_path()
                    && tab.find.is_none()
                    && tab.archive().is_none_or(InArchive::changeable)
                    && tab.no_access().is_none()
                {
                    ctx.other_folder = Some(ex.tab_name(&tab.location));
                    ctx.other_archive = tab.archive().is_some();
                }
                // The menu asks only whether exactly one file is chosen there (to compare with): two say "more than
                // one" as well as all of them do, and a selection of more than a few dozen is never that one file (the
                // dock's own limit for a pair). A big selection there was gone through, and copied whole, at every
                // key press here.
                if tab.selection.len() <= MOST_TO_PAIR {
                    ctx.other_selected = tab
                        .rows
                        .chosen(&tab.selection)
                        .into_iter()
                        .filter(|e| !e.dir && kinds::on_disk(e))
                        .take(2)
                        .cloned()
                        .collect();
                }
                if tab.archive().is_none() {
                    // The menus name the other pane's folder as text.
                    ctx.other_listing = tab
                        .shared_entries()
                        .map(|entries| (tab.location.text().into_owned(), entries));
                }
            }
        }
        ctx
    }

    /// The facts about `folder` that decide the folder menu's items (not its view, which only a pane has).
    fn folder_ctx(&self, folder: &Location, cx: &App) -> FolderCtx {
        let mut ctx = FolderCtx {
            data: self.data.clone(),
            ..FolderCtx::default()
        };
        if let Some(aware) = aware::try_shared(cx) {
            let clip = aware.read(cx).clip();
            ctx.files_on_clipboard = matches!(clip, Clip::Files { .. });
            ctx.files_to_come = matches!(clip, Clip::Promised);
        }
        ctx.beside = try_explorer(cx).map(|e| e.read(cx).active_pane());
        // What Undo would take back, said in the menu's Undo.
        ctx.data.undo = try_explorer(cx).and_then(|e| e.read(cx).next_undo().map(|(_, what)| what.clone()));
        ctx.data.read_quick(cx);
        if let Some(app) = persistence::app(cx) {
            ctx.pinned.clone_from(&app.pinned);
            // The top of a Windows share's connection (its own path) can be edited and removed.
            ctx.remote = app
                .remotes
                .iter()
                // A connection keeps its share's path as text.
                .find(|r| glint_model::paths::same_path(&r.endpoint, &folder.text()))
                .map(|r| Connection {
                    id: r.id.clone(),
                    name: r.name.clone(),
                });
        }
        ctx
    }
}

/// The folder menu's row that restores the Recycle Bin's items: all of them, or the `shown` ones a search or filter
/// leaves of `all`.
pub(super) fn restore_label(shown: usize, all: usize) -> SharedString {
    if shown == all {
        t!("Restore all items")
    } else {
        t!(
            "Restore the {items} shown",
            items = glint_model::format::plural(shown, "item")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_asks_with_what_would_happen_in_bold() {
        let rows = |allowed: &[DropAction]| {
            let asked = Asked {
                paths: vec!["C:\\a.txt".into(), "C:\\b.txt".into()],
                folder: "C:\\x".into(),
                usual: DropAction::Move,
                allowed: allowed.to_vec(),
            };
            let rows = drop_rows(asked, Vec::new()).into_iter().filter_map(|node| match node {
                Node::Item(entry) => Some((entry.label.to_string(), entry.usual)),
                _ => None,
            });
            rows.collect::<Vec<_>>()
        };
        let row = |label: &str, usual| (label.to_string(), usual);
        assert_eq!(
            rows(&[DropAction::Copy, DropAction::Move, DropAction::Link]),
            [
                row("Copy here", false),
                row("Move here", true),
                row("Create shortcuts here", false),
                row("Cancel", false)
            ]
        );
        assert_eq!(
            rows(&[DropAction::Copy]),
            [row("Copy here", false), row("Cancel", false)]
        );
    }
}
