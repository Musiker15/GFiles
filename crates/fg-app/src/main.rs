//! fg-app.exe: Files' look on Glint's engine. Started with a folder, it opens there; without, in the user's folder.
//! `fg-app --bench-scroll <folder>` runs the measured run on the folder (`fg_app::bench`) and quits.
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use glint_model::location::Location;

/// Glint's allocator, so the two measure alike.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // First of all: nothing may read a folder's name before it is this app's own.
    if !glint_core::host::set_identifier(fg_app::app::IDENTIFIER) {
        // Going on would read and write Glint's folders.
        eprintln!("fg-app: the app's identifier was read before it was set");
        std::process::exit(1);
    }
    glint_core::startup::mark("main");
    // Glint's helpers run as the app's own exe started again with a worker's arguments.
    if let Some(code) = glint_core::worker() {
        std::process::exit(code);
    }
    let (mode, folder) = match fg_app::app::start_args(std::env::args_os().skip(1)) {
        Ok(asked) => asked,
        Err(why) => {
            eprintln!("fg-app: {why}");
            std::process::exit(2);
        }
    };
    let start = folder
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(|| Location::parse("C:\\"), Location::from_path);
    let code = fg_app::app::run(start, mode);
    if code != 0 {
        std::process::exit(code);
    }
}
