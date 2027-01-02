//! GFiles' window, in place of glint-ui's: the start of Glint's services ([`init`]), the window ([`open`]) and
//! what is wired in it. Files' parts come from fg-views, the file list, the address field, the menus and the notices
//! from glint-views, and everything about folders from glint-explorer.
//!
//! `glint-ui` keeps its wiring to itself, so what is needed of it is written again here, smaller; where a function
//! follows one of its, the doc says which.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod about;
mod actions;
mod again;
mod answering;
mod background;
mod commands;
mod compact;
mod compare;
mod connections;
mod database;
mod desktops;
mod drives;
mod events;
mod extensions;
mod file_actions;
mod from_files;
mod git;
mod info_pane;
mod integration;
mod kept;
mod keys;
mod launches;
mod lego;
mod locked;
mod look;
mod menu;
mod network_drive;
mod notices;
mod on_disk;
mod on_path;
mod own_index;
mod pairs;
mod pane;
mod parts;
mod previews;
mod profiles;
mod properties;
mod quick;
mod remembered;
mod restore_guard;
mod rules;
mod settings_tab;
mod shelf;
mod status_line;
mod taskbar;
mod terminal;
mod updates;
mod win_e;
mod window;
mod winfsp;

#[cfg(test)]
mod tests;

pub use window::FilesWindow;

use async_channel::Receiver;
use fg_views::choices::{Chosen, choices};
use fg_views::tab_bar;
use glint_explorer::explorer::{self, ExplorerEvent, LaunchTarget, Memory};
use glint_explorer::platform::{file_dialog, launch, secondary, tray as platform_tray, window_state};
use glint_explorer::{aware, core_bridge, persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::{actions as glint_keys, interface_size, kit, perf, theme};
use glint_model::file_types;
use glint_model::location::Location;
use glint_model::merged;
use glint_model::store::{Accent, Settings, StartFolder};
use glint_views::components::answer_bar::title_of;
use glint_views::components::preview::text::unsaved;
use glint_views::components::settings::integration::offer_to_keep_running;
use glint_views::components::{disk_usage, file_list, marked, status_bar};
use glint_views::marks_follow;
use glint_win::window::Hwnd;
use restore_guard::Restore;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// What the app is called: Glint and Files.
pub const NAME: &str = "GFiles";

/// Where it is developed.
pub(crate) const REPOSITORY: &str = "https://github.com/Musiker15/GFiles";

/// The name this app's folders, caches and single instance go by, and Windows' name for it: the taskbar puts its windows
/// with the shortcut that has it, and its notifications are shown under it. It isn't Glint's
/// (`glint_core::host::IDENTIFIER`), beside which the app runs.
pub const IDENTIFIER: &str = "dev.musiker15.gfiles";

/// The file `scripts/install.ps1` leaves next to the app: a copy that has it stays where it is, so Windows may be told
/// to run it.
pub const INSTALL_MARK: &str = "GFiles.install.json";

/// What starts the app in the Microsoft Store's copy (`crates/fg-app/msix/AppxManifest.xml`): `gfiles.exe` is the command
/// for the terminal there.
const STORE_ALIAS: &str = "gfiles-app.exe";

/// Glint's texts that name a page of its settings or where Glint is, with what it is here. The catalogs say so
/// themselves.
const OWN_TEXTS: [(&str, &str); 6] = [
    (
        "Windows doesn't let apps from the Microsoft Store change File Explorer's settings. Glint's setup program, from glint.rafd.tech, can",
        "Windows doesn't let apps from the Microsoft Store change File Explorer's settings. The setup program from github.com/Musiker15/GFiles can",
    ),
    (
        "Search again without the limit (Settings → Find files)",
        "Search again without the limit (Settings → Search)",
    ),
    (
        "Don't show READMEs above the list (Settings → Files)",
        "Don't show READMEs above the list (Settings → Files and folders)",
    ),
    (
        "{shortcut} is already used by another app: choose another one in Settings → Quick search",
        "{shortcut} is already used by another app: choose another one in Settings → Search",
    ),
    (
        "Glint needs 7-Zip to open it, and Settings → Tools installs 7-Zip in one click.",
        "Glint needs 7-Zip to open it, and Settings → Advanced installs 7-Zip in one click.",
    ),
    (
        "{name} isn't installed. Settings → Tools installs it.",
        "{name} isn't installed. Settings → Advanced installs it.",
    ),
];

/// Has Glint's crates call the app by its name, in what is shown and in what Windows keeps. First thing in `main`; a
/// second call changes nothing.
pub fn name_the_app() {
    glint_model::i18n::set_app_name(NAME);
    glint_model::i18n::set_app_version(env!("CARGO_PKG_VERSION"));
    glint_model::i18n::set_own_texts(&OWN_TEXTS);
    glint_model::format::use_decimal_sign();
    glint_core::set_install_mark(INSTALL_MARK);
    glint_core::set_store_alias(STORE_ALIAS);
}

/// Whether this copy stays where it is, so that Windows may be told to start it: an installed one, or the Microsoft
/// Store's.
pub(crate) fn stays() -> bool {
    glint_core::installed_by_setup() || glint_core::packaged()
}

/// Makes the user's folder the current one. Windows starts the app in its own folder, or in the one it was called from,
/// lets nobody rename or remove a folder that is a process's current one, and hands it on to every program opened from
/// here. Only after the command line was read: its folders can be relative to the one the app was started in.
pub fn leave_the_start_folder() {
    let Some(home) = std::env::home_dir() else { return };
    if let Err(error) = std::env::set_current_dir(&home) {
        glint_core::crash::note(format_args!("{NAME} stays in the folder it was started in: {error}"));
    }
}

pub use again::wait_for_the_last;
pub use answering::{answers_a_dialog, read_dialog};
pub use integration::remove_integration;
pub use look::language_of_start;
pub use profiles::of_start as profile_of_start;
pub use quick::starts_with_search;
pub use terminal::run_command_line;
pub use win_e::{is_helper, run_helper};

/// A window was closed: ends the app if it was the last one a person can see.
pub fn window_closed(cx: &mut App) {
    quick::window_closed(cx);
}

/// Ends the app, whose last window is gone. What a properties window was writing is written to its end, and a window
/// that was opened meanwhile keeps the app.
pub(crate) fn end(cx: &mut App) {
    fg_views::properties::when_saved(cx, |cx| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    });
}

