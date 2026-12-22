//! GFiles.exe: Files' look on Glint's engine. Started with a folder, it opens there; without, on the home page.
//! `GFiles --bench-scroll <folder>` runs the measured run on the folder (`fg_app::bench`) and quits.
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fg_app::app::Mode;
use glint_explorer::platform::secondary;
use glint_model::location::Location;

/// Glint's allocator, so the two measure alike.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // First of all: nothing may read a folder's name before it is this app's own.
    if !glint_core::host::set_identifier(fg_app::app::IDENTIFIER) {
        // Going on would read and write Glint's folders.
        eprintln!("GFiles: the app's identifier was read before it was set");
        std::process::exit(1);
    }
    fg_shell::name_the_app();
    glint_core::startup::mark("main");
    // Glint's helpers run as the app's own exe started again with a worker's arguments.
    if let Some(code) = glint_core::worker() {
        std::process::exit(code);
    }
    let refuse = |why: String| -> ! {
        eprintln!("GFiles: {why}");
        std::process::exit(2);
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // "New window" (`--window <folder>`), started by a running one.
    let asked = match secondary::parse(args.clone()) {
        Ok(asked) => asked,
        Err(why) => refuse(why.to_string()),
    };
    let (mode, start) = match (&asked, fg_app::app::start_args(args)) {
        (Some(window), _) => (Mode::Show, window.folder.clone()),
        (None, Ok((mode, folder))) => (mode, folder.map_or_else(Location::default, Location::from_path)),
        (None, Err(why)) => refuse(why.to_string()),
    };
    // Kept until the end: later starts tell by it that this one runs.
    let (_first, second) = match asked {
        Some(window) => (None, Some(window)),
        None => fg_app::app::first_or_second(fg_shell::NAME, &start),
    };
    if let Some(window) = second {
        secondary::enter(window);
    }
    let code = fg_app::app::run(start, mode);
    if code != 0 {
        std::process::exit(code);
    }
}
