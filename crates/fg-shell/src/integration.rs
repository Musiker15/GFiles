//! What Windows runs GFiles for, taken out again: `GFiles --remove-integration`, which scripts/install.ps1 calls before it
//! deletes the app.

use crate::{IDENTIFIER, NAME, on_path, win_e};
use glint_win::registry;
use std::path::Path;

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
    let rest = forget(RUN, SENDERS, &exe).map_err(|error| error.to_string());
    let helper = win_e::remove(&exe).map_err(|error| error.to_string());
    let command = on_path::remove(&exe).map_err(|error| error.to_string());
    glint_win::shell::associations_changed();
    entries.and(rest).and(helper).and(command)
}

/// Deletes the value under `run` that starts `exe`, and the app's name under `senders`.
///
/// # Errors
///
/// When a registry entry can't be deleted.
pub(crate) fn forget(run: &str, senders: &str, exe: &Path) -> std::io::Result<()> {
    let starts = registry::get_string(run, NAME);
    let ours = |command: &str| {
        let path = command.strip_prefix('"').and_then(|rest| rest.split('"').next());
        path.is_some_and(|path| path.eq_ignore_ascii_case(&exe.display().to_string()))
    };
    if starts.is_some_and(|command| ours(&command)) {
        registry::delete_value(run, NAME)?;
    }
    registry::delete_tree(&format!(r"{senders}\{IDENTIFIER}"))
}