/// How long the window stays hidden waiting for the first folder, as Glint's (`startup::SHOWN_EMPTY_AFTER`).
const SHOWN_EMPTY_AFTER: Duration = Duration::from_millis(120);

/// How long a start runs with its first folder there before it counts as one that worked.
const GOT_THERE_AFTER: Duration = Duration::from_secs(5);

/// Files' details rows at their default size, 36 px (`Helpers/Layout/LayoutSizeKindHelper.cs:59-74`).
const ROW_HEIGHT: Rems = rems(2.25);

/// Brings up the services the views need, in Glint's order (`glint-ui/src/lib.rs:65-83`, `startup.rs:123-155`), with
/// Files' colors over the theme and Files' rows in the list. The app's identifier must be set by now: the saved state
/// is read here, from the folder it names. A run that is measured keeps nothing, and brings last time's tabs back only
/// when it opens no folder.
pub fn init(cx: &mut App, opening: &Opening) {
    name_the_app();
    if opening.measured {
        keep_nothing(opening.open.is_empty(), cx);
    }
    gpui_kit::init(cx);
    // Without the shortcut there is nothing to go with it.
    if glint_core::installed_by_setup() {
        introduce(cx);
    }
    kit::init(cx);
    state::init(cx);
    // The settings are in it, and the theme reads them.
    let first = persistence::state_path().is_none_or(|path| !path.exists());
    if keeps(cx) {
        persistence::init(cx);
    } else {
        persistence::init_read_only(cx);
    }
    choose_for_files(first, cx);
    let guarded = state_folder().filter(|_| keeps(cx) && !secondary::is_secondary());
    let restore = guarded.map_or(Restore::Session, |dir| guard(&dir, cx));
    persistence::on_save_failed(cx, notices::save_failed);
    theme::init(cx);
    fg_theme::init(cx);
    keys::set();
    glint_keys::init(cx);
    fg_views::keys::follow_keyboard(cx);
    core_bridge::init(cx);
    status_bar::init(cx);
    explorer::init(cx);
    aware::init(cx);
    let explorer = explorer::explorer(cx);
    explorer.update(cx, |explorer, _| explorer.read_ahead_for_start());
    remember(restore, cx);
    disk_usage::init(cx);
    marked::init(cx);
    glint_views::dialogs::remote::push_to_core(cx);
    look_like_files(cx);
    offer_to_keep_running(cx);
    about::init(cx);
    kept::init(cx);
    settings_tab::init(cx);
    properties::init(cx);
    database::init(cx);
    previews::init(cx);
    pairs::init(cx);
    drives::init(cx);
    connections::init(cx);
    locked::init(cx);
    profiles::init(cx);
    extensions::init(cx);
    merged::read_with(|file| {
        let library = fg_properties::library_file(file)?;
        let first = library.shows.folders.first()?;
        Some(merged::Merged {
            name: library.name,
            into: library.shows.default.clone().unwrap_or_else(|| first.clone()),
            folders: library.shows.folders,
        })
    });
    commands::init(cx);
    win_e::init(cx);
    on_path::init(cx);
    file_actions::rows::init(cx);
    file_actions::pdf::init();
    git::columns::init();
    on_disk::init(cx);
    // What XYplorer marks from now on comes here too, once it was brought in and the settings want that.
    marks_follow::init::<FilesWindow>(cx);
    look::init(cx);
}

