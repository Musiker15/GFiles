//! Shortcuts, `.lnk` and `.url`: where they lead, and how to change that without losing what else is in them.
//!
//! What a shortcut leads to is never looked for: it may be on a computer that is off.

use glint_model::entries::attr;
use glint_win::com::Sta;
use glint_win::text::wide;
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    CLSID_InternetShortcut, IShellLinkDataList, IShellLinkW, IUniformResourceLocatorW, SHGetNameFromIDList,
    SIGDN_NORMALDISPLAY, SLDF_HAS_DARWINID, SLDF_RUNAS_USER, SLGP_RAWPATH, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SHOW_WINDOW_CMD, SW_MINIMIZE, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL,
};
use windows::core::{HSTRING, Interface as _, PCWSTR, PWSTR};

/// The most characters a shortcut keeps of a text (`INFOTIPSIZE` is less, a path in it may be this long).
const LONG: usize = 32 * 1024;

/// What a shortcut opens with a window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Show {
    /// As the app wants it.
    #[default]
    Normal,
    /// In the taskbar alone.
    Minimized,
    /// Over the whole screen.
    Maximized,
}

impl Show {
    /// All of them, in the order they are listed.
    pub const ALL: [Self; 3] = [Self::Normal, Self::Minimized, Self::Maximized];

    fn from_command(command: SHOW_WINDOW_CMD) -> Self {
        match command {
            SW_SHOWMAXIMIZED => Self::Maximized,
            SW_SHOWMINIMIZED | SW_MINIMIZE | SW_SHOWMINNOACTIVE => Self::Minimized,
            _ => Self::Normal,
        }
    }

    fn command(self) -> SHOW_WINDOW_CMD {
        match self {
            Self::Normal => SW_SHOWNORMAL,
            Self::Minimized => SW_SHOWMINNOACTIVE,
            Self::Maximized => SW_SHOWMAXIMIZED,
        }
    }
}

/// What is in a shortcut, `.lnk`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Link {
    /// Where it leads, as it is written there, such as `%WINDIR%\notepad.exe`. The name of what has no path.
    pub target: String,
    /// What the target is started with.
    pub arguments: String,
    /// The folder it is started in.
    pub folder: String,
    /// Its window.
    pub show: Show,
    /// Whether it is started as administrator.
    pub as_admin: bool,
    /// Whether it led to a folder when it was made: that is noted in it.
    pub to_folder: bool,
    /// Whether the target can't be another one: an app from the Store, or what an installer keeps track of.
    pub target_fixed: bool,
}

impl Link {
    /// Whether the target is a program, which alone can be started as administrator.
    #[must_use]
    pub fn leads_to_program(&self) -> bool {
        let extension = Path::new(self.target.trim_matches('"')).extension();
        extension.is_some_and(|extension| {
            ["exe", "com", "bat", "cmd", "msc"]
                .iter()
                .any(|program| extension.eq_ignore_ascii_case(program))
        })
    }
}

/// The path that `target`, written in a shortcut, is for this user: with its variables read.
#[must_use]
pub fn target_path(target: &str) -> PathBuf {
    let written = wide(target.trim().trim_matches('"'));
    let mut room = vec![0; LONG];
    // SAFETY: `written` ends in a zero and lives until the call returns, which writes into a local of that length.
    let units = unsafe { ExpandEnvironmentStringsW(PCWSTR(written.as_ptr()), Some(&mut room)) };
    // With the zero at its end.
    let end = usize::try_from(units).unwrap_or(0).saturating_sub(1);
    glint_win::text::from_wide(room.get(..end).unwrap_or_default()).into()
}

/// Reads the shortcut at `path`.
///
/// # Errors
///
/// When it can't be read as one.
pub fn read_link(path: &Path) -> io::Result<Link> {
    let link = load(path)?;
    // SAFETY: methods of a live object, which write into locals, each given with its length.
    unsafe {
        let flags = link.cast::<IShellLinkDataList>()?.GetFlags()?;
        let found = target(&link)?;
        Ok(Link {
            target: found.name,
            to_folder: found.folder,
            arguments: text(|room| link.GetArguments(room))?,
            folder: text(|room| link.GetWorkingDirectory(room))?,
            show: Show::from_command(link.GetShowCmd()?),
            as_admin: flags & SLDF_RUNAS_USER.0.cast_unsigned() != 0,
            target_fixed: found.pathless || flags & SLDF_HAS_DARWINID.0.cast_unsigned() != 0,
        })
    }
}

/// Writes to the shortcut at `path` what is another in `after` than in `before`. All else in it stays.
///
/// # Errors
///
/// When it can't be read or written, or Windows refuses a value.
pub fn write_link(path: &Path, before: &Link, after: &Link) -> io::Result<()> {
    let link = load(path)?;
    // SAFETY: methods of a live object, given texts that end in a zero and live until the call returns.
    unsafe {
        if after.target != before.target && !before.target_fixed {
            link.SetPath(&HSTRING::from(after.target.trim()))?;
        }
        if after.arguments != before.arguments {
            link.SetArguments(&HSTRING::from(&after.arguments))?;
        }
        if after.folder != before.folder {
            link.SetWorkingDirectory(&HSTRING::from(after.folder.trim()))?;
        }
        if after.show != before.show {
            link.SetShowCmd(after.show.command())?;
        }
        if after.as_admin != before.as_admin {
            let list = link.cast::<IShellLinkDataList>()?;
            let bit = SLDF_RUNAS_USER.0.cast_unsigned();
            let flags = list.GetFlags()?;
            list.SetFlags(if after.as_admin { flags | bit } else { flags & !bit })?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(path), true)?;
    }
    Ok(())
}

