//! What the window does for the menus' commands, and the smaller things they start (after
//! `glint-ui/src/workspace/commands/menu.rs`, `commands.rs` and `commands/files.rs`), and where the menus open.

use crate::actions::explorer;
use crate::file_actions::extract::{Where, extract};
use crate::properties;
use crate::settings_tab;
use crate::window::FilesWindow;
use glint_explorer::explorer::{self, DropAction, Explorer, JobKind};
use glint_explorer::platform::haptics::{self, HapticCue};
use glint_explorer::platform::pickers;
use glint_explorer::{core_bridge, state};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::custom::Target;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_views::components::menus::{self, MenuEvent};
use glint_views::components::{disk_usage, preview, time_machine, wallpaper};
use glint_views::dialogs::batch_rename::quick;
use glint_views::{clipboard, dialogs, marking, notices};
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl FilesWindow {
    /// "Search here" on a folder (the folder menu, the sidebar's): the folder opens in this tab and the search
    /// box takes the keyboard. What is typed there is looked for in names and inside the files.
    fn search_in(folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = Location::parse(folder);
        let opening = explorer::explorer(cx).update(cx, |e, cx| {
            if e.current_location().same(&folder) {
                Task::ready(true)
            } else {
                e.navigate_task(folder, explorer::NavOptions::default(), cx)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            if opening.await {
                this.update_in(cx, |this, window, cx| {
                    this.address(cx).update(cx, |bar, cx| bar.focus_search(window, cx));
                })
                .ok();
            }
        })
        .detach();
    }

    /// The file the menu names, as the active tab lists it (an archive's items open from their entries).
    fn entry_of(path: &Path, cx: &App) -> Option<FileEntry> {
        let explorer = explorer::explorer(cx);
        let explorer = explorer.read(cx);
        explorer
            .active_tab()?
            .rows
            .iter()
            .find(|entry| entry.path == path)
            .cloned()
    }

    /// A file inside an archive or on a phone, copied out first, then opened `how`.
    fn open_archived(path: &Path, how: explorer::OpenHow, cx: &mut App) {
        if let Some(entry) = Self::entry_of(path, cx) {
            explorer(cx, |_, cx| Explorer::open_archived_with(&entry, how, cx).detach());
        }
    }

    /// Whether the active tab shows a folder in an archive or on a phone (opening a file there makes a copy first).
    fn opens_copies(cx: &App) -> bool {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .is_some_and(|tab| tab.archive().is_some() || tab.location.is_on_device())
    }

    /// Opens the Time Machine on `folder` in the active tab.
    fn open_time_machine(target: &str, cx: &mut Context<Self>) {
        let target = Location::parse(target);
        let current_tab = explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map(|t| (t.id, t.location.same(&target)));
        if let Some((tab, here)) = current_tab {
            disk_usage::set(cx, tab, false);
            if !here {
                explorer(cx, |e, cx| e.navigate(target, explorer::NavOptions::default(), cx));
            }
            time_machine::set(cx, tab, true);
        }
    }

    /// Restores the items at `paths` from the Recycle Bin shown in the active tab.
    fn restore_paths(e: &mut Explorer, paths: &[PathBuf], cx: &mut Context<Explorer>) {
        let entries = e.active_tab().map(|tab| recycled_rows(tab, paths)).unwrap_or_default();
        Explorer::restore_recycled(&entries, cx).detach();
    }

    /// Zips the basket's items.
    fn zip_basket(window: &mut Window, cx: &mut Context<Self>) {
        // What was moved or deleted since is dropped first, then what is left is zipped.
        let pruning = explorer::explorer(cx).update(cx, Explorer::prune_basket);
        cx.spawn_in(window, async move |this, cx| {
            pruning.await;
            this.update_in(cx, |_, _, cx| {
                let paths = explorer::explorer(cx).read(cx).basket().to_vec();
                if !paths.is_empty() {
                    compress(paths, explorer::CompressFormat::Zip, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks before the Recycle Bin is emptied for good.
    fn confirm_empty_recycle_bin(window: &mut Window, cx: &mut Context<Self>) {
        dialogs::confirm(
            window,
            cx,
            t!("Empty the Recycle Bin"),
            t!("Delete everything in the Recycle Bin for good? It can't be restored afterwards."),
            t!("Delete permanently"),
            dialogs::Question::Danger,
            |_, cx| explorer(cx, |e, cx| e.empty_recycle_bin(cx).detach()),
        );
    }

    /// Opens `path`, a file on disk, the way `how` says.
    fn open_on_disk(path: &Path, how: &explorer::OpenHow, cx: &mut Context<Self>) {
        explorer(cx, |e, cx| {
            e.open_on_disk(path, how, cx).detach();
        });
    }

    /// Opens `path` the way `how` says, a copy of it when `extract_first` (it is inside an archive or on a phone).
    fn open_item(path: &Path, extract_first: bool, how: explorer::OpenHow, cx: &mut Context<Self>) {
        if extract_first {
            Self::open_archived(path, how, cx);
        } else {
            Self::open_on_disk(path, &how, cx);
        }
    }

    /// Opens `path` with the app the person picks: a copy of it from an archive or a phone.
    fn open_with_picker(path: &Path, cx: &mut Context<Self>) {
        if Self::opens_copies(cx) {
            Self::open_archived(path, explorer::OpenHow::Picker, cx);
        } else {
            Self::open_on_disk(path, &explorer::OpenHow::Picker, cx);
        }
    }

    /// Puts `paths` in the basket, with a snap under the finger.
    pub(crate) fn add_to_basket(paths: &[String], cx: &mut Context<Self>) {
        haptics::trigger(
            HapticCue::BasketSnap,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        explorer(cx, |e, cx| e.add_to_basket(paths.to_vec(), cx));
    }

    /// Runs what the menus' host tells the window, from its menus and from
    /// [`menus::run`] (the command bar, the preview's Unblock).
    pub(crate) fn menu_command(event: &MenuEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // The Recycle Bin.
            MenuEvent::Restore { paths } => explorer(cx, |e, cx| Self::restore_paths(e, paths, cx)),
            MenuEvent::EmptyRecycleBin => Self::confirm_empty_recycle_bin(window, cx),
            // Pasting, the basket, and sending items to another folder.
            MenuEvent::PasteInto { folder } => explorer(cx, |e, cx| e.paste(Some(folder), cx).detach()),
            MenuEvent::PasteQueued { folder } => explorer(cx, |e, cx| e.paste_queued(Some(folder), cx).detach()),
            MenuEvent::PasteAsLink { folder } => {
                explorer(cx, |e, cx| e.paste_as_links(Some(folder), cx).detach());
            }
            MenuEvent::BasketAdd { paths } => Self::add_to_basket(paths, cx),
            MenuEvent::BasketMove => explorer(cx, |e, cx| e.basket_to_here(JobKind::Move, cx).detach()),
            MenuEvent::BasketCopy => explorer(cx, |e, cx| e.basket_to_here(JobKind::Copy, cx).detach()),
            MenuEvent::BasketRename => explorer(cx, |e, cx| e.basket_batch_rename(cx).detach()),
            MenuEvent::BasketEmpty => explorer(cx, Explorer::empty_basket),
            MenuEvent::BasketRemove { path } => explorer(cx, |e, cx| e.remove_from_basket(path, cx)),
            MenuEvent::BasketZip => Self::zip_basket(window, cx),
            MenuEvent::CopyToOtherPane { paths, kind } => {
                let paths = Some(paths.clone());
                explorer(cx, |e, cx| e.copy_to_other_pane(*kind, paths, cx).detach());
            }
            MenuEvent::ChooseSendTo { paths, kind } => Self::choose_send_to(paths.clone(), *kind, window, cx),
            // New items and renames.
            MenuEvent::NewTextDocument => new_of_kind(".txt", cx),
            MenuEvent::NewOfKind { ext } => new_of_kind(ext, cx),
            MenuEvent::NewFolderNamed { name } => explorer(cx, |e, cx| e.new_folder_named(name, cx).detach()),
            MenuEvent::RenameAs { items, pattern, now } => quick::rename_as(window, cx, items.clone(), pattern, *now),
            MenuEvent::BatchRenameFolder => explorer(cx, Explorer::batch_rename_folder),
            MenuEvent::EditQuickNames => settings_tab::open(Some("quick-names"), window, cx),
            // Marks.
            MenuEvent::SetLabel { paths, label } => marking::set_label(paths.clone(), label.clone(), window, cx),
            MenuEvent::EditTags { paths } => dialogs::tags::open(window, cx, paths.clone()),
            MenuEvent::EditComment { paths } => dialogs::comment::open(window, cx, paths.clone()),
            MenuEvent::CopyMarks { path } => marking::copy_marks(path, window, cx),
            MenuEvent::PasteMarks { paths } => marking::paste_marks(paths.clone(), window, cx),
            MenuEvent::ClearMarks { paths } => marking::clear_marks(paths.clone(), window, cx),
            MenuEvent::ImportMarks { source } => dialogs::marks_import::open(window, cx, source.clone()),
            MenuEvent::ExportMarks { folder } => dialogs::marks_export::open(window, cx, folder.clone()),
            // Archives and disk images.
            // The palette's and the command bar's for one archive.
            MenuEvent::ExtractHere { path } => extract(vec![path.clone()], Where::Smart, window, cx),
            MenuEvent::Mount { path } => explorer(cx, |e, cx| e.mount_image(path, None, cx).detach()),
            MenuEvent::Compress { paths, format } => {
                compress(paths.clone(), *format, cx);
            }
            MenuEvent::CompressWithOptions { paths } => compress_with_options(paths.clone(), window, cx),
            // Opening, showing, searching, Recent.
            MenuEvent::OpenWithItsApp { path, extract_first } => {
                Self::open_item(path, *extract_first, explorer::OpenHow::Default, cx);
            }
            MenuEvent::OpenWithEditor {
                path,
                editor,
                extract_first,
            } => Self::open_item(path, *extract_first, explorer::OpenHow::Editor(editor.clone()), cx),
            MenuEvent::OpenWithPicker { path } => Self::open_with_picker(path, cx),
            MenuEvent::OpenInNewWindow { folder } => explorer(cx, |e, cx| e.open_in_new_window(Some(folder), cx)),
            MenuEvent::OpenFileLocation { path } => explorer(cx, |e, cx| e.reveal_in_app(path, cx).detach()),
            MenuEvent::ForgetRecent { paths } => {
                explorer(cx, |e, cx| e.forget_recent(paths.clone(), cx).detach());
            }
            MenuEvent::RevealInFileExplorer { paths } => {
                explorer(cx, |e, cx| e.reveal_in_file_explorer(paths.clone(), cx).detach());
            }
            MenuEvent::RevealArchive { archive } => explorer(cx, |e, cx| {
                e.reveal_in_file_explorer(vec![archive.clone()], cx).detach();
            }),
            MenuEvent::SearchText { folder } => Self::search_in(folder, window, cx),
            // Looking into files and folders: their history, what they hold, their checksums, two side by side.
            MenuEvent::Timeline { folder } => dialogs::timeline::open(window, cx, folder.clone()),
            MenuEvent::OpenTimeMachine { folder } => Self::open_time_machine(folder, cx),
            MenuEvent::History { folder } => dialogs::history::open(window, cx, folder),
            MenuEvent::PreviousVersions { path } => previous_versions(path.clone(), window, cx),
            MenuEvent::Cleanup { folder } => dialogs::cleanup::open(window, cx, &Location::parse(folder)),
            MenuEvent::XRay { path } => dialogs::xray::open(window, cx, path.clone()),
            MenuEvent::CheckSums { path } => dialogs::check_sums::open(window, cx, path.clone()),
            MenuEvent::Compare { left, right } => dialogs::compare_files::open(window, cx, left.clone(), right.clone()),
            // Doing things to files and folders.
            MenuEvent::FolderSizes => explorer(cx, toggle_sizes),
            MenuEvent::Share { paths } => Self::windows_share(paths.clone(), window, cx),
            MenuEvent::Unblock { paths } => Self::unblock(paths.clone(), window, cx),
            MenuEvent::CopyPicture { path } => preview::picture::copy_picture(path, window, cx).detach(),
            MenuEvent::FolderIcon { folder } => {
                dialogs::folder_icon::open(folder.clone(), window, cx, properties::open_icons);
            }
            MenuEvent::CopyTextIn { path } => Self::copy_text_in(path, window, cx),
            MenuEvent::SetWallpaper { path } => explorer(cx, |e, cx| e.set_wallpaper(path, cx).detach()),
            MenuEvent::SetOwnWallpaper { paths } => wallpaper::set(paths.clone(), window, cx),
            MenuEvent::Rotate { paths, turn } => {
                explorer(cx, |e, cx| e.rotate_pictures(paths.clone(), *turn, cx).detach());
            }
            MenuEvent::CloudPin { paths, state } => {
                let state = pin_state(*state);
                explorer(cx, |e, cx| e.cloud_pin(paths.clone(), state, cx).detach());
            }
            // Connections to other machines.
            MenuEvent::EditConnection { id } => dialogs::remote::open_edit(window, cx, id),
            MenuEvent::RemoveConnection { id } => dialogs::remote::remove_remote(window, cx, id),
            // The person's own commands.
            MenuEvent::CustomCommand { id, targets } => Self::run_custom_command(id, targets, window, cx),
        }
    }

    /// Runs the command `id` of Settings on `targets`. A menu that was open while it was removed there can still name
    /// it.
    fn run_custom_command(id: &str, targets: &Arc<[Target]>, window: &mut Window, cx: &mut Context<Self>) {
        let commands = &state::settings(cx).custom_commands;
        let Some(command) = commands.iter().find(|command| command.id == id).cloned() else {
            window.push_notification(Notification::error(t!("That command is no longer in Settings")), cx);
            return;
        };
        notices::report(
            t!("Couldn't run “{name}”", name = command.label),
            glint_core::shell::run_custom_command(command, targets.clone()),
            window,
            cx,
        );
    }

    /// "Unblock": takes Windows' "downloaded" mark off the files, forgets what was known about them and the copies
    /// that were extracted with the mark, and has the previews Windows refused for the mark asked for again.
    fn unblock(paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            // The files are paths; the notice and the facts kept about them are named as text.
            let texts: Vec<String> = paths.iter().map(into_text).collect();
            let mut failed = Vec::new();
            for (path, text) in paths.iter().zip(&texts) {
                let work = glint_core::xray::remove_ntfs_stream(path.clone(), "Zone.Identifier".to_string());
                if let Err(reason) = core_bridge::call(work).await {
                    failed.push((text.as_str(), reason.to_string()));
                }
            }
            // The marks are off whatever became of this window, so what was known of them goes too: only the
            // words need the window.
            AsyncApp::update(cx, |cx| {
                preview::unblocked(&paths, cx);
            });
            let notice = match unblock_failure(&failed) {
                Some((title, reason)) => Notification::error(reason).title(title),
                None => Notification::success(t!("Unblocked")),
            };
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// Windows' own Share flyout for `paths` (files), or a notice that says why it didn't open.
    fn windows_share(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let owner = core_bridge::main_window(cx);
        cx.spawn_in(window, async move |_, cx| {
            let shared = match owner {
                // glint-core runs the flyout on the UI thread's message pump, not in a GPUI callback.
                Some(owner) => core_bridge::call(glint_core::shell::windows_share(
                    owner,
                    paths.into_iter().map(PathBuf::from).collect(),
                ))
                .await
                .map_err(|e| e.to_string()),
                None => Err(t!("Windows didn't answer").to_string()),
            };
            if let Err(reason) = shared {
                cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(reason).title(t!("Couldn't open Windows' Share")),
                        cx,
                    );
                })
                .ok();
            }
        })
        .detach();
    }

    /// "Copy the text in it": what Windows reads in the picture, through the preview's OCR, on the clipboard. The
    /// text goes there even if this window closed to the tray meanwhile, as only the words need the window.
    fn copy_text_in(path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let reading = (preview::sources::sources(cx).ocr)(Path::new(path));
        cx.spawn_in(window, async move |_, cx| {
            let lines = reading.await;
            let notice = AsyncApp::update(cx, |cx| match lines {
                Ok(lines) if lines.iter().any(|line| !line.trim().is_empty()) => {
                    match clipboard::copy_text(cx, lines.join("\r\n")) {
                        Ok(()) => Notification::success(t!("Copied the text in the picture")),
                        Err(clipboard::NotCopied) => clipboard::not_copied(t!("Couldn't copy the text in the picture")),
                    }
                }
                Ok(_) => Notification::info(t!("Windows found no text in the picture")),
                Err(reason) => Notification::error(reason.to_string()).title(t!("Couldn't read the picture")),
            });
            // A window closed meanwhile has no one to tell.
            cx.update(|window, cx| window.push_notification(notice, cx)).ok();
        })
        .detach();
    }

    /// "Move or copy to": the items go to `folder` (the explorer counts the place, as for every copy and move).
    fn send_to(paths: Vec<PathBuf>, folder: &Path, kind: JobKind, cx: &mut Context<Self>) {
        let action = match kind {
            JobKind::Copy => DropAction::Copy,
            JobKind::Move => DropAction::Move,
        };
        explorer(cx, |_, cx| Explorer::drop_files(paths, folder, action, cx).detach());
    }

    /// "Choose a folder…": asks where, then moves or copies there.
    fn choose_send_to(paths: Vec<PathBuf>, kind: JobKind, window: &mut Window, cx: &mut Context<Self>) {
        let title = match kind {
            JobKind::Move => t!("Move to"),
            JobKind::Copy => t!("Copy to"),
        };
        let options = pickers::Options::new()
            .title(title.to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_folder(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = pickers::chosen(picked, cx).await {
                // The folder picker names its folder as text.
                this.update(cx, |_, cx| Self::send_to(paths, Path::new(&folder), kind, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// The menu of `target` and what is selected with it in pane `pane`, or the folder's where there is none.
    pub(crate) fn item_menu(
        &self,
        pane: usize,
        target: Option<&Path>,
        at: Option<Point<Pixels>>,
        shift: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.menus.update(cx, |menus, cx| {
            menus.open_list_menu(pane, target, at, shift, window, cx);
        });
    }

    /// The menu of the folder pane `pane` shows.
    pub(crate) fn background_menu(
        &self,
        pane: usize,
        at: Point<Pixels>,
        shift: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.menus.update(cx, |menus, cx| {
            menus.open_background_menu(pane, Some(at), shift, window, cx);
        });
    }

    /// The menu of a place that is no item of a pane: in the sidebar, on the home page, on the map.
    pub(crate) fn place_menu(&self, place: &Location, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.menus.update(cx, |menus, cx| {
            menus.open_folder_menu(place, at, window, cx);
        });
    }
}

/// Compress to: an archive of a format beside the items.
fn compress(paths: Vec<String>, format: explorer::CompressFormat, cx: &mut App) {
    explorer(cx, |e, cx| e.compress(paths, format, None, cx).detach());
}

/// Compress with options: how it is to be packed, then the archive beside the items.
fn compress_with_options(paths: Vec<String>, window: &mut Window, cx: &mut App) {
    let name = explorer::explorer(cx).read(cx).archive_name(&paths);
    let what = explorer::Subject::of(&paths);
    dialogs::compress::ask_compress(window, cx, &what, &name, move |packing, name, _, cx| {
        let paths = paths.clone();
        explorer(cx, |e, cx| e.compress_with(paths, packing, Some(name), cx).detach());
    });
}

/// A kind of the New menu by its extension (".txt"), or a plain new file when Windows doesn't list it.
fn new_of_kind(ext: &str, cx: &mut App) {
    explorer(cx, |e, cx| {
        let wanted = if ext.starts_with('.') {
            ext.to_string()
        } else {
            format!(".{ext}")
        };
        match e
            .new_kinds(cx)
            .iter()
            .find(|kind| kind.ext.eq_ignore_ascii_case(&wanted))
            .cloned()
        {
            Some(kind) => e.new_of_kind(kind, cx).detach(),
            None => e.new_item(explorer::NewItem::File, cx).detach(),
        }
    });
}

/// Previous versions of `path`, with what the dialog hands back done here.
fn previous_versions(path: String, window: &mut Window, cx: &mut App) {
    dialogs::versions::open(window, cx, path, |request, window, cx| match request {
        dialogs::versions::Request::OpenFolderInNewTab(folder) => {
            explorer(cx, |e, cx| e.open_in_new_tab(folder, cx));
        }
        dialogs::versions::Request::Show { folder, select } => explorer(cx, |e, cx| {
            let options = explorer::NavOptions {
                select: Some(vec![select]),
                ..Default::default()
            };
            e.navigate(folder, options, cx);
        }),
        // The dialog closed itself first; how it was goes on the left.
        dialogs::versions::Request::CompareFiles { then, now } => {
            dialogs::compare_files::open(window, cx, then, now);
        }
        // This folder now beside how it was, compared in the two panes.
        dialogs::versions::Request::CompareFolders { now, then } => {
            explorer(cx, |e, cx| e.compare_with_version(now, then, cx).detach());
        }
    });
}

/// The explorer's name for the cloud pinning a menu offers.
fn pin_state(state: menus::CloudPin) -> explorer::PinState {
    match state {
        menus::CloudPin::Keep => explorer::PinState::Keep,
        menus::CloudPin::Free => explorer::PinState::Free,
        menus::CloudPin::Auto => explorer::PinState::Auto,
    }
}

/// The title and reason of the notice for an Unblock, `failed` being the files it couldn't take the mark off and
/// why; `None` when there were none. The reason is the first failure's.
fn unblock_failure(failed: &[(&str, String)]) -> Option<(SharedString, String)> {
    let (path, reason) = failed.first()?;
    let title = match failed.len() {
        1 => t!("Couldn't unblock “{name}”", name = base_name(path)),
        n => t!("Couldn't unblock {n}", n = plural(n, "file")),
    };
    Some((title, reason.clone()))
}

/// Folder sizes: stopped while they are being worked out, started otherwise.
fn toggle_sizes(e: &mut Explorer, cx: &mut Context<Explorer>) {
    if e.is_sizing() {
        e.stop_sizes();
    } else {
        e.calc_sizes(cx);
    }
}

/// The Recycle Bin's rows among `paths`: a set, since restoring or purging thousands of a big bin's items
/// compared every row with each.
fn recycled_rows(tab: &explorer::Tab, paths: &[PathBuf]) -> Vec<FileEntry> {
    let wanted: std::collections::HashSet<&std::ffi::OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
    tab.rows
        .iter()
        .filter(|entry| wanted.contains(entry.path.as_os_str()))
        .cloned()
        .collect()
}