/// Tells Windows which app this is: the one its shortcut in the Start menu names.
pub(crate) fn introduce(cx: &App) {
    cx.set_app_identity(IDENTIFIER, NAME);
}

/// The folder of the saved state.
fn state_folder() -> Option<PathBuf> {
    persistence::state_path()?.parent().map(Path::to_path_buf)
}

/// Set in a run that is measured.
struct KeepsNothing {
    /// Whether last time's tabs come back.
    tabs: bool,
}

impl Global for KeepsNothing {}

/// Leaves everything as it was found: this run is measured. Last time's tabs come back for it, or not.
pub(crate) fn keep_nothing(tabs: bool, cx: &mut App) {
    cx.set_global(KeepsNothing { tabs });
}

/// Whether what is opened and changed in this run is kept for the next.
pub(crate) fn keeps(cx: &App) -> bool {
    !cx.has_global::<KeepsNothing>()
}

/// What this start brought back.
struct Restored(Restore);

impl Global for Restored {}

/// Gives the explorer what it kept: with last time's tabs, unless they are left out of this start.
pub(crate) fn remember(restore: Restore, cx: &mut App) {
    if let Some(mut saved) = persistence::app(cx).cloned() {
        let without = cx.try_global::<KeepsNothing>().is_some_and(|run| !run.tabs);
        if restore != Restore::Session || without {
            saved.session = None;
        }
        // It may be the folder that failed.
        if restore != Restore::Session {
            saved.last_folder = None;
        }
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.set_memory(Memory::from_app_state(saved), cx);
        });
    }
    cx.set_global(Restored(restore));
}

/// What [`choose_for_files`] did once is kept under these.
const ONCE: [&str; 2] = ["files-choices", "files-choices-2"];

/// Sets what Files sets otherwise than Glint: all of it at the `first` start ever, and once in a profile from before the
/// app could run on, whose settings for that had no effect. A README over the files and a search from every program are
/// for those who want them.
fn choose_for_files(first: bool, cx: &mut App) {
    let once = persistence::first_notice(cx, ONCE[0], "1");
    if first {
        first_start(cx);
    } else if once {
        state::update(cx, |settings| {
            settings.startup.keep_in_tray = true;
            if settings.start_folder == StartFolder::Home {
                settings.start_folder = StartFolder::ThisPc;
            }
        });
    }
    // These did nothing in the versions before.
    if persistence::first_notice(cx, ONCE[1], "1") {
        state::update(cx, |settings| {
            settings.folder.show_readme = false;
            // Any other key was chosen by someone.
            if settings.quick_shortcut == Settings::default().quick_shortcut {
                settings.quick_shortcut = None;
            }
        });
    }
}

