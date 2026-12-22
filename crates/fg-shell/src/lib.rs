//! GFiles' window, in place of glint-ui's: the start of Glint's services ([`init`]), the window ([`open`]) and
//! what is wired in it. Files' parts come from fg-views, the file list, the address field, the menus and the notices
//! from glint-views, and everything about folders from glint-explorer.
//!
//! `glint-ui` keeps its wiring to itself, so what is needed of it is written again here, smaller; where a function
//! follows one of its, the doc says which.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod actions;
mod basket;
mod compare;
mod events;
mod info_pane;
mod keys;
mod launches;
mod lego;
mod look;
mod menu;
mod notices;
mod pairs;
mod pane;
mod status_line;
mod window;

#[cfg(test)]
mod tests;

pub use window::FilesWindow;

use glint_explorer::explorer::{self, LaunchTarget, Memory};
use glint_explorer::platform::{launch, secondary, window_state};
use glint_explorer::{aware, core_bridge, persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::{actions as glint_keys, interface_size, kit, perf, theme};
use glint_model::location::Location;
use glint_model::store::Accent;
use glint_views::components::{disk_usage, file_list, marked, status_bar};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// What the app is called: Glint and Files.
pub const NAME: &str = "GFiles";

/// The file `scripts/install.ps1` leaves next to the app: a copy that has it stays where it is, so Windows may be told
/// to run it.
pub const INSTALL_MARK: &str = "GFiles.install.json";

/// Has Glint's crates call the app by its name, in what is shown and in what Windows keeps. First thing in `main`; a
/// second call changes nothing.
pub fn name_the_app() {
    glint_model::i18n::set_app_name(NAME);
    glint_core::set_install_mark(INSTALL_MARK);
}

/// How long the window stays hidden waiting for the first folder, as Glint's (`startup::SHOWN_EMPTY_AFTER`).
const SHOWN_EMPTY_AFTER: Duration = Duration::from_millis(120);

/// Files' details rows at their default size, 36 px (`Helpers/Layout/LayoutSizeKindHelper.cs:59-74`).
const ROW_HEIGHT: Rems = rems(2.25);

/// Brings up the services the views need, in Glint's order (`glint-ui/src/lib.rs:65-83`, `startup.rs:123-155`), with
/// Files' colors over the theme and Files' rows in the list. The app's identifier must be set by now: the saved state
/// is read here, from the folder it names.
pub fn init(cx: &mut App) {
    name_the_app();
    gpui_kit::init(cx);
    kit::init(cx);
    state::init(cx);
    // The settings are in it, and the theme reads them.
    let first = persistence::state_path().is_none_or(|path| !path.exists());
    persistence::init(cx);
    if first {
        first_start(cx);
    }
    persistence::on_save_failed(cx, notices::save_failed);
    theme::init(cx);
    fg_theme::init(cx);
    keys::set();
    glint_keys::init(cx);
    core_bridge::init(cx);
    status_bar::init(cx);
    explorer::init(cx);
    aware::init(cx);
    let explorer = explorer::explorer(cx);
    explorer.update(cx, |explorer, _| explorer.read_ahead_for_start());
    if let Some(saved) = persistence::app(cx).cloned() {
        explorer.update(cx, |explorer, cx| {
            explorer.set_memory(Memory::from_app_state(saved), cx);
        });
    }
    disk_usage::init(cx);
    marked::init(cx);
    glint_views::dialogs::remote::push_to_core(cx);
    look_like_files(cx);
    look::init(cx);
}

/// What Files sets otherwise than Glint before anyone has chosen: the info pane is closed
/// (`Services/Settings/InfoPaneSettingsService.cs:8-36`), and the accent is Windows' (`SystemAccentColor`).
fn first_start(cx: &mut App) {
    state::update(cx, |settings| {
        settings.preview.show_preview_pane = false;
        settings.accent = Accent::Windows;
    });
}

/// `WinUI`'s corners, which Files keeps: 4 px on rows and tiles (`ControlCornerRadius`), 8 px on what floats
/// (`OverlayCornerRadius`).
const ROW_CORNER: Pixels = px(4.);
const SHEET_CORNER: Pixels = px(8.);

/// Files' look of Glint's views: its corners, the rows' height, and the accent pill on what is selected.
fn look_like_files(cx: &mut App) {
    theme::size::set_corners(ROW_CORNER, SHEET_CORNER);
    file_list::set_row_height(cx, ROW_HEIGHT);
    file_list::set_selection_pill(cx, true);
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
    /// The run is measured: the window has the place and size scripts/bench.mjs and scripts/compare.ps1 give Glint's, so
    /// the two draw alike, and nothing is kept of it.
    pub measured: bool,
}

impl From<launch::Request> for Opening {
    fn from(request: launch::Request) -> Self {
        Self {
            open: request.open.iter().map(launches::target).collect(),
            measured: false,
        }
    }
}

/// Opens the window: hidden, and shown once the first folder is there or after a moment, whichever comes first, as
/// Glint does. Later starts of the app are heard from then on.
///
/// # Errors
///
/// Any error from GPUI opening the window.
pub fn open(cx: &mut App, opening: Opening) -> Result<Opened> {
    let Opening { open, measured } = opening;
    let grown = interface_size::times();
    if measured {
        look::leave_alone(cx);
    }
    let bounds = if measured {
        Bounds::new(point(px(80.), px(60.)), size(px(1600.), px(1000.)))
    } else {
        Bounds::centered(None, size(px(1240.) * grown, px(780.) * grown), cx)
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(NAME.into()),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(size(px(520.), px(360.))),
        show: false,
        ..TitleBar::window_options()
    };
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
    let (window, _) = open_window(options, cx, |window, cx| {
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
    let shown = Rc::new(Cell::new(false));
    let reveal: Rc<dyn Fn()> = Rc::new(move || {
        if !shown.replace(true) {
            glint_core::startup::mark("window shown");
            if let Some(hwnd) = hwnd {
                // Another window of a running GFiles goes where, and as big as, that one said.
                if let Some(second) = secondary::current() {
                    window_state::place_secondary(hwnd, second.size, second.at);
                }
                window_state::show_hwnd(hwnd);
            }
        }
    });
    notices::settings_unread(cx);
    let targets = match secondary::current() {
        Some(second) => vec![LaunchTarget {
            path: second.folder.clone(),
            select: None,
        }],
        None if open.is_empty() => vec![LaunchTarget {
            path: Location::default(),
            select: None,
        }],
        None => open,
    };
    let listed = explorer::explorer(cx).update(cx, |explorer, cx| explorer.init_explorer(targets, cx));
    // The first window's end is this one's too.
    secondary::follow_main_process(cx, |cx| cx.quit());
    let on_timer = reveal.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_EMPTY_AFTER).await;
        on_timer();
    })
    .detach();
    let first = cx.spawn(async move |cx| {
        listed.await;
        reveal();
        if !measured && !secondary::is_secondary() {
            cx.update(launches::hear);
        }
    });
    Ok(Opened { window, first })
}
