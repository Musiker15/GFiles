//! File Explorer's Home, or Quick access in Windows 10: the folders and files pinned there, and those used lately.

use crate::error::{CallError, Named};
use crate::shell::context_menu::ContextMenu;
use crate::shell::{display_name, each_in, paths_in};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, SHCreateItemFromParsingName, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Interface as _, w};

/// What File Explorer has pinned to Quick access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// A folder, by its path.
    Folder(PathBuf),
    /// The Recycle Bin, which has no path.
    RecycleBin,
}

impl Pin {
    /// Whether it is the same place as `other`, however their names are written.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Folder(one), Self::Folder(two)) => {
                let lower = |path: &Path| path.to_str().map(str::to_lowercase);
                one == two || lower(one).is_some_and(|one| lower(two) == Some(one))
            }
            (one, two) => one == two,
        }
    }
}

/// The Recycle Bin's name in the shell's namespace.
const RECYCLE_BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// The folders pinned to Quick access, in File Explorer's order. Those it only lists because they are used a lot are
/// left out, and so is a pin of anything but a folder or the Recycle Bin.
///
/// # Errors
///
/// When the shell can't give the list, as on a thread without COM.
pub fn pinned() -> Result<Vec<Pin>, CallError> {
    let mut pins = Vec::new();
    each_pinned(|pin, _| {
        if !pins.contains(&pin) {
            pins.push(pin);
        }
    })?;
    Ok(pins)
}

/// Gives `visit` everything that is pinned to Quick access, with the item that stands for it there.
///
/// # Errors
///
/// When the shell can't give the list.
fn each_pinned(mut visit: impl FnMut(Pin, &IShellItem)) -> Result<(), CallError> {
    let mut is_pinned = PROPERTYKEY::default();
    // SAFETY: the name is a literal, and the key is a local the call writes.
    unsafe { PSGetPropertyKeyFromName(w!("System.Home.IsPinned"), &raw mut is_pinned) }
        .named("PSGetPropertyKeyFromName")?;
    // "Frequent folders", which lists the pinned ones first.
    // SAFETY: the name is a literal, and no bind context is passed.
    let folders: IShellItem =
        unsafe { SHCreateItemFromParsingName(w!("shell:::{3936e9e4-d92c-4eee-a85a-bc16d5ea0819}"), None::<&IBindCtx>) }
            .named("SHCreateItemFromParsingName")?;
    each_in(&folders, |item| {
        let Ok(item2) = item.cast::<IShellItem2>() else { return };
        // SAFETY: a method of a live item, with the key by reference.
        if !unsafe { item2.GetBool(&raw const is_pinned) }.is_ok_and(windows::core::BOOL::as_bool) {
            return;
        }
        let pin = match display_name(item, SIGDN_FILESYSPATH) {
            Some(path) => Some(Pin::Folder(path.into())),
            None => display_name(item, SIGDN_DESKTOPABSOLUTEPARSING)
                .filter(|name| name.eq_ignore_ascii_case(RECYCLE_BIN))
                .map(|_| Pin::RecycleBin),
        };
        if let Some(pin) = pin {
            visit(pin, item);
        }
    })
}

/// Pins `pin` to Quick access, as "Pin to Quick access" in its menu does. One that is pinned stays so.
///
/// # Errors
///
/// When the shell doesn't know it, or can't pin it.
pub fn pin(pin: &Pin) -> Result<(), CallError> {
    // Pinning it again could take it out.
    if pinned()?.iter().any(|one| one.same(pin)) {
        return Ok(());
    }
    let name = match pin {
        Pin::Folder(path) => HSTRING::from(path.as_os_str()),
        Pin::RecycleBin => HSTRING::from(RECYCLE_BIN),
    };
    // SAFETY: the name is a NUL-terminated `HSTRING` that lives until the call returns; no bind context is passed.
    let item: IShellItem =
        unsafe { SHCreateItemFromParsingName(&name, None::<&IBindCtx>) }.named("SHCreateItemFromParsingName")?;
    ContextMenu::of_item(&item)?.invoke(None, c"pintohome", true)
}

/// Takes `pin` out of Quick access. The folder stays. One that isn't pinned is left alone.
///
/// # Errors
///
/// When the shell can't.
pub fn unpin(pin: &Pin) -> Result<(), CallError> {
    let mut done = Ok(());
    each_pinned(|one, item| {
        if one.same(pin) && done.is_ok() {
            // A folder that has gone has only the second.
            let menu = ContextMenu::of_item(item);
            done = menu.and_then(|menu| {
                menu.invoke(None, c"unpinfromhome", true)
                    .or_else(|_| menu.invoke(None, c"remove", true))
            });
        }
    })?;
    done
}

/// The path of each item that Home lists. An item without a path in the file system is left out. This takes about
/// 10 ms, and a pin on a share that doesn't answer holds nothing up.
///
/// # Errors
///
/// When the shell can't give the list, as on a thread without COM.
pub fn items() -> Result<Vec<PathBuf>, CallError> {
    // The list has no known folder's ID, only its class, which Windows 11 kept from Quick access.
    // SAFETY: the name is a literal, and no bind context is passed.
    let home: IShellItem =
        unsafe { SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None::<&IBindCtx>) }
            .named("SHCreateItemFromParsingName")?;
    paths_in(&home)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    /// Whatever is pinned on this PC: each is a folder's absolute path or the Recycle Bin, and each once.
    #[test]
    fn pins_are_folders_or_the_recycle_bin_each_once() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let pins = pinned().expect("the pinned folders are listed");
        for (at, pin) in pins.iter().enumerate() {
            if let Pin::Folder(path) = pin {
                assert!(path.is_absolute(), "{}", path.display());
            }
            assert!(!pins[..at].contains(pin), "{pin:?} twice");
        }
    }

    #[test]
    fn home_gives_the_paths_of_what_it_lists() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let paths = items().expect("Home is listed");
        assert!(paths.iter().all(|path| path.is_absolute()));
    }
}