/// What Files sets otherwise than Glint before anyone has chosen: the info pane is closed
/// (`Services/Settings/InfoPaneSettingsService.cs:8-36`), the accent is Windows' (`SystemAccentColor`), without
/// tabs to bring back it opens the home page, and it runs on when the window is closed (`BackgroundSettings.cs:13`).
fn first_start(cx: &mut App) {
    state::update(cx, as_files);
}

fn as_files(settings: &mut Settings) {
    settings.preview.show_preview_pane = false;
    settings.accent = Accent::Windows;
    settings.start_folder = StartFolder::ThisPc;
    settings.startup.keep_in_tray = true;
}

/// The settings of a first start, with all that [`choose_for_files`] sets.
fn first_settings() -> Settings {
    let mut settings = persistence::first_settings();
    as_files(&mut settings);
    settings.folder.show_readme = false;
    settings.quick_shortcut = None;
    settings
}

/// `WinUI`'s corners, which Files keeps: 4 px on rows and tiles (`ControlCornerRadius`), 8 px on what floats
/// (`OverlayCornerRadius`).
const ROW_CORNER: Pixels = px(4.);
const SHEET_CORNER: Pixels = px(8.);

/// Files' look of Glint's views: its corners, the rows' height, the accent pill on what is selected, and folders with
/// the icon that was chosen for them.
fn look_like_files(cx: &mut App) {
    theme::size::set_corners(ROW_CORNER, SHEET_CORNER);
    file_list::set_row_height(cx, ROW_HEIGHT);
    file_list::set_selection_pill(cx, true);
    file_types::show_folder_icons();
}

/// A window that was opened.
pub struct Opened {
    /// The window.
    pub window: AnyWindowHandle,
    /// Done once its first folder is there and the window is shown.
    pub first: Task<()>,
}

/// What the window opens with.
#[derive(Clone, Debug, Default)]
pub struct Opening {
    /// Folders to open, each with the file to select in it. A secondary window opens the one it was started on instead.
    pub open: Vec<LaunchTarget>,
    /// The window stays hidden until it is asked for: the app starts with Windows.
    pub tray: bool,
    /// The run is measured: the window has the place and size scripts/bench.mjs and scripts/compare.ps1 give Glint's, so
    /// the two draw alike, and nothing is kept of it.
    pub measured: bool,
    /// The app started itself again: its tabs come back whatever the settings say.
    pub again: bool,
}

impl From<launch::Request> for Opening {
    fn from(request: launch::Request) -> Self {
        Self {
            open: request.open.iter().map(launches::target).collect(),
            tray: request.tray,
            measured: false,
            again: false,
        }
    }
}

/// Opens a window whose content draws all of it. The kit's root would lie under it in one opaque color, and nothing of
/// the desktop would show through.
///
/// # Errors
///
/// Any error from GPUI opening the window.
pub(crate) fn open_clear<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)> {
    let (window, view) = open_window(options, cx, build)?;
    clear_root(window, cx)?;
    Ok((window, view))
}

/// Takes the color away that the kit gives the root of `window`.
///
/// # Errors
///
/// When the window has gone.
pub(crate) fn clear_root(window: AnyWindowHandle, cx: &mut App) -> Result<()> {
    window.update(cx, |root, _, cx| {
        if let Ok(root) = root.downcast::<base::Root>() {
            root.update(cx, |root, cx| {
                root.style().background = Some(transparent_black().into());
                cx.notify();
            });
        }
    })
}

/// How the window opens: as a run that is `measured` has it, over a program whose dialog it answers, or as usual.
fn options(measured: bool, cx: &App) -> WindowOptions {
    let dialog = file_dialog::asked(cx).map(title_of);
    let minimizes = dialog.is_none();
    let (title, (width, height), least) = match dialog {
        Some(title) => (title, (980., 640.), (620., 420.)),
        None => (NAME.into(), (1240., 780.), (520., 360.)),
    };
    let grown = interface_size::times();
    let bounds = if measured {
        Bounds::new(point(px(80.), px(60.)), size(px(1600.), px(1000.)))
    } else {
        Bounds::centered(None, size(px(width) * grown, px(height) * grown), cx)
    };
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(size(px(least.0), px(least.1))),
        // It goes out of sight with the program's window, never alone.
        is_minimizable: minimizes,
        show: false,
        ..TitleBar::window_options()
    }
}

