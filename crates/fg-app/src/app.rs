//! The app's start and end: its identifier, what the command line asks for, the run itself. The services and the
//! window are `fg_shell`'s. Not there yet: a single instance (`launch::begin`), the tray, an updater, File Explorer's
//! hooks.

use crate::bench;
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, perf};
use glint_model::location::Location;
use std::ffi::OsString;

/// The name this app's folders, caches and single instance go by, so it never shares Glint's.
pub const IDENTIFIER: &str = "dev.musiker15.files-glint";

/// What the app was started to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Show the folder, for a person.
    Show,
    /// Run the measured run on the folder (`bench`), then quit.
    BenchScroll,
}

/// What the command line asks for, `args` without the program's name: a folder to open (`None` for the
/// home page), or `--bench-scroll <folder>`.
///
/// # Errors
///
/// When `--bench-scroll` has no folder after it.
pub fn start_args(args: impl IntoIterator<Item = OsString>) -> Result<(Mode, Option<OsString>), &'static str> {
    let mut args = args.into_iter();
    match args.next() {
        Some(flag) if flag == "--bench-scroll" => match args.next() {
            Some(folder) => Ok((Mode::BenchScroll, Some(unquoted(folder)))),
            None => Err("--bench-scroll needs the folder to measure"),
        },
        folder => Ok((Mode::Show, folder.map(unquoted))),
    }
}

/// A folder as the command line gave it, without the quotes round it. `fg-app "C:\"` arrives as `C:"` (Windows reads
/// `\"` as a quote inside the name), which is the drive's root, not the drive's current folder.
fn unquoted(arg: OsString) -> OsString {
    let Some(text) = arg.to_str() else { return arg };
    let text = text.trim().trim_matches('"');
    if matches!(text.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
        return format!("{text}\\").into();
    }
    text.into()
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
        fg_shell::init(cx);
        glint_core::startup::mark("services");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        // Its start or its frames are measured: the window has Glint's place and size (scripts/compare.ps1).
        let measured = perf::kept() || mode == Mode::BenchScroll || std::env::var_os("GLINT_BENCH_START").is_some();
        match fg_shell::open(cx, start.clone(), measured) {
            Ok(opened) => {
                cx.spawn(async move |cx| {
                    opened.first.await;
                    if mode == Mode::BenchScroll {
                        cx.update(|cx| bench::start(start, opened.window, cx));
                    }
                })
                .detach();
            }
            Err(error) => {
                glint_core::crash::note(format_args!("couldn't open the window: {error:#}"));
                cx.quit();
            }
        }
        cx.activate(true);
    });
    perf::write_kept();
    core_bridge::exit_code()
}
