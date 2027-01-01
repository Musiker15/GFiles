//! GFiles.exe: Files' look on Glint's engine. Started with a folder, it opens there; without, on the home page.
//! `GFiles --bench-scroll <folder>` runs the measured run on the folder (`fg_app::bench`) and quits.
//! `GFiles --remove-integration` takes out what File Explorer and Windows run this copy for, shows nothing, and ends with 0,
//! or with 1 if something was left.
//! `GFiles --win-e-helper` waits for Win+E while no GFiles runs, on a Windows that asks nobody whose the key is.
//! `GFiles --after=<process>` is how it starts itself again: it waits for that process to end and brings the tabs back.
//! `GFiles --profile=<id>`, before anything else, opens the window of that profile, and `--profile=` that of the first one.
//! `GFiles --extension-worker` runs a function of an extension, with nothing but what the GFiles that started it hands it.
//! `GFiles --pdf-worker` reads PDFs and makes new ones, with nothing but what the GFiles that started it hands it.
//! `GFiles --model-worker` reads a 3D model, with nothing but the path that the GFiles that started it hands it.
//! `GFiles --cli …` is how `gfiles` in a terminal runs it (crates/fg-console): it prints and shows no window.
//! `GFiles --set-owner <sid> <item> <path>` is how it runs itself as an administrator: it gives the item to that account,
//! shows nothing, and ends with 0 or the code of Windows' error (`fg_properties::owner_worker`).
//! `GFiles --set-compatibility <words> <program>` is the other: it sets how that program runs for all users
//! (`fg_properties::compatibility_worker`).
#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use fg_app::app;
use glint_explorer::platform::launch;
use glint_win::memory::WipingHeap;

/// Glint's allocator, so the two measure alike. What is freed while a password is typed or used goes back wiped.
#[global_allocator]
static HEAP: WipingHeap<mimalloc::MiMalloc> = WipingHeap(mimalloc::MiMalloc);

fn main() {
    // Before anything is started: the helpers and tools take it over from this process.
    glint_win::process::without_error_boxes();
    // The process an extension runs in. It gives up its rights before anything else, and needs no folder of the app's.
    if let Some(code) = fg_extensions::worker() {
        std::process::exit(code);
    }
    // So does the one that works with PDFs.
    if let Some(code) = fg_pdf::worker() {
        std::process::exit(code);
    }
    // And the one that reads 3D models.
    if let Some(code) = fg_models::worker() {
        std::process::exit(code);
    }
    // First of all: nothing may read a folder's name before it is this app's own.
    if !glint_core::host::set_identifier(fg_shell::IDENTIFIER) {
        // Going on would read and write Glint's folders.
        eprintln!("GFiles: the app's identifier was read before it was set");
        std::process::exit(1);
    }
    // The same goes for the profile's name: its folder is another one.
    let profile = fg_shell::profile_of_start(std::env::args_os().nth(1).as_deref());
    glint_core::profile::choose(profile);
    fg_shell::name_the_app();
    glint_core::startup::mark("main");
    // Glint's helpers run as the app's own exe started again with a worker's arguments.
    if let Some(code) = glint_core::worker() {
        std::process::exit(code);
    }
    // `gfiles` in a terminal: no window, and nothing asked of the one that runs but what the command says.
    if let Some(code) = fg_shell::run_command_line(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    // Started once more as an administrator, for this alone.
    if let Some(code) = fg_properties::owner_worker(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    if let Some(code) = fg_properties::compatibility_worker(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    if fg_shell::is_helper(std::env::args_os().skip(1)) {
        return fg_shell::run_helper();
    }
    if app::removes_integration(std::env::args_os().skip(1)) {
        // Before any window, and without asking whether another copy runs.
        if let Err(why) = fg_shell::remove_integration() {
            glint_core::crash::note(format_args!(
                "GFiles couldn't give File Explorer everything back: {why}"
            ));
            std::process::exit(1);
        }
        return;
    }
    let mut args = glint_core::profile::arguments().peekable();
    // Started by the last one, which has to end first: this one would hand itself over to it.
    let again = fg_shell::wait_for_the_last(args.peek().map(std::ffi::OsString::as_os_str));
    // One GFiles runs: a later start hands it its folders and ends here, before any window.
    let launched = match app::launched(args, app::measuring(), launch::begin) {
        Ok(launched) => launched,
        Err(why) => {
            eprintln!("GFiles: {why}");
            std::process::exit(2);
        }
    };
    let code = app::run(launched, again);
    if code != 0 {
        std::process::exit(code);
    }
}