/// Opens the window: hidden, and shown once the first folder is there or after a moment, whichever comes first, as
/// Glint does. Later starts of the app are heard from then on.
///
/// # Errors
///
/// Any error from GPUI opening the window.
pub fn open(cx: &mut App, opening: Opening) -> Result<Opened> {
    let Opening {
        open,
        tray,
        measured,
        again,
    } = opening;
    if again {
        cx.set_global(again::Again);
    }
    let options = options(measured, cx);
    let options = if perf::kept() {
        // Measured, it draws as often behind another window as in front, as Glint's does.
        WindowOptions {
            inactive_frame_interval: None,
            ..options
        }
    } else {
        options
    };
    // With the kit's root around the content: notices and dialogs are drawn in it.
    let (window, view) = open_clear(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| FilesWindow::new(window, cx))
    })?;
    let hwnd = window
        .update(cx, |_, window, _| {
            launch::set_main_window(window);
            core_bridge::hwnd_of(window)
        })
        .ok()
        .flatten();
    if let Some(hwnd) = hwnd {
        background::set_main(hwnd);
    }
    unsaved::ask_in(window, background::reveal_hidden, cx);
    if !measured {
        updates::has_a_window();
    }
    if file_dialog::is_one(cx) {
        let first = answering::begin(&view, hwnd, cx);
        return Ok(Opened { window, first });
    }
    if !measured && let Some(hwnd) = hwnd {
        place(hwnd, cx);
    }
    // Without a window, the icon is all there is to see.
    if tray && background::has_icon(cx) {
        background::start(cx, true);
    }
    let (tell, appeared) = async_channel::bounded::<()>(1);
    let showing = tell.clone();
    let show: Rc<dyn Fn()> = Rc::new(move || {
        glint_core::startup::mark("window shown");
        if let Some(hwnd) = hwnd {
            window_state::show_hwnd(hwnd);
        }
        // It is heard once.
        showing.try_send(()).ok();
    });
    if tray {
        tell.try_send(()).ok();
    }
    notices::settings_trouble(cx);
    if let Some(folder) = copy_logs() {
        glint_core::queue::queue_keep_logs(folder);
    }
    let targets = match secondary::current() {
        Some(second) => vec![LaunchTarget {
            path: tab_bar::place_of_start(&second.folder),
            select: None,
        }],
        None => open,
    };
    let listed = first_folders(targets, cx);
    // The first window's end is this one's too, once what is copied here is done, and as the person says when something
    // here isn't saved.
    if let Some(first) = secondary::current().and_then(|window| window.main) {
        glint_core::index::own::of(first);
    }
    secondary::follow_main_process(cx, |cx| fg_views::closing::once_idle(cx, background::quit));
    let shown = show_first(tray, listed, show, cx);
    launches::wait(cx);
    reachable(appeared, tray, hwnd, cx);
    let first = cx.spawn(async move |cx| {
        shown.await;
        cx.update(|cx| {
            launches::answer_waiting(cx);
            terminal::serve(window, cx);
        });
        if cx.update(|cx| background::has_icon(cx)) {
            if let Some(dir) = state_folder() {
                cx.update(|cx| got_there(dir, cx));
            }
            cx.update(rules::start);
            window
                .update(cx, |_, window, cx| {
                    from_files::offer(tray, window, cx, Arc::new(from_files::Pc));
                })
                .ok();
        }
    });
    Ok(Opened { window, first })
}

/// Whether the memory may be handed back to Windows, which can write it to the pagefile: not while a locked folder is open,
/// for its key, nor while something is packed or read with a password.
fn may_rest() -> bool {
    !glint_core::fsx::any_locked_folder() && !glint_win::memory::is_wiping()
}

