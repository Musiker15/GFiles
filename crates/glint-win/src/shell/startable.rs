//! What Windows lists to be started: the programs of the Start menu, those of the Microsoft Store among them, and the
//! tasks of the Control Panel. Each has its name in Windows' language.

use super::id_list::IdList;
use super::item::{ShellItem, display_name, each_in};
use super::properties::PropertyKey;
use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::gdi::Pixels;
use crate::shell::PictureKind;
use glint_num::size_u32;
use std::ffi::OsStr;
use std::path::Path;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItem2, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, Interface as _, w};

/// A list of Windows'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartList {
    /// The programs of the Start menu.
    Programs,
    /// The tasks of the Control Panel.
    Tasks,
}

impl StartList {
    /// The folder of the shell that has it.
    ///
    /// # Errors
    ///
    /// When Windows has none.
    fn folder(self) -> Result<ShellItem, CallError> {
        ShellItem::from_path(Path::new(match self {
            Self::Programs => "shell:AppsFolder",
            Self::Tasks => "shell:::{ED7BA470-8E54-465E-825C-99712043E01C}",
        }))
    }
}

/// One of a [`StartList`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Startable {
    /// What Windows knows it by in its list.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// The file or the address that it opens, if it says so. A program of the Store doesn't.
    pub target: Option<String>,
    /// For a task, the part of the Control Panel that it is in.
    pub part: Option<String>,
    /// For a task, what else it is found by, separated by semicolons.
    pub words: Option<String>,
}

/// Everything in `list`, as Windows has it: in no order, and some names more than once. It takes a while, and any thread
/// that isn't in the multithreaded apartment can ask.
///
/// # Errors
///
/// When Windows can't list it.
pub fn startables(list: StartList) -> Result<Vec<Startable>, CallError> {
    Sta::run(|| {
        let (target, part, words) = (
            PropertyKey::by_name("System.Link.TargetParsingPath").filter(|_| list == StartList::Programs),
            PropertyKey::by_name("System.ApplicationName").filter(|_| list == StartList::Tasks),
            PropertyKey::by_name("System.Keywords").filter(|_| list == StartList::Tasks),
        );
        let mut all = Vec::new();
        each_in(list.folder()?.get(), |item| {
            let name = |kind| display_name(item, kind).and_then(|name| name.into_string().ok());
            let (Some(id), Some(name)) = (name(SIGDN_PARENTRELATIVEPARSING), name(SIGDN_NORMALDISPLAY)) else {
                return;
            };
            all.push(Startable {
                id,
                name,
                target: target.and_then(|key| text_of(item, key)),
                part: part.and_then(|key| text_of(item, key)),
                words: words.and_then(|key| text_of(item, key)),
            });
        })?;
        Ok(all)
    })
}

/// What `item` says for `key`, as text.
#[expect(
    clippy::disallowed_methods,
    reason = "text that is shown and searched, not the name of a file to open"
)]
fn text_of(item: &IShellItem, key: PropertyKey) -> Option<String> {
    let item: IShellItem2 = item.cast().ok()?;
    // SAFETY: a method of a live item, given a key that lives until the call returns.
    let value = unsafe { item.GetProperty(&raw const key.0) }.ok()?;
    let text = String::from_utf16_lossy(&BSTR::try_from(&value).ok()?);
    (!text.is_empty()).then_some(text)
}

/// The icon of the one that `list` knows by `id`, at most `size` pixels on each side.
///
/// # Errors
///
/// When it isn't there any more, or has no icon.
pub fn icon_of_startable(list: StartList, id: &str, size: u16) -> Result<Option<Pixels>, CallError> {
    Sta::run(|| {
        let item = list.folder()?.child(OsStr::new(id))?;
        Ok(item.picture(size, PictureKind::ICON_ONLY)?.pixels(u32::from(size)))
    })
}

/// Starts the one that `list` knows by `id`, as an administrator if `elevated`, and returns once it has started. Windows shows
/// no message of its own when it fails.
///
/// # Errors
///
/// When it isn't there any more, Windows can't start it, or `ERROR_CANCELLED` when an approval was declined.
pub fn start_startable(list: StartList, id: &str, elevated: bool) -> Result<(), CallError> {
    Sta::run(|| {
        let ids = IdList::of(list.folder()?.child(OsStr::new(id))?.get())?;
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_u32::<SHELLEXECUTEINFOW>(),
            // Its default action, finished before it returns.
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpIDList: ids.as_ptr().cast_mut().cast(),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        if elevated {
            info.lpVerb = w!("runas");
        }
        // SAFETY: `info` has its size set and points to a NUL-terminated literal or none, and to `ids`, a valid ID list that
        // the call only reads and that outlives it.
        unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_its_programs_with_icons() {
        // A server without File Explorer has no list, but no error either.
        let programs = startables(StartList::Programs).expect("a list of programs");
        let Some(first) = programs.first() else { return };
        assert!(programs.iter().all(|one| !one.id.is_empty() && !one.name.is_empty()));
        assert!(programs.iter().all(|one| one.part.is_none() && one.words.is_none()));
        let icon = icon_of_startable(StartList::Programs, &first.id, 32).expect("an icon");
        assert!(icon.is_some_and(|icon| icon.width > 0 && icon.width <= 32));
    }

    #[test]
    fn windows_lists_the_tasks_of_the_control_panel_with_words() {
        let tasks = startables(StartList::Tasks).expect("a list of tasks");
        assert!(tasks.len() > 20, "{}", tasks.len());
        assert!(tasks.iter().any(|task| task.part.is_some()));
        assert!(
            tasks
                .iter()
                .any(|task| task.words.as_ref().is_some_and(|words| words.contains(';')))
        );
    }

    #[test]
    fn one_that_is_gone_is_an_error() {
        assert!(start_startable(StartList::Programs, "Glint.No.Such.Program", false).is_err());
        assert!(icon_of_startable(StartList::Programs, "Glint.No.Such.Program", 32).is_err());
    }
}
