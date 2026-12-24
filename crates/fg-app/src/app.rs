//! The app's start and end: what the command line asks for, the run itself. The services and the
//! window are `fg_shell`'s. Not there yet: an updater.

use crate::bench;
use fg_shell::Opening;
use glint_explorer::core_bridge;
use glint_explorer::explorer::LaunchTarget;
use glint_explorer::platform::launch::{self, Startup};
use glint_explorer::platform::{preview_host, secondary, tray};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, perf};
use glint_model::location::Location;
use std::ffi::OsString;

/// What a start of the app comes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Launched {
    /// This is the copy that runs, or a secondary window of it: it opens what the start asked for.
    Run(launch::Request),
    /// A measured run on a folder, beside whatever runs.
    Measured(Measured),
    /// Nothing more to do: the copy that runs has it, or File Explorer.
    Exit,
}

/// A measured run.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Measured {
    /// The folder it opens, alone. Without one last time's tabs come back, as in any start.
    pub folder: Option<Location>,
    /// Whether the folder is opened and scrolled as Glint's measured run does (`bench`), or the start alone is measured.
    pub scroll: bool,
}

/// What this start comes to, by its command line `args` (without the program's name). A run that is measured, by
/// `--bench-scroll <folder>` or because its numbers are kept (`measuring`), neither asks for a running copy nor becomes
/// one: `begin` ([`launch::begin`]) isn't called then.
///
/// # Errors
///
/// When `--bench-scroll` has no folder after it.
pub fn launched(
    args: impl IntoIterator<Item = OsString>,
    measuring: bool,
    begin: impl FnOnce() -> Startup,
) -> Result<Launched, &'static str> {
    let mut args = args.into_iter();
    let first = args.next();
    let (folder, scroll) = match first {
        Some(flag) if flag == "--bench-scroll" => {
            let folder = args.next().ok_or("--bench-scroll needs the folder to measure")?;
            (Some(folder), true)
        }
        folder if measuring => (folder, false),
        _ => {
            return Ok(match begin() {
                Startup::Run(request) => Launched::Run(request),
                Startup::Exit => Launched::Exit,
            });
        }
    };
    let folder = folder.map(unquoted).map(Location::from_path);
    Ok(Launched::Measured(Measured { folder, scroll }))
}

/// Whether the command line `args` only asks to take out what Windows runs this copy for, as an uninstaller does.
pub fn removes_integration(args: impl IntoIterator<Item = OsString>) -> bool {
    args.into_iter().eq(["--remove-integration"])
}

/// Whether this run's numbers are kept: of its start (scripts/bench.mjs) or its frames (scripts/compare.ps1).
#[must_use]
pub fn measuring() -> bool {
    perf::kept() || std::env::var_os("GLINT_BENCH_START").is_some()
}

/// A folder as the command line gave it, without the quotes round it. `GFiles "C:\"` arrives as `C:"` (Windows reads
/// `\"` as a quote inside the name), which is the drive's root, not the drive's current folder.
fn unquoted(arg: OsString) -> OsString {
    let Some(text) = arg.to_str() else { return arg };
    let text = text.trim().trim_matches('"');
    if matches!(text.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
        return format!("{text}\\").into();
    }
    text.into()
}

/// Runs the app until its window closes: on what `launched` asks for, and where it started itself `again` with the tabs it
/// had. Returns the exit code core asked for
/// (0 normally).
#[must_use]
pub fn run(launched: Launched, again: bool) -> i32 {
    let search = matches!(&launched, Launched::Run(request) if request.quick_search);
    let (mut opening, scrolled) = match launched {
        Launched::Exit => return 0,
        Launched::Run(request) => {
            fg_shell::leave_the_start_folder();
            (Opening::from(request), None)
        }
        Launched::Measured(Measured { folder, scroll }) => {
            let targets = folder.iter().map(|folder| LaunchTarget {
                path: folder.clone(),
                select: None,
            });
            let opening = Opening {
                open: targets.collect(),
                tray: false,
                measured: true,
                again: false,
            };
            (opening, folder.filter(|_| scroll))
        }
    };
    opening.again = again;
    let shows = !opening.tray;
    // The last session's folders are read ahead; a secondary window has its own one.
    if !secondary::is_secondary() {
        glint_core::startup::begin();
    }
    i18n::init_with(fg_shell::language_of_start().as_deref());
    glint_core::startup::mark("before gpui");
    let app = application().with_assets(assets::AllAssets);
    perf::keep_frames();
    app.run(move |cx| {
        glint_core::startup::mark("gpui running");
        fg_shell::init(cx, &opening);
        if search {
            fg_shell::starts_with_search(cx);
        }
        glint_core::startup::mark("services");
        cx.on_window_closed(|cx, _| {
            fg_shell::window_closed(cx);
        })
        .detach();
        if !fg_shell::read_dialog(cx) {
            // It is Windows' again once this one ends.
            return cx.quit();
        }
        match fg_shell::open(cx, opening) {
            Ok(opened) => {
                cx.spawn(async move |cx| {
                    opened.first.await;
                    if let Some(folder) = scrolled {
                        cx.update(|cx| bench::start(folder, opened.window, cx));
                    }
                })
                .detach();
            }
            Err(error) => {
                glint_core::crash::note(format_args!("couldn't open the window: {error:#}"));
                cx.quit();
            }
        }
        if shows && !fg_shell::answers_a_dialog(cx) {
            cx.activate(true);
        }
    });
    // The icon goes with the app.
    tray::shutdown();
    // Windows' previewer lets go of the file it showed.
    preview_host::shutdown();
    perf::write_kept();
    core_bridge::exit_code()
}