/// Has the app heard and seen beside its window once that has `appeared`, or the icon alone (`tray`): later starts, the
/// icon, the taskbar. It doesn't wait for the first folder, which can be on a drive that takes a minute to answer.
fn reachable(appeared: Receiver<()>, tray: bool, hwnd: Option<Hwnd>, cx: &mut App) {
    cx.spawn(async move |cx| {
        if appeared.recv().await.is_err() {
            return;
        }
        cx.update(|cx| {
            glint_kit::rest::start(may_rest, cx);
            if keeps(cx) {
                // Ctrl+G takes the Open or Save dialog in front to the folder shown here. It also hears those dialogs
                // come, for the setting below.
                follow_dialog_keys(cx);
                glint_core::dialogs::listen();
            }
            if secondary::is_secondary() {
                launches::hear_here(cx);
            }
            if !background::has_icon(cx) {
                return;
            }
            if !tray {
                background::start(cx, false);
            }
            launches::hear(cx);
            desktops::follow(cx);
            go_on_with_copies(cx);
            // Other programs' Open and Save dialogs, where the settings want them here.
            file_dialog::serve(cx);
            quick::open_first(cx);
            if let Some(hwnd) = hwnd {
                taskbar::keep(hwnd, cx);
            }
            updates::start(tray, cx);
        });
    })
    .detach();
}

/// The keys for Open and Save dialogs, by Windows' numbers, and whether Ctrl+Alt+G is one too: beside Ctrl+G, as it was
/// before there was a choice, but not where a keyboard types a letter with it.
fn dialog_keys(cx: &App) -> (Option<(u32, u32)>, bool) {
    let chosen = choices(cx).dialog_keys.as_deref();
    let ctrl_alt_g = chosen == Some("Ctrl+G") && !fg_import::types_with_alt_gr(u32::from(b'G'));
    (chosen.and_then(platform_tray::parse), ctrl_alt_g)
}

/// The keys that take an Open or Save dialog to the folder shown are those of the settings.
fn follow_dialog_keys(cx: &mut App) {
    let choose = |cx: &mut App| {
        let (keys, ctrl_alt_g) = dialog_keys(cx);
        glint_core::dialogs::choose_keys(keys, ctrl_alt_g);
    };
    choose(cx);
    cx.observe_global::<Chosen>(choose).detach();
}

/// Where the queue writes down how far its copies are.
fn copy_logs() -> Option<PathBuf> {
    Some(glint_core::host::PathResolver.app_local_data_dir().ok()?.join("copies"))
}

/// Shows the copies that were cut off when GFiles ended the last time. Only the GFiles that has the icon does, so that
/// two don't show the same ones.
fn go_on_with_copies(cx: &App) {
    if let Some(folder) = copy_logs() {
        let app = cx.global::<core_bridge::Core>().app.clone();
        drop(glint_core::host::async_runtime::spawn(
            glint_core::queue::queue_restore(app, folder),
        ));
    }
}

/// Puts the window, hidden as yet, where it was last time, or a secondary one where the first said.
fn place(hwnd: Hwnd, cx: &App) {
    // From the message pump, as moving the window sends it messages, and more when it comes to another screen. GPUI ends
    // the process if they reach it while it is at work.
    if let Some(second) = secondary::current() {
        let (size, at) = (second.size, second.at);
        core_bridge::post_to_ui(move || window_state::place_secondary(hwnd, size, at));
    } else if let Some(data) = window_state::data_dir(&cx.global::<core_bridge::Core>().app) {
        core_bridge::post_to_ui(move || window_state::restore_hwnd(hwnd, &data));
    }
}

/// Shows the window with `show` once `listed`, its first folder, is done or takes too long ([`show_soon`]), unless the
/// start is one in the `tray`. The task is done once `listed` is.
pub(crate) fn show_first(tray: bool, listed: Task<()>, show: Rc<dyn Fn()>, cx: &mut App) -> Task<()> {
    if tray { listed } else { show_soon(listed, show, cx) }
}

