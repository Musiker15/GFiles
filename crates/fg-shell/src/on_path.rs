//! The command `gfiles` in every terminal: the folder with it in this account's `PATH`, once the settings say so. Only a
//! copy that the setup installed does it. Scoop and the Microsoft Store make the command known themselves, and a portable
//! copy leaves the PC as it is.

use fg_views::settings::{InTerminal, InTerminalChoice};
use glint_kit::kit::prelude::*;
use glint_win::message::environment_changed;
use glint_win::registry::{self, REG_EXPAND_SZ, REG_SZ, Value};
use std::io;
use std::path::{Path, PathBuf};

/// This account's environment variables.
const ENVIRONMENT: &str = "Environment";
const PATH: &str = "Path";
const BETWEEN: u16 = b';' as u16;

/// The folder with the command beside `exe`.
fn folder_of(exe: &Path) -> Option<PathBuf> {
    let folder = exe.with_file_name("bin");
    // A `PATH` can't hold it in a way that every program reads.
    let can_be = folder.to_str().is_some_and(|text| !text.contains([';', '%', '"']));
    (can_be && folder.join("gfiles.exe").is_file()).then_some(folder)
}

/// Whether `entry` of a `PATH` is `folder`, however it is written.
fn is_it(entry: &[u16], folder: &Path) -> bool {
    let Ok(entry) = String::from_utf16(entry) else {
        return false;
    };
    let entry = entry.trim().trim_matches('"').trim_end_matches(['\\', '/']);
    folder.to_str().is_some_and(|own| own.eq_ignore_ascii_case(entry))
}

/// The text of `path`, in Windows' own characters. None for a value that is no text, which nothing here changes.
fn text(path: &Value) -> Option<Vec<u16>> {
    let (units, _) = path.data.as_chunks::<2>();
    let units = units.iter().map(|unit| u16::from_le_bytes(*unit));
    matches!(path.kind, REG_SZ | REG_EXPAND_SZ).then(|| units.take_while(|&unit| unit != 0).collect())
}

/// Whether `folder` is in the `PATH` under `key`.
pub(crate) fn has(key: &str, folder: &Path) -> bool {
    let path = registry::get(key, PATH).as_ref().and_then(text);
    path.is_some_and(|path| path.split(|&unit| unit == BETWEEN).any(|entry| is_it(entry, folder)))
}

/// Puts `folder` at the end of the `PATH` under `key`, or takes it out. Everything else in it stays as it is written.
/// Whether something changed.
///
/// # Errors
///
/// When the registry refuses, also to say what the `PATH` is now, or that is no text.
pub(crate) fn keep(key: &str, folder: &Path, on: bool) -> io::Result<bool> {
    // One that can't be read is left alone below.
    if has(key, folder) == on {
        return Ok(false);
    }
    // With variables such as `%USERPROFILE%` in it, or not: that stays as it is.
    let (kind, path) = match registry::read(key, PATH)? {
        None => (REG_EXPAND_SZ, Vec::new()),
        Some(value) => {
            let text = text(&value).ok_or_else(|| io::Error::other("the PATH of this account is no text"))?;
            (value.kind, text)
        }
    };
    let mut entries: Vec<&[u16]> = path.split(|&unit| unit == BETWEEN).collect();
    let own: Vec<u16>;
    if on {
        own = folder.to_str().unwrap_or_default().encode_utf16().collect();
        if entries.last().is_some_and(|last| last.is_empty()) {
            entries.pop();
        }
        entries.push(&own);
    } else {
        entries.retain(|entry| !is_it(entry, folder));
    }
    let mut path = entries.join(&BETWEEN);
    path.push(0);
    let data = path.into_iter().flat_map(u16::to_le_bytes).collect();
    registry::set(key, PATH, &Value { kind, data })?;
    Ok(true)
}

/// Takes the folder beside `exe` out, as an uninstaller does. The command itself may be gone by now.
///
/// # Errors
///
/// When the registry refuses.
pub(crate) fn remove(exe: &Path) -> io::Result<()> {
    let folder = exe.with_file_name("bin");
    // One that can't be read has nothing of this copy in it.
    if has(ENVIRONMENT, &folder) && keep(ENVIRONMENT, &folder, false)? {
        environment_changed();
    }
    Ok(())
}

/// Says in the settings whether the command can be put there, and does what is chosen.
pub(crate) fn init(cx: &mut App) {
    let folder = || {
        let exe = std::env::current_exe().ok()?;
        folder_of(&exe).filter(|_| glint_core::installed_by_setup())
    };
    let own = folder();
    cx.set_global(InTerminal {
        offered: own.is_some(),
        on: own.is_some_and(|folder| has(ENVIRONMENT, &folder)),
    });
    cx.set_global(InTerminalChoice(|on, window, cx| {
        let changed = cx.background_spawn(async move {
            let exe = std::env::current_exe()?;
            let folder = folder_of(&exe).ok_or(io::ErrorKind::NotFound)?;
            if keep(ENVIRONMENT, &folder, on)? {
                environment_changed();
            }
            io::Result::Ok(())
        });
        window
            .spawn(cx, async move |cx| {
                let done = changed.await;
                cx.update(|window, cx| {
                    if let Err(error) = done {
                        let title = glint_kit::t!("Couldn't change the PATH of this account");
                        window.push_notification(Notification::error(error.to_string()).title(title), cx);
                        return;
                    }
                    cx.update_default_global::<InTerminal, _>(|now, _| now.on = on);
                    cx.refresh_windows();
                })
                .ok();
            })
            .detach();
    }));
}
