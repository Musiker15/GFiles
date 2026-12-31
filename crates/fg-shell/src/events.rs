//! What the window hears: from the explorer, the navigation toolbar, the sidebar and the list, and what it does about
//! it (after `glint-ui/src/workspace/commands/events.rs` and `startup.rs`'s `follow_explorer`).

use crate::actions::explorer;
use crate::connections;
use crate::lego;
use crate::locked;
use crate::notices as said;
use crate::remembered::Remembered;
use crate::settings_tab;
use crate::window::FilesWindow;
use fg_views::home::HomeEvent;
use fg_views::nav_toolbar::NavToolbarEvent;
use fg_views::sidebar::FilesSidebarEvent;
use fg_views::sources::Marked;
use glint_explorer::core_bridge::MAIN;
use glint_explorer::explorer::{AfterRename, Explorer, ExplorerEvent, OPENED_UNASKED, Request, TabId, Wider};
use glint_explorer::persistence;
use glint_explorer::platform::dragdrop::{self, DragEnd, Offer};
use glint_explorer::platform::{file_dialog, launch, secondary};
use glint_kit::kit::prelude::*;
use glint_kit::stage::Anchor;
use glint_kit::t;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_model::store::SavedSearch;
use glint_model::store::ViewMode;
use glint_views::components::address_bar::AddressBarEvent;
use glint_views::components::copy_queue::CopyQueue;
use glint_views::components::disk_usage::DiskUsageEvent;
use glint_views::components::file_grid::{FileGrid, FileGridEvent};
use glint_views::components::file_list::FileListEvent;
use glint_views::components::time_machine::TimeMachineEvent;
use glint_views::components::{menus, preview, status_bar};
use glint_views::{dialogs, notices};
use std::path::{Path, PathBuf};