/// Calls `show` once: when `listed` is done, the window's first folder, or after a moment if that takes longer. The task
/// is done once `listed` is, and the window shown.
pub(crate) fn show_soon(listed: Task<()>, show: Rc<dyn Fn()>, cx: &mut App) -> Task<()> {
    let shown = Rc::new(Cell::new(false));
    let once: Rc<dyn Fn()> = Rc::new(move || {
        if !shown.replace(true) {
            show();
        }
    });
    let on_timer = once.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_EMPTY_AFTER).await;
        on_timer();
    })
    .detach();
    cx.spawn(async move |_| {
        listed.await;
        once();
    })
}

/// Opens `targets`, with last time's tabs where they come back, and says what of them didn't.
pub(crate) fn first_folders(mut targets: Vec<LaunchTarget>, cx: &mut App) -> Task<()> {
    let explorer = explorer::explorer(cx);
    let restored = cx.try_global::<Restored>().map(|restored| restored.0.clone());
    let failed = matches!(restored, Some(Restore::HomePage(_)));
    let again = cx.has_global::<again::Again>();
    if again {
        explorer.update(cx, |explorer, _| explorer.bring_tabs_back());
    }
    let tabs_wanted = again || state::settings(cx).startup.restore_tabs;
    let tabs_return = tabs_wanted
        && explorer
            .read(cx)
            .memory()
            .session()
            .is_some_and(|session| session.panes.iter().any(|pane| !pane.paths.is_empty()));
    let mut behind = Vec::new();
    if targets.is_empty() && !failed && !tabs_return {
        let mut pages = choices(cx).start_pages.iter().map(|page| Location::parse(page));
        targets.extend(pages.next().map(|path| LaunchTarget { path, select: None }));
        behind.extend(pages);
    }
    let expected = if targets.is_empty() && tabs_wanted {
        let session = explorer.read(cx).memory().session();
        session.and_then(|session| {
            let pane = session.panes.get(session.active_pane)?;
            pane.paths.get(pane.active).cloned()
        })
    } else {
        None
    };
    // Whatever the settings say a start opens: it may be what failed.
    if targets.is_empty() && failed {
        targets.push(LaunchTarget {
            path: Location::default(),
            select: None,
        });
    }
    // The other pages come as soon as the first has its tab, not once it is read: it may be on a drive that is slow to
    // answer. Each is read when its tab is first shown.
    let pages = (!behind.is_empty()).then(|| {
        cx.subscribe(&explorer, move |explorer, event, cx| {
            if matches!(event, ExplorerEvent::TabsChanged) {
                for page in std::mem::take(&mut behind) {
                    explorer.update(cx, |explorer, cx| explorer.open_behind(page, cx));
                }
            }
        })
    });
    let listed = explorer.update(cx, |explorer, cx| explorer.init_explorer(targets, cx));
    cx.spawn(async move |cx| {
        listed.await;
        drop(pages);
        cx.update(|cx| {
            if let Some(Restore::HomePage(kept)) = restored {
                notices::tabs_left_out(&kept, cx);
            }
            // The tab shows the nearest folder that is there.
            let explorer = explorer.read(cx);
            let is_locked = |place: &Location| explorer.active_tab().is_some_and(|tab| tab.is_locked_out_of(place));
            if let Some(expected) = expected
                && !explorer.current_location().same(&expected)
                // Its own notice has said so.
                && !is_locked(&expected)
            {
                notices::gone(&expected, cx);
            }
        });
    })
}

/// Counts this start in the app's data folder `dir` until it got there ([`got_there`]) or is ended: whoever closes the
/// window while a drive keeps it waiting saw no crash. Says what the start brings back.
pub(crate) fn guard(dir: &Path, cx: &mut App) -> Restore {
    let restore = restore_guard::begin(dir);
    let dir = dir.to_path_buf();
    cx.on_app_quit(move |_| {
        restore_guard::passed(&dir);
        std::future::ready(())
    })
    .detach();
    restore
}

/// The first folder is there. Once it has been for a while and nothing brought the app down, the next start brings the
/// tabs back as well. Time says it, not a frame: GPUI calls what waits for a frame before it draws that one, and a
/// window in the tray draws none.
pub(crate) fn got_there(dir: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(GOT_THERE_AFTER).await;
        restore_guard::passed(&dir);
    })
    .detach();
}
