//! The app's start: Glint's services brought up in Glint's order, Files' colors over Glint's theme, and the one
//! window. Stage 0 leaves out what Glint's own window does around that: no single instance (`launch::begin`), no
//! saved state (`persistence::init`), no tray, updater or File Explorer hooks.

use crate::bench;
use crate::shell::Shell;
use glint_explorer::explorer::{self, LaunchTarget};
use glint_explorer::platform::window_state;
use glint_explorer::{aware, core_bridge, state};
use glint_kit::kit::prelude::*;
use glint_kit::{actions, i18n, interface_size, kit, perf, theme};
use glint_model::location::Location;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The name this app's folders, caches and single instance go by, so it never shares Glint's.
pub const IDENTIFIER: &str = "dev.musiker15.files-glint";

/// How long the window stays hidden waiting for the first folder, as Glint's (`startup::SHOWN_EMPTY_AFTER`).
const SHOWN_EMPTY_AFTER: Duration = Duration::from_millis(120);

/// Brings up the services the views need, in Glint's order, with Files' colors over the theme.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    kit::init(cx);
    state::init(cx);
    theme::init(cx);
    fg_theme::init(cx);
    actions::init(cx);
    core_bridge::init(cx);
    explorer::init(cx);
    aware::init(cx);
    explorer::explorer(cx).update(cx, |explorer, _| explorer.read_ahead_for_start());
}

/// What the app was started to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Show the folder, for a person.
    Show,
    /// Run the measured run on the folder (`bench`), then quit.
    BenchScroll,
}

/// Runs the app on `start` until its window closes. Returns the exit code core asked for (0 normally).
#[must_use]
pub fn run(start: Location, mode: Mode) -> i32 {
    glint_core::startup::begin();
    i18n::init();
    glint_core::startup::mark("before gpui");
    let app = application().with_assets(assets::AllAssets);
    perf::keep_frames();
    app.run(move |cx| {
        glint_core::startup::mark("gpui running");
        init(cx);
        glint_core::startup::mark("services");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if let Err(error) = open(cx, start, mode) {
            glint_core::crash::note(format_args!("couldn't open the window: {error:#}"));
            cx.quit();
        }
        cx.activate(true);
    });
    perf::write_kept();
    core_bridge::exit_code()
}

/// Opens the window, hidden, asks for the first folder, and shows the window once it is there or after
/// [`SHOWN_EMPTY_AFTER`], whichever comes first: as Glint does, so the two start alike.
///
/// # Errors
///
/// Any error from GPUI opening the window.
fn open(cx: &mut App, start: Location, mode: Mode) -> Result<()> {
    let grown = interface_size::times();
    let bounds = if perf::kept() || mode == Mode::BenchScroll {
        // Measured, the window has the place and size scripts/bench.mjs gives Glint's, so frames cost alike.
        Bounds::new(point(px(80.), px(60.)), size(px(1600.), px(1000.)))
    } else {
        Bounds::centered(None, size(px(1240.) * grown, px(780.) * grown), cx)
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("files-glint".into()),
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
    let window = cx.open_window(options, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| Shell::new(window, cx))
    })?;
    let hwnd = window
        .update(cx, |_, window, _| core_bridge::hwnd_of(window))
        .ok()
        .flatten();
    let shown = Rc::new(Cell::new(false));
    let reveal: Rc<dyn Fn()> = Rc::new(move || {
        if !shown.replace(true) {
            glint_core::startup::mark("window shown");
            if let Some(hwnd) = hwnd {
                window_state::show_hwnd(hwnd);
            }
        }
    });
    let folder = start.clone();
    let first = explorer::explorer(cx).update(cx, |explorer, cx| {
        explorer.init_explorer(
            vec![LaunchTarget {
                path: start,
                select: None,
            }],
            cx,
        )
    });
    let on_timer = reveal.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SHOWN_EMPTY_AFTER).await;
        on_timer();
    })
    .detach();
    let handle: AnyWindowHandle = window.into();
    cx.spawn(async move |cx| {
        first.await;
        reveal();
        if mode == Mode::BenchScroll {
            cx.update(|cx| bench::start(folder, handle, cx));
        }
    })
    .detach();
    Ok(())
}