impl FilesWindow {
    pub(crate) fn on_explorer(
        &mut self,
        model: &Entity<Explorer>,
        event: &ExplorerEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ExplorerEvent::PaneFocused => self.focus_files(window, cx),
            ExplorerEvent::TabsChanged => {
                self.follow_tab(window, cx);
                window.defer(cx, locked::look);
            }
            ExplorerEvent::PrefetchReady => cx.notify(),
            // The same folder read again: files in it have changed.
            ExplorerEvent::ListingChanged { same: true, .. } => cx.defer(crate::git::columns::refresh),
            ExplorerEvent::ListingChanged { same: false, .. } => window.defer(cx, |window, cx| {
                locked::look(window, cx);
                crate::drives::look_at_locked(cx);
            }),
            ExplorerEvent::MemoryChanged => Self::keep(model, cx),
            ExplorerEvent::Notice(notice) => said::show(notice, window, cx),
            // A previous version, a disk image, a file inside an archive: copied out, mounted or extracted, then opened.
            ExplorerEvent::Handoff(handoff) => {
                let handoff = handoff.clone();
                explorer(cx, |e, cx| e.handoff(handoff, cx).detach());
            }
            ExplorerEvent::Operation(notice) if self.tells_of_shelf(notice, window, cx) => {}
            ExplorerEvent::Operation(notice) => notices::show(notice, window, cx),
            ExplorerEvent::Busy(busy) => notices::busy(busy, window, cx),
            ExplorerEvent::Ask(question) => notices::ask(question, window, cx),
            ExplorerEvent::Find(notice) => notices::find(notice, window, cx),
            ExplorerEvent::Archive(notice) => notices::archive(notice, window, cx),
            ExplorerEvent::Action(notice) => notices::action(notice, window, cx),
            ExplorerEvent::FromArchive(job) => {
                let job = job.clone();
                explorer(cx, |_, cx| Explorer::run_archive_job(job, cx).detach());
            }
            ExplorerEvent::BatchRename(paths) => dialogs::batch_rename::open(window, cx, paths),
            ExplorerEvent::QuickLookChanged => preview::quick_look::sync(window, cx),
            // A process of its own, as Glint's: it reads what the first one keeps and writes none of it.
            ExplorerEvent::Request(Request::NewWindow { folder }) => {
                secondary::open_window(window, cx, folder, None, |_, _| {});
            }
            ExplorerEvent::Request(Request::OpenMany { files }) => Self::open_many(files.clone(), window, cx),
            ExplorerEvent::Request(Request::ChangeExtension { tab, path, name, then }) => {
                Self::change_extension(*tab, path, name, then, window, cx);
            }
            ExplorerEvent::Request(
                request @ (Request::DeleteInArchive { .. }
                | Request::TakenInArchive { .. }
                | Request::ArchivePassword { .. }),
            ) => dialogs::in_archive::ask(request, window, cx),
            ExplorerEvent::QueueOpened => self.queue.update(cx, CopyQueue::show),
            _ => {}
        }
    }

    /// Saves the explorer's share of what is kept between runs (`follow_explorer`).
    fn keep(model: &Entity<Explorer>, cx: &mut App) {
        if !crate::keeps(cx) {
            return;
        }
        let kept = model.read(cx).memory().app();
        let Remembered {
            last_folder,
            session,
            visits,
            folder_views,
        } = Remembered::of(kept);
        persistence::update_app(cx, move |app| {
            app.last_folder = last_folder;
            app.session = session;
            app.visits = visits;
            app.folder_views = folder_views;
        });
    }

    /// Asks before opening many files at once (`Workspace::open_many`).
    fn open_many(files: Vec<FileEntry>, window: &mut Window, cx: &mut App) {
        let what = plural(files.len(), "file");
        dialogs::confirm(
            window,
            cx,
            t!("Open files"),
            t!("Open {what}?", what = what),
            t!("Open {what}", what = what),
            dialogs::Question::Plain,
            move |_, cx| explorer(cx, |e, cx| e.open_entries(&files, cx)),
        );
    }

    /// Asks before a file gets another extension, in Files' words (`UIFilesystemHelpers.RenameAsync`).
    fn change_extension(tab: TabId, path: &Path, name: &str, then: &AfterRename, window: &mut Window, cx: &mut App) {
        let (path, name, then) = (path.to_path_buf(), name.to_string(), then.clone());
        let no = dialogs::Choice::leave_and("rename-no", t!("No"), move |_, cx| {
            explorer(cx, |e, _| e.keep_name(tab));
        });
        let yes = dialogs::Choice::new("rename-yes", t!("Yes"), move |_, cx| {
            explorer(cx, |e, cx| {
                e.rename_anyway(tab, &path, &name, then.clone(), cx).detach();
            });
        });
        dialogs::choose(
            window,
            cx,
            t!("Rename"),
            t!(
                "If you change a file name extension, the file might become unusable. Are you sure you want to change it?"
            ),
            vec![no],
            yes,
            dialogs::Question::Plain,
        );
    }

    /// Wakes the server of a share that doesn't answer (`Workspace::wake_server`).
    fn wake_server(path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let server = glint_core::remote::smb::server_of(path).to_string();
        let waking = cx.background_spawn(async move { glint_core::remote::smb::wake(&server) });
        window
            .spawn(cx, async move |cx| {
                if let Err(reason) = waking.await {
                    cx.update(|window, cx| {
                        window.push_notification(
                            Notification::error(reason.to_string()).title(t!("Couldn't wake it")),
                            cx,
                        );
                    })
                    .ok();
                }
            })
            .detach();
    }

    /// Items dragged out of an archive: copied out first, then the copies are dragged on
    /// (`Workspace::drag_from_archive`).
    pub(crate) fn drag_from_archive(paths: Vec<String>, grid: Option<Entity<FileGrid>>, cx: &mut App) {
        let model = glint_explorer::explorer::explorer(cx);
        let extracting = model.update(cx, |e, cx| e.drag_from_archive(paths.clone(), cx));
        cx.spawn(async move |cx| {
            // A failure was told already, and a cancel says nothing.
            let copies = extracting.await;
            let ended = match &copies {
                Ok(copies) => {
                    let dragged = copies.iter().map(PathBuf::from).collect();
                    Some(
                        cx.update(|cx| dragdrop::start_drag_out(cx, MAIN, dragged, Offer::CopyOnly))
                            .await,
                    )
                }
                Err(_) => None,
            };
            cx.update(|cx| {
                // Its tiles stop looking lifted, however the drag ended.
                if let Some(grid) = grid {
                    grid.update(cx, FileGrid::end_drag);
                }
                model.update(cx, |e, cx| match (copies, ended) {
                    (Ok(copies), Some(Ok(DragEnd::Released))) => e.drag_released(&paths, copies, cx),
                    (_, Some(Err(error))) => Explorer::drag_failed(error.to_string(), cx),
                    _ => {}
                });
            });
        })
        .detach();
    }

    pub(crate) fn on_nav(&mut self, event: &NavToolbarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            NavToolbarEvent::ToggleSidebar => self.toggle_sidebar(cx),
            NavToolbarEvent::Refresh => self.refresh(cx),
            NavToolbarEvent::ToggleShelf => self.toggle_shelf(window, cx),
            NavToolbarEvent::ShowQueue => self.queue.update(cx, |queue, cx| {
                if queue.is_open() {
                    queue.hide(cx);
                } else {
                    queue.show(cx);
                }
            }),
            NavToolbarEvent::Address(AddressBarEvent::FocusFiles { first }) => {
                if *first {
                    explorer(cx, |e, cx| {
                        let first = e
                            .active_tab()
                            .and_then(|tab| tab.rows.get(0))
                            .map(|entry| entry.path.clone());
                        if let Some(first) = first {
                            e.select_only(Some(&first), cx);
                        }
                    });
                }
                self.focus_files(window, cx);
            }
            NavToolbarEvent::Address(AddressBarEvent::RunFind { query }) => {
                explorer(cx, |e, cx| e.run_find(query, &Wider::default(), cx).detach());
            }
            NavToolbarEvent::Address(AddressBarEvent::LeaveFind) => explorer(cx, |e, cx| e.leave_find(None, cx)),
            NavToolbarEvent::Address(AddressBarEvent::ClearFind) => explorer(cx, Explorer::clear_find),
            NavToolbarEvent::Address(AddressBarEvent::RerunFind { .. }) => {
                explorer(cx, |e, cx| e.rerun_find(cx).detach());
            }
            NavToolbarEvent::Address(AddressBarEvent::FolderMenu { folder, at }) => {
                self.place_menu(folder, *at, window, cx);
            }
        }
    }

    pub(crate) fn on_sidebar(&mut self, event: &FilesSidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FilesSidebarEvent::Search(search) => run_search(search, cx),
            FilesSidebarEvent::OpenAll(search) => self.open_all(search, window, cx),
            FilesSidebarEvent::Connection(ask) => connections::asked(ask, window, cx),
            FilesSidebarEvent::Locked(ask) => locked::asked(ask, window, cx),
            FilesSidebarEvent::Opened => self.focus_files(window, cx),
            FilesSidebarEvent::ContextMenu(place, at) => self.place_menu(place, *at, window, cx),
        }
    }

    /// Opens the files with a tag, as a selection opens: many are asked about first, and folders open only where there
    /// is no file, the first of them.
    fn open_all(&self, search: &SavedSearch, window: &Window, cx: &mut Context<Self>) {
        let finding = self.sidebar.read(cx).all_marked(search, cx);
        cx.spawn_in(window, async move |_, cx| {
            let Marked { mut entries, complete } = finding.await;
            cx.update(|window, cx| {
                if entries.iter().all(|entry| entry.dir) {
                    entries.truncate(1);
                } else {
                    entries.retain(|entry| !entry.dir);
                }
                if entries.len() > OPENED_UNASKED && !file_dialog::is_one(cx) {
                    Self::open_many(entries, window, cx);
                } else if !entries.is_empty() {
                    explorer(cx, |e, cx| e.open_entries(&entries, cx));
                } else {
                    let says = if complete {
                        t!("Nothing has this tag.")
                    } else {
                        t!("The files under each tag come from instant search, which isn't ready.")
                    };
                    window.push_notification(Notification::info(says), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// What a pane's home page asks for.
    pub(crate) fn on_home(&mut self, event: &HomeEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HomeEvent::ContextMenu(place, at) => self.place_menu(place, *at, window, cx),
            HomeEvent::Search(search) => run_search(search, cx),
            HomeEvent::OpenAll(search) => self.open_all(search, window, cx),
            HomeEvent::Settings(section) => settings_tab::open(*section, window, cx),
        }
    }

    /// What pane `pane`'s list asks for (`Workspace::on_list_event`).
    pub(crate) fn on_list(&mut self, pane: usize, event: &FileListEvent, window: &mut Window, cx: &mut Context<Self>) {
        let tab = glint_explorer::explorer::explorer(cx).read(cx).pane_tab_id(pane);
        match event {
            FileListEvent::SetColumns { columns } => {
                let columns = columns.clone();
                explorer(cx, |e, cx| e.set_columns(columns, cx));
            }
            FileListEvent::ResetFolderView => explorer(cx, |e, cx| {
                let shown = e.tab(tab).map(|tab| tab.location.clone()).unwrap_or_default();
                e.reset_folder_view(&shown, cx);
            }),
            FileListEvent::ShowProperties { path } => menus::ask_for_properties(vec![path.clone()], window, cx),
            FileListEvent::SignInToShare { path } => dialogs::remote::sign_in_to_share(window, cx, path),
            FileListEvent::OpenInFileExplorer { folder } => launch::hand_to_explorer(&[folder.os_text()]),
            FileListEvent::WakeServer { path } => Self::wake_server(path, window, cx),
            FileListEvent::ZoomIn { anchor } => self.zoom_view(pane, true, anchor.clone(), cx),
            FileListEvent::FileLego(recipe) => lego::run(recipe.clone(), window, cx),
            FileListEvent::ContextMenu { target, at, shift } => {
                self.item_menu(pane, target.as_deref(), *at, *shift, window, cx);
            }
            // The zoom's ends: Glint's view gives a little, Files' stands still.
            FileListEvent::Limit { .. } => {}
        }
    }

    /// What pane `pane`'s tiles ask for (`Workspace::on_grid_event`).
    pub(crate) fn on_grid(&mut self, pane: usize, event: &FileGridEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FileGridEvent::ZoomOut { anchor } => self.zoom_view(pane, false, anchor.clone(), cx),
            FileGridEvent::FileLego(recipe) => lego::run(recipe.clone(), window, cx),
            FileGridEvent::ContextMenu { path, position, shift } => {
                self.item_menu(pane, Some(path), Some(*position), *shift, window, cx);
            }
            FileGridEvent::BackgroundContextMenu { position, shift } => {
                // The menu is the folder's: nothing stays selected, as in the list and in Files.
                explorer(cx, |e, cx| e.select_only(None, cx));
                self.background_menu(pane, *position, *shift, window, cx);
            }
            FileGridEvent::DragStart { paths, from_archive } => {
                self.drag_from_grid(pane, paths, *from_archive, window, cx);
            }
            FileGridEvent::Limit { .. } => {}
        }
    }

    /// The tiles `paths` of pane `pane` are dragged: Windows takes them on, to wherever they are let go.
    fn drag_from_grid(
        &self,
        pane: usize,
        paths: &[PathBuf],
        from_archive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(grid) = self.panes.get(&pane).and_then(|views| views.grid.get().cloned()) else {
            return;
        };
        if from_archive {
            // Paths in an archive are text. They are extracted first, and the copies dragged.
            let paths = paths.iter().map(into_text).collect();
            Self::drag_from_archive(paths, Some(grid), cx);
            return;
        }
        // The tab they are in: held over another tab, the drag brings that one to the front.
        let tab = glint_explorer::explorer::explorer(cx).read(cx).pane_tab_id(pane);
        let drag = dragdrop::start_drag_out(cx, MAIN, paths.to_vec(), Offer::Any);
        cx.spawn_in(window, async move |_, cx| {
            let ended = drag.await;
            cx.update(|window, cx| {
                grid.update(cx, FileGrid::end_drag);
                dragdrop::finish_drag(ended, window, cx, |cx| {
                    explorer(cx, |e, cx| e.reload(Some(tab), cx).detach());
                });
            })
            .ok();
        })
        .detach();
    }

    /// The zoom in pane `pane` goes from the list to the smallest tiles (or photos, if it came from there), or from those back to the list, with
    /// `anchor` where it was (`Workspace::zoom_view`).
    fn zoom_view(&mut self, pane: usize, to_grid: bool, anchor: Option<Anchor>, cx: &mut Context<Self>) {
        let place = glint_explorer::explorer::explorer(cx).read(cx).pane_tab(pane);
        let Some((tab, key, view)) = place.map(|tab| (tab.id, tab.view_key(), tab.view)) else {
            return;
        };
        let Some(views) = self.panes.get_mut(&pane) else {
            return;
        };
        views.zoom_to(anchor);
        let to = if to_grid {
            views.zooms_in(tab, &key)
        } else {
            views.zooms_out(tab, key, view);
            ViewMode::List
        };
        explorer(cx, |e, cx| {
            if to_grid {
                // The tiles begin where the list leaves off: a notch back is the list again.
                e.set_tile_size(TileSize::Small, Some(tab), cx);
            }
            e.set_view(to, Some(tab), cx);
        });
    }

    /// What pane `pane`'s disk map asks for (`Workspace::on_usage_event`).
    pub(crate) fn on_usage(
        &mut self,
        pane: usize,
        event: &DiskUsageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DiskUsageEvent::ItemMenu { entries, position } => {
                let entries = entries.clone();
                self.menus.update(cx, |menus, cx| {
                    menus.open_entries_menu(pane, entries, *position, window, cx);
                });
            }
            DiskUsageEvent::FolderMenu { folder, position } => self.place_menu(folder, *position, window, cx),
            DiskUsageEvent::FreeUpSpace { folder } => dialogs::cleanup::open(window, cx, &Location::parse(folder)),
            DiskUsageEvent::EnableInstantSearch => status_bar::index::turn_on(window, cx).detach(),
        }
    }

    /// What Time Machine asks for (`Workspace::on_time_machine_event`).
    pub(crate) fn on_time_machine(event: &TimeMachineEvent, window: &mut Window, cx: &mut App) {
        match event {
            TimeMachineEvent::Restored { folder, path } => {
                let (folder, restored) = (folder.clone(), PathBuf::from(path));
                explorer(cx, |e, cx| {
                    e.reload_folder(&folder, cx);
                    e.flash_paths([restored], cx);
                });
                let name = base_name(path).to_string();
                window.push_notification(Notification::success(t!("Restored {name}", name = name)), cx);
            }
            TimeMachineEvent::Compare { current, staged } => {
                dialogs::compare_files::open(window, cx, staged.clone(), current.clone());
            }
            TimeMachineEvent::Error { title, message } => {
                window.push_notification(Notification::error(message.clone()).title(title.clone()), cx);
            }
        }
    }
}

fn run_search(search: &SavedSearch, cx: &mut App) {
    let search = search.clone();
    explorer(cx, |e, cx| e.run_saved_search(search, cx).detach());
}
