//! `WinFsp`, the driver by which Windows shows a program's files as a drive. It is under the GPLv3 with an exception for
//! free software, which GFiles is; what that asks for is in [`NOTICE`] and [`PAGE`], and both are shown wherever GFiles
//! offers it.

use crate::Error;
use glint_core::host::ipc::Channel;
use glint_core::tools::{Progress, fetch};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};
use windows_registry::LOCAL_MACHINE;

/// Whose it is, in the words its licence asks for.
pub const NOTICE: &str = "WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos";
/// Where it is from.
pub const PAGE: &str = "https://github.com/winfsp/winfsp";
/// The release that is installed.
pub const VERSION: &str = "2.2.26323";
const URL: &str = "https://github.com/winfsp/winfsp/releases/download/v2.2/winfsp-2.2.26323.msi";
const SHA256: &str = "36ce01f9eedbbe6842b7fb4bedc79d7d4f71983e8aceb6877b46a07b331c7e19";

/// Its library for programs of this one's kind. Its setup brings one for each.
const LIBRARY: &str = if cfg!(target_arch = "aarch64") {
    "winfsp-a64.dll"
} else {
    "winfsp-x64.dll"
};

/// Whether it is on this PC.
#[must_use]
pub fn is_installed() -> bool {
    library().is_some()
}

/// Its library for programs, where its setup put it. None when it isn't on this PC.
#[must_use]
pub fn library() -> Option<PathBuf> {
    // Its setup is one for 32 bits.
    [r"SOFTWARE\WOW6432Node\WinFsp", r"SOFTWARE\WinFsp"]
        .iter()
        .find_map(|key| {
            let folder = LOCAL_MACHINE
                .open(key)
                .and_then(|key| key.get_string("InstallDir"))
                .ok()?;
            let library = Path::new(&folder).join("bin").join(LIBRARY);
            library.exists().then_some(library)
        })
}

/// The folder with Windows' own programs, by Windows itself: a variable of this process could say another.
///
/// # Errors
///
/// When Windows doesn't say.
fn system_folder() -> io::Result<PathBuf> {
    let mut folder = [0; 260];
    // SAFETY: the call writes no more than the buffer it is given holds, and says how much that was.
    let length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    match folder.get(..length) {
        Some(folder) if length > 0 => Ok(OsString::from_wide(folder).into()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Downloads it, checks it and has Windows install it, which asks for an administrator. Waits until that is done.
///
/// # Errors
///
/// When it can't be downloaded, isn't what it should be, or the setup fails or is declined.
pub async fn install(stop: &AtomicBool, progress: &Channel<Progress>) -> Result<(), Error> {
    let setup = fetch(URL, SHA256, "winfsp", "WinFsp", stop, progress).await?;
    let named = setup.with_extension("msi");
    let moved = fs::rename(&setup, &named);
    let done = glint_core::host::async_runtime::spawn_blocking(move || {
        let done = moved.map_err(Error::Io).and_then(|()| run(&named));
        let _ = fs::remove_file(&named);
        let _ = fs::remove_file(&setup);
        done
    });
    done.await.map_err(|error| Error::Io(io::Error::other(error)))?
}

/// Has Windows install the setup at `path`.
///
/// # Errors
///
/// As [`install`].
fn run(path: &Path) -> Result<(), Error> {
    // It is checked once more while nobody else can write to it: what runs with an administrator's rights is what was
    // checked.
    const FILE_SHARE_READ: u32 = 1;
    let mut held: File = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path)?;
    let mut setup = Vec::new();
    held.read_to_end(&mut setup)?;
    let digest: String = Sha256::digest(&setup)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .concat();
    if digest != SHA256 {
        return Err(Error::Tool(glint_core::tools::Error::WrongChecksum("WinFsp")));
    }
    let program = HSTRING::from(system_folder()?.join("msiexec.exe").as_os_str());
    let mut given = OsString::from("/i \"");
    given.push(path);
    given.push("\" /passive /norestart");
    let given = HSTRING::from(given.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or_default(),
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(given.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to texts that outlive the call.
    unsafe { ShellExecuteExW(&raw mut info) }.map_err(|error| Error::Io(error.into()))?;
    if info.hProcess.is_invalid() {
        return Err(Error::Io(io::ErrorKind::NotFound.into()));
    }
    // SAFETY: the process handle the call gave, which nothing else closes.
    let process = unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) };
    let mut code = 0;
    // SAFETY: the handle is open until `process` goes, and `code` outlives the call.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        GetExitCodeProcess(info.hProcess, &raw mut code).map_err(|error| Error::Io(error.into()))?;
    }
    drop(process);
    drop(held);
    // 3010: done, and a restart would finish it. The driver runs without one.
    match i32::try_from(code) {
        Ok(0 | 3010) => Ok(()),
        Ok(code) => Err(Error::Io(io::Error::from_raw_os_error(code))),
        Err(_) => Err(Error::Io(io::ErrorKind::Other.into())),
    }
}
