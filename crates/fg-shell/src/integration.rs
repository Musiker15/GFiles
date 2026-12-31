//! What Windows runs GFiles for, taken out again: `GFiles --remove-integration`, which scripts/install.ps1 calls before it
//! deletes the app.

use crate::{IDENTIFIER, NAME, on_path, win_e};
use glint_core::recent::link_target;
use glint_win::registry;
use glint_win::shell::KnownFolder;
use std::path::{Path, PathBuf};

/// What Windows starts at sign-in.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The names Windows shows over the notifications of apps without a package. GPUI writes ours with the first one.
const SENDERS: &str = r"Software\Classes\AppUserModelId";

/// Gives File Explorer back what this copy took of it (its menu, folders, Win+E), and doesn't start it with Windows any
/// more. Another copy's entries stay. Blocks on the registry.
///
/// # Errors
///
/// Says what couldn't be taken out. What could is gone.
pub fn remove_integration() -> Result<(), String> {
    let entries = glint_core::verbs::take_out().map_err(|error| error.to_string());
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let rest = forget(RUN, SENDERS, &exe, in_start_menu().as_deref()).map_err(|error| error.to_string());
    let helper = win_e::remove(&exe).map_err(|error| error.to_string());
    let command = on_path::remove(&exe).map_err(|error| error.to_string());
    glint_win::shell::associations_changed();
    entries.and(rest).and(helper).and(command)
}

/// The GFiles that the Start menu opens. All copies share that one entry, which stays with the first of them.
fn in_start_menu() -> Option<PathBuf> {
    let programs = KnownFolder::Programs.path().ok()?;
    link_target(&programs.join(format!("{NAME}.lnk")))
}

/// Deletes the value under `run` that starts `exe`, and the app's name under `senders`. The name stays where the Start menu
/// opens another copy that is still there (`in_start_menu`): Windows shows it over that one's notifications.
///
/// # Errors
///
/// When a registry entry can't be deleted.
pub(crate) fn forget(run: &str, senders: &str, exe: &Path, in_start_menu: Option<&Path>) -> std::io::Result<()> {
    let is_this = |path: &str| path.eq_ignore_ascii_case(&exe.display().to_string());
    let starts = registry::get_string(run, NAME);
    let ours = |command: &str| {
        let path = command.strip_prefix('"').and_then(|rest| rest.split('"').next());
        path.is_some_and(is_this)
    };
    if starts.is_some_and(|command| ours(&command)) {
        registry::delete_value(run, NAME)?;
    }
    if in_start_menu.is_some_and(|other| !is_this(&other.display().to_string()) && other.is_file()) {
        return Ok(());
    }
    registry::delete_tree(&format!(r"{senders}\{IDENTIFIER}"))
}
