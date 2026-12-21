//! File Explorer's Home, or Quick access in Windows 10: the folders and files pinned there, and those used lately.

use crate::error::{CallError, Named};
use crate::shell::{display_name, each_in, paths_in};
use std::path::PathBuf;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, SHCreateItemFromParsingName, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH,
};
use windows::core::{Interface as _, w};

/// What File Explorer has pinned to Quick access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// A folder, by its path.
    Folder(PathBuf),
    /// The Recycle Bin, which has no path.
    RecycleBin,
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
    let mut is_pinned = PROPERTYKEY::default();
    // SAFETY: the name is a literal, and the key is a local the call writes.
    unsafe { PSGetPropertyKeyFromName(w!("System.Home.IsPinned"), &raw mut is_pinned) }
        .named("PSGetPropertyKeyFromName")?;
    // "Frequent folders", which lists the pinned ones first.
    // SAFETY: the name is a literal, and no bind context is passed.
    let folders: IShellItem =
        unsafe { SHCreateItemFromParsingName(w!("shell:::{3936e9e4-d92c-4eee-a85a-bc16d5ea0819}"), None::<&IBindCtx>) }
            .named("SHCreateItemFromParsingName")?;
    let mut pins = Vec::new();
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
        pins.extend(pin.filter(|pin| !pins.contains(pin)));
    })?;
    Ok(pins)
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
