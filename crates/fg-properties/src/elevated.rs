//! What takes an administrator: this app is started once more as one then, for that alone.
//!
//! Here is how that is done, and giving an item to another owner, which mostly takes one. That second start is told which file it is by its number, too: whatever is at the path by then, no other one changes.

use crate::accounts::Sid;
use crate::com::{in_sta, os_error};
use crate::rights::{open, own, set_owner};
use glint_win::network::mapped_share;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_GEN_FAILURE, ERROR_INVALID_OWNER, ERROR_INVALID_PARAMETER, ERROR_NOT_ALL_ASSIGNED,
    ERROR_PRIVILEGE_NOT_HELD, GetLastError, HANDLE, HWND, WIN32_ERROR,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_RESTORE_NAME, SE_TAKE_OWNERSHIP_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ID_INFO, FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FileIdInfo, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, WRITE_OWNER,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_NO_CONSOLE, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

/// What a start that only sets an owner begins with.
pub(crate) const SET_OWNER: &str = "--set-owner";

/// Gives the item at `path` to `owner`. Where only an administrator may, Windows asks for one over the window
/// `owner_window`, and this waits for the answer. To be called on a thread that may wait.
///
/// # Errors
///
/// When Windows won't, with `ERROR_CANCELLED` when the user says no.
pub fn change_owner(owner_window: isize, path: &Path, owner: &Sid) -> io::Result<()> {
    match set_owner(path, owner) {
        Err(error) if needs_administrator(&error) => own_elevated(owner_window, path, owner),
        done => done,
    }
}

/// Whether an administrator may do what failed with `error`.
pub(crate) fn needs_administrator(error: &io::Error) -> bool {
    [ERROR_ACCESS_DENIED, ERROR_INVALID_OWNER, ERROR_PRIVILEGE_NOT_HELD]
        .iter()
        .any(|code| error.raw_os_error() == Some(code.0.cast_signed()))
}

/// Has this app, started as an administrator, give the item at `path` to `owner`.
///
/// # Errors
///
/// As [`change_owner`].
fn own_elevated(owner_window: isize, path: &Path, owner: &Sid) -> io::Result<()> {
    // The administrator hasn't got the drives this user mapped, or made of a folder.
    let path = &real_path(path).unwrap_or_else(|| on_its_share(path, mapped_share));
    let item = item_number(path)?;
    let args = [
        SET_OWNER.as_ref(),
        owner.as_str().as_ref(),
        item.as_ref(),
        path.as_os_str(),
    ];
    as_administrator(owner_window, &args)
}

/// Starts this app with `args` as an administrator, and waits until it is done. Windows asks over the window
/// `owner_window`.
///
/// # Errors
///
/// When it can't be started, with `ERROR_CANCELLED` when the user won't have it, or what it ended with.
pub(crate) fn as_administrator(owner_window: isize, args: &[&OsStr]) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let code = in_sta(|| run_elevated(owner_window, &exe, args))?;
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code.cast_signed()))
    }
}

/// The path that Windows has for the item at `path`, whatever drives and links lead there.
fn real_path(path: &Path) -> Option<PathBuf> {
    let file = open(path, FILE_READ_ATTRIBUTES).ok()?;
    let mut units = vec![0u16; 32_768];
    // SAFETY: the file is open through the call, which writes no more than the buffer holds.
    let length = unsafe { GetFinalPathNameByHandleW(HANDLE(file.as_raw_handle()), &mut units, FILE_NAME_NORMALIZED) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(OsString::from_wide(units.get(..length)?).into())
}

/// `path` by the name of the share that its drive is mapped to, by `share_of`, or as it is.
pub(crate) fn on_its_share(path: &Path, share_of: impl Fn(char) -> Option<OsString>) -> PathBuf {
    let mut parts = path.components();
    let share = match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => share_of(char::from(letter)),
            _ => None,
        },
        _ => None,
    };
    let Some(share) = share else { return path.to_path_buf() };
    let mut whole = PathBuf::from(share);
    whole.extend(parts.filter(|part| !matches!(part, Component::RootDir)));
    whole
}

