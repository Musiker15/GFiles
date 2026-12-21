//! What the window hears: from the explorer, the navigation toolbar, the sidebar and the list, and what it does about
//! it (after `glint-ui/src/workspace/commands/events.rs` and `startup.rs`'s `follow_explorer`).

use crate::actions::explorer;
use crate::notices as said;
use crate::window::FilesWindow;
use fg_views::nav_toolbar::NavToolbarEvent;
use fg_views::sidebar::FilesSidebarEvent;
use glint_explorer::core_bridge::MAIN;
use glint_explorer::explorer::{Explorer, ExplorerEvent, Request, Wider};
use glint_explorer::persistence;
use glint_explorer::platform::dragdrop::{self, DragEnd, Offer};
use glint_explorer::platform::{launch, secondary};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_views::components::address_bar::AddressBarEvent;
use glint_views::components::copy_queue::CopyQueue;
use glint_views::components::file_list::FileListEvent;
use glint_views::components::{menus, preview};
use glint_views::{dialogs, notices};
use std::path::PathBuf;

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
            ExplorerEvent::PrefetchReady => cx.notify(),
            ExplorerEvent::MemoryChanged => Self::keep(model, cx),
            ExplorerEvent::Notice(notice) => said::show(notice, window, cx),
            // A previous version, a disk image, a file inside an archive: copied out, mounted or extracted, then opened.
            ExplorerEvent::Handoff(handoff) => {
                let handoff = handoff.clone();
                explorer(cx, |e, cx| e.handoff(handoff, cx).detach());
            }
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
            ExplorerEvent::QueueOpened => self.queue.update(cx, CopyQueue::show),
            _ => {}
        }
    }

    /// Saves the explorer's share of what is kept between runs (`follow_explorer`).
    fn keep(model: &Entity<Explorer>, cx: &mut App) {
        let kept = model.read(cx).memory().app();
        let (last_folder, session) = (kept.last_folder.clone(), kept.session.clone());
        let (visits, folder_views) = (kept.visits.clone(), kept.folder_views.clone());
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
    pub(crate) fn drag_from_archive(paths: Vec<String>, cx: &mut App) {
        let model = glint_explorer::explorer::explorer(cx);
        let extracting = model.update(cx, |e, cx| e.drag_from_archive(paths.clone(), cx));
        cx.spawn(async move |cx| {
            // A failure was told already, and a cancel says nothing.
            let Ok(copies) = extracting.await else { return };
            let dragged = copies.iter().map(PathBuf::from).collect();
            let ended = cx
                .update(|cx| dragdrop::start_drag_out(cx, MAIN, dragged, Offer::CopyOnly))
                .await;
            model.update(cx, |e, cx| match ended {
                Ok(DragEnd::Released) => e.drag_released(&paths, copies, cx),
                Ok(DragEnd::Dropped(_)) => {}
                Err(error) => Explorer::drag_failed(error.to_string(), cx),
            });
        })
        .detach();
    }

    pub(crate) fn on_nav(&mut self, event: &NavToolbarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            NavToolbarEvent::ToggleSidebar => {
                self.sidebar_shown = !self.sidebar_shown;
                cx.notify();
            }
            NavToolbarEvent::Refresh => self.refresh(cx),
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
        }
    }

    pub(crate) fn on_sidebar(&mut self, event: &FilesSidebarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FilesSidebarEvent::Search(search) => {
                let search = search.clone();
                explorer(cx, |e, cx| e.run_saved_search(search, cx).detach());
            }
            FilesSidebarEvent::Opened => self.focus_files(window, cx),
            // The folder menu comes with the others, in plan 1b.
            FilesSidebarEvent::ContextMenu(..) => {}
        }
    }

    pub(crate) fn on_list(event: &FileListEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FileListEvent::SetColumns { columns } => {
                let columns = columns.clone();
                explorer(cx, |e, cx| e.set_columns(columns, cx));
            }
            FileListEvent::ResetFolderView => explorer(cx, |e, cx| {
                let shown = e.active_tab().map(|tab| tab.location.clone()).unwrap_or_default();
                e.reset_folder_view(&shown, cx);
            }),
            FileListEvent::ShowProperties { path } => menus::show_properties(path, window, cx),
            FileListEvent::SignInToShare { path } => dialogs::remote::sign_in_to_share(window, cx, path),
            FileListEvent::OpenInFileExplorer { folder } => launch::hand_to_explorer(&[folder.os_text()]),
            FileListEvent::WakeServer { path } => Self::wake_server(path, window, cx),
            // Its context menu, zooming into the grid and the rest come with plan 1b.
            _ => {}
        }
    }
}