/// The address in the web link at `path`.
///
/// # Errors
///
/// When it can't be read as one.
pub fn read_web_link(path: &Path) -> io::Result<String> {
    in_sta(|| {
        let link = load_web(path)?;
        // SAFETY: a method of a live object. The text it gives is freed once, after it was read.
        Ok(unsafe { taken(link.GetURL()?) })
    })
}

/// Has the web link at `path` lead to `address`. All else in it stays.
///
/// # Errors
///
/// When it can't be read or written, or `address` is none it may lead to ([`web_address`]).
pub fn write_web_link(path: &Path, address: &str) -> io::Result<()> {
    in_sta(|| {
        let link = load_web(path)?;
        // SAFETY: as in `read_web_link`.
        let before = unsafe { link.GetURL().map(|address| taken(address)) }.unwrap_or_default();
        let address = web_address(address, &before).ok_or(io::ErrorKind::InvalidInput)?;
        // SAFETY: methods of a live object, given texts that end in a zero and live until the call returns.
        unsafe {
            link.SetURL(&HSTRING::from(address), 0)?;
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    })
}

/// Runs `work` on a thread of its own in a single-threaded apartment, which the class of web links wants. The threads
/// work is done on in the background may be in the other one already.
///
/// # Errors
///
/// When the thread can't be made, or `work` fails.
fn in_sta<T: Send>(work: impl FnOnce() -> io::Result<T> + Send) -> io::Result<T> {
    std::thread::scope(|threads| {
        let working = std::thread::Builder::new()
            .name("web link".into())
            .spawn_scoped(threads, || {
                let _apartment = Sta::enter().map_err(io::Error::other)?;
                work()
            })?;
        working
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("reading the web link panicked")))
    })
}

/// `typed` as the address of a web link that led to `before`: one of the web, or of the kind it was. None for what runs
/// a script or opens a file.
#[must_use]
pub fn web_address<'a>(typed: &'a str, before: &str) -> Option<&'a str> {
    let typed = typed.trim();
    let (scheme, rest) = typed.split_once(':')?;
    let web = ["http", "https"].iter().any(|web| scheme.eq_ignore_ascii_case(web));
    let was = before
        .split_once(':')
        .is_some_and(|(before, _)| scheme.eq_ignore_ascii_case(before));
    let one = !typed.chars().any(char::is_control);
    let full = if web {
        rest.strip_prefix("//").is_some_and(|host| !host.is_empty())
    } else {
        was && !rest.is_empty()
    };
    (one && full).then_some(typed)
}

/// # Errors
///
/// When the file can't be read as a shortcut.
fn load(path: &Path) -> io::Result<IShellLinkW> {
    glint_win::com::mta();
    // SAFETY: makes an object of a class that has this interface, and has it read a path that ends in a zero.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(path), STGM_READ)?;
        Ok(link)
    }
}

/// Reads the web link at `path`, in the thread's [`Sta`]: its class can't be used from another apartment.
///
/// # Errors
///
/// When the file can't be read as one.
fn load_web(path: &Path) -> io::Result<IUniformResourceLocatorW> {
    // SAFETY: as in `load`.
    unsafe {
        let link: IUniformResourceLocatorW = CoCreateInstance(&CLSID_InternetShortcut, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(path), STGM_READ)?;
        Ok(link)
    }
}

/// Where a shortcut leads.
struct Target {
    name: String,
    /// Whether it was a folder when the shortcut was made.
    folder: bool,
    /// Whether it has no path, and `name` is only its name.
    pathless: bool,
}

/// Where `link` leads.
///
/// # Errors
///
/// When Windows can't say.
fn target(link: &IShellLinkW) -> io::Result<Target> {
    let mut found = WIN32_FIND_DATAW::default();
    // SAFETY: writes into locals, the text given with its length. It gives the path as it is stored and looks for
    // nothing.
    let path = text(|room| unsafe { link.GetPath(room, &raw mut found, SLGP_RAWPATH.0.cast_unsigned()) })?;
    if !path.is_empty() {
        return Ok(Target {
            name: path,
            folder: found.dwFileAttributes & attr::DIRECTORY != 0,
            pathless: false,
        });
    }
    // SAFETY: the list is the caller's to free, once, after its name was read, and so is the name.
    unsafe {
        let list = link.GetIDList()?;
        if list.is_null() {
            return Ok(Target {
                name: String::new(),
                folder: false,
                pathless: false,
            });
        }
        let name = SHGetNameFromIDList(list, SIGDN_NORMALDISPLAY).map(|name| taken(name));
        CoTaskMemFree(Some(list.cast()));
        Ok(Target {
            name: name.unwrap_or_default(),
            folder: false,
            pathless: true,
        })
    }
}

/// The text `read` writes.
///
/// # Errors
///
/// When it fails.
fn text(read: impl FnOnce(&mut [u16]) -> windows::core::Result<()>) -> io::Result<String> {
    let mut room = vec![0; LONG];
    read(&mut room)?;
    let end = room.iter().position(|unit| *unit == 0).unwrap_or(0);
    Ok(display(room.get(..end).unwrap_or_default()))
}

/// The text at `given`, which is freed.
///
/// # Safety
///
/// `given` is null or ends in a zero, was given by a call that leaves it to the caller, and isn't used again.
unsafe fn taken(given: PWSTR) -> String {
    if given.is_null() {
        return String::new();
    }
    // SAFETY: it isn't null and ends in a zero, as the caller says.
    let read = display(unsafe { given.as_wide() });
    // SAFETY: it is the caller's to free, and this is the one time.
    unsafe { CoTaskMemFree(Some(given.as_ptr().cast())) };
    read
}

fn display(units: &[u16]) -> String {
    glint_win::text::from_wide(units).display().to_string()
}