/// Runs `exe` with `args` as an administrator, and gives its exit code.
///
/// # Errors
///
/// When it can't be started, with `ERROR_CANCELLED` when the user won't have it.
fn run_elevated(owner_window: isize, exe: &Path, args: &[&OsStr]) -> io::Result<u32> {
    let exe = HSTRING::from(exe.as_os_str());
    let args = command_line(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_NO_CONSOLE,
        hwnd: HWND(std::ptr::with_exposed_provenance_mut(owner_window.cast_unsigned())),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the texts end in a zero and outlive the call.
    unsafe { ShellExecuteExW(&raw mut info) }.map_err(os_error)?;
    if info.hProcess.is_invalid() {
        return Err(failure(ERROR_GEN_FAILURE));
    }
    // SAFETY: `SEE_MASK_NOCLOSEPROCESS` leaves it to the caller, and nothing else owns it.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    let handle = HANDLE(process.as_raw_handle());
    let mut code = 0;
    // SAFETY: the process stays open through both calls, and the code goes to a local.
    unsafe {
        WaitForSingleObject(handle, INFINITE);
        GetExitCodeProcess(handle, &raw mut code).map_err(os_error)?;
    }
    Ok(code)
}

/// Sets an owner, if that is what this app was started for with `args`, which are without its own name. Gives the code
/// to end with then: 0, or that of Windows' error. None for any other start.
pub fn owner_worker(args: impl IntoIterator<Item = OsString>) -> Option<i32> {
    let mut args = args.into_iter();
    if args.next()? != SET_OWNER {
        return None;
    }
    // One more than there may be is enough to know.
    let args: Vec<OsString> = args.take(4).collect();
    let set = match args.as_slice() {
        [owner, item, path] => own_as_told(owner, item, Path::new(path)),
        _ => Err(failure(ERROR_INVALID_PARAMETER)),
    };
    Some(code_of(set))
}

/// The code that a start for one thing alone ends with, by what came of it: 0, or that of Windows' error.
pub(crate) fn code_of(done: io::Result<()>) -> i32 {
    let unknown = ERROR_GEN_FAILURE.0.cast_signed();
    match done {
        Ok(()) => 0,
        Err(error) => error.raw_os_error().filter(|code| *code != 0).unwrap_or(unknown),
    }
}

/// Gives the item at `path` to `owner`, if it is the one with the number `item`.
///
/// # Errors
///
/// `ERROR_INVALID_PARAMETER` when it is another one, or something isn't what it is to be; or when Windows won't.
fn own_as_told(owner: &OsStr, item: &OsStr, path: &Path) -> io::Result<()> {
    let owner = owner.to_str().and_then(Sid::parse);
    let owner = owner.ok_or_else(|| failure(ERROR_INVALID_PARAMETER))?;
    if !path.is_absolute() {
        return Err(failure(ERROR_INVALID_PARAMETER));
    }
    for right in [SE_TAKE_OWNERSHIP_NAME, SE_RESTORE_NAME] {
        // Who hasn't got one may still do it: Windows says so below if not.
        enable(right).ok();
    }
    let file = open(path, WRITE_OWNER)?;
    if item != number_of(&file)?.as_str() {
        return Err(failure(ERROR_INVALID_PARAMETER));
    }
    own(&file, &owner)
}

/// The number by which Windows knows the item at `path`, whatever it is called: that of its drive, and its own there.
///
/// # Errors
///
/// When there is no such item, or its drive has no numbers.
pub fn item_number(path: &Path) -> io::Result<String> {
    number_of(&open(path, FILE_READ_ATTRIBUTES)?)
}

/// The number of the open `file`: that of its drive, and its own there.
///
/// # Errors
///
/// When the drive has none.
fn number_of(file: &File) -> io::Result<String> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the file is open through the call, which writes to a local of the size it is told.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&raw mut info).cast(),
            u32::try_from(size_of::<FILE_ID_INFO>()).unwrap_or(0),
        )
    }
    .map_err(os_error)?;
    let id = u128::from_le_bytes(info.FileId.Identifier);
    Ok(format!("{:016x}:{id:032x}", info.VolumeSerialNumber))
}

/// Turns the privilege `name` on, for this process.
///
/// # Errors
///
/// When this user hasn't got it.
fn enable(name: PCWSTR) -> io::Result<()> {
    let mut token = HANDLE::default();
    // SAFETY: the handle goes to a local.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &raw mut token,
        )
    }
    .map_err(os_error)?;
    // SAFETY: it was opened just now, and nothing else owns it.
    let token = unsafe { OwnedHandle::from_raw_handle(token.0) };
    let mut privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        ..Default::default()
    };
    privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    // SAFETY: `name` is one of Windows' own, and the number goes to a local.
    unsafe { LookupPrivilegeValueW(PCWSTR::null(), name, &raw mut privileges.Privileges[0].Luid) }.map_err(os_error)?;
    // SAFETY: the token is open, and `privileges` holds the one it counts.
    unsafe {
        AdjustTokenPrivileges(
            HANDLE(token.as_raw_handle()),
            false,
            Some(&raw const privileges),
            0,
            None,
            None,
        )
    }
    .map_err(os_error)?;
    // It succeeds where the user hasn't got the privilege, and only says so here.
    // SAFETY: it reads this thread's last error, which nothing has changed since.
    match unsafe { GetLastError() } {
        ERROR_NOT_ALL_ASSIGNED => Err(failure(ERROR_NOT_ALL_ASSIGNED)),
        _ => Ok(()),
    }
}

/// `args` as one line ending in a zero, which `CommandLineToArgvW` takes apart into the same again.
#[must_use]
pub fn command_line(args: &[&OsStr]) -> Vec<u16> {
    const QUOTE: u16 = 0x22;
    const BACKSLASH: u16 = 0x5C;
    let mut line = Vec::new();
    for arg in args {
        if !line.is_empty() {
            line.push(0x20);
        }
        line.push(QUOTE);
        let mut slashes = 0;
        for unit in arg.encode_wide() {
            if unit == QUOTE {
                // Each before it counts as a half, and one more is for the mark itself.
                line.extend(std::iter::repeat_n(BACKSLASH, slashes + 1));
            }
            slashes = if unit == BACKSLASH { slashes + 1 } else { 0 };
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, slashes));
        line.push(QUOTE);
    }
    line.push(0);
    line
}

pub(crate) fn failure(code: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(code.0.cast_signed())
}
