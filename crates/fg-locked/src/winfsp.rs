//! What is used of `WinFsp`'s interface for programs, by its headers `winfsp.h` and `fsctl.h` of version 2.2. The
//! library is loaded when it is needed, as GFiles runs without it.

use crate::Error;
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::Foundation::{HMODULE, NTSTATUS};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LoadLibraryExW};
use windows::core::{HSTRING, PCSTR, s};

/// A folder that `WinFsp` shows: its own, of which only the second field is touched, where programs keep something of theirs.
pub(crate) type System = c_void;

/// `FSP_FSCTL_VOLUME_PARAMS`.
#[repr(C)]
pub(crate) struct Volume {
    pub(crate) version: u16,
    pub(crate) sector_size: u16,
    pub(crate) sectors_per_unit: u16,
    pub(crate) longest_name: u16,
    pub(crate) created: u64,
    pub(crate) serial: u32,
    pub(crate) transact_timeout: u32,
    pub(crate) irp_timeout: u32,
    pub(crate) irp_capacity: u32,
    pub(crate) info_timeout: u32,
    pub(crate) flags: u32,
    pub(crate) prefix: [u16; 192],
    pub(crate) system_name: [u16; 16],
    pub(crate) more: [u64; 6],
}

/// The flags in [`Volume`]: names keep their case and are Unicode, what was read doesn't stay in memory once a file is
/// closed, and each open file has a context of its own.
pub(crate) const FLAGS: u32 = (1 << 1) | (1 << 2) | (1 << 14) | (1 << 16);

/// `FSP_FSCTL_VOLUME_INFO`.
#[repr(C)]
pub(crate) struct VolumeInfo {
    pub(crate) total: u64,
    pub(crate) free: u64,
    pub(crate) label_bytes: u16,
    pub(crate) label: [u16; 32],
}

/// `FSP_FSCTL_FILE_INFO`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct FileInfo {
    pub(crate) attributes: u32,
    pub(crate) reparse_tag: u32,
    pub(crate) allocated: u64,
    pub(crate) size: u64,
    pub(crate) created: u64,
    pub(crate) accessed: u64,
    pub(crate) written: u64,
    pub(crate) changed: u64,
    pub(crate) index: u64,
    pub(crate) links: u32,
    pub(crate) ea_size: u32,
}

/// `FSP_FSCTL_DIR_INFO` with room for the longest name.
#[repr(C)]
pub(crate) struct DirInfo {
    pub(crate) size: u16,
    pub(crate) info: FileInfo,
    pub(crate) padding: [u8; 24],
    pub(crate) name: [u16; 256],
}

/// How long [`DirInfo`] is before its name.
pub(crate) const DIR_INFO: usize = 104;

const _: () = assert!(size_of::<Volume>() == 504 && size_of::<VolumeInfo>() == 88 && size_of::<FileInfo>() == 72);
const _: () = assert!(std::mem::offset_of!(DirInfo, name) == DIR_INFO && std::mem::offset_of!(DirInfo, info) == 8);
const _: () = assert!(size_of::<Interface>() == 64 * size_of::<usize>());

/// The file or folder is to be deleted (`FspCleanupDelete`).
pub(crate) const DELETES: u32 = 1;

type Name = *const u16;
type Context = *mut c_void;

/// `FSP_FILE_SYSTEM_INTERFACE`: what `WinFsp` calls. What is null isn't there.
#[repr(C)]
pub(crate) struct Interface {
    pub(crate) volume_info: extern "C" fn(*mut System, *mut VolumeInfo) -> NTSTATUS,
    pub(crate) set_label: usize,
    pub(crate) security_by_name: extern "C" fn(*mut System, Name, *mut u32, *mut c_void, *mut usize) -> NTSTATUS,
    pub(crate) create:
        extern "C" fn(*mut System, Name, u32, u32, u32, *const c_void, u64, *mut Context, *mut FileInfo) -> NTSTATUS,
    pub(crate) open: extern "C" fn(*mut System, Name, u32, u32, *mut Context, *mut FileInfo) -> NTSTATUS,
    pub(crate) overwrite: extern "C" fn(*mut System, Context, u32, u8, u64, *mut FileInfo) -> NTSTATUS,
    pub(crate) cleanup: extern "C" fn(*mut System, Context, Name, u32),
    pub(crate) close: extern "C" fn(*mut System, Context),
    pub(crate) read: extern "C" fn(*mut System, Context, *mut u8, u64, u32, *mut u32) -> NTSTATUS,
    pub(crate) write:
        extern "C" fn(*mut System, Context, *const u8, u64, u32, u8, u8, *mut u32, *mut FileInfo) -> NTSTATUS,
    pub(crate) flush: extern "C" fn(*mut System, Context, *mut FileInfo) -> NTSTATUS,
    pub(crate) file_info: extern "C" fn(*mut System, Context, *mut FileInfo) -> NTSTATUS,
    pub(crate) set_basic_info: extern "C" fn(*mut System, Context, u32, u64, u64, u64, u64, *mut FileInfo) -> NTSTATUS,
    pub(crate) set_size: extern "C" fn(*mut System, Context, u64, u8, *mut FileInfo) -> NTSTATUS,
    pub(crate) can_delete: extern "C" fn(*mut System, Context, Name) -> NTSTATUS,
    pub(crate) rename: extern "C" fn(*mut System, Context, Name, Name, u8) -> NTSTATUS,
    pub(crate) security: extern "C" fn(*mut System, Context, *mut c_void, *mut usize) -> NTSTATUS,
    pub(crate) set_security: usize,
    pub(crate) read_directory: extern "C" fn(*mut System, Context, Name, Name, *mut c_void, u32, *mut u32) -> NTSTATUS,
    pub(crate) rest: [usize; 45],
}

/// The functions of the library.
pub(crate) struct Library {
    pub(crate) create: unsafe extern "C" fn(*const u16, *const Volume, *const Interface, *mut *mut System) -> NTSTATUS,
    pub(crate) delete: unsafe extern "C" fn(*mut System),
    pub(crate) set_mount_point: unsafe extern "C" fn(*mut System, *const u16) -> NTSTATUS,
    pub(crate) start: unsafe extern "C" fn(*mut System, u32) -> NTSTATUS,
    pub(crate) stop: unsafe extern "C" fn(*mut System),
    pub(crate) begin_list: unsafe extern "C" fn(*mut *mut c_void, u8, *mut NTSTATUS) -> u8,
    pub(crate) add_to_list: unsafe extern "C" fn(*mut *mut c_void, *mut DirInfo, *mut NTSTATUS) -> u8,
    pub(crate) end_list: unsafe extern "C" fn(*mut *mut c_void),
    pub(crate) read_list: unsafe extern "C" fn(*mut *mut c_void, *const u16, *mut c_void, u32, *mut u32),
    pub(crate) delete_list: unsafe extern "C" fn(*mut *mut c_void),
    pub(crate) status: unsafe extern "C" fn(u32) -> NTSTATUS,
}

/// The library, loaded once and never let go of.
///
/// # Errors
///
/// [`Error::NoWinFsp`] when it isn't installed, or is one without these functions.
pub(crate) fn library() -> Result<&'static Library, Error> {
    static LOADED: OnceLock<Library> = OnceLock::new();
    if let Some(library) = LOADED.get() {
        return Ok(library);
    }
    let path = fg_remote::winfsp::library().ok_or(Error::NoWinFsp)?;
    let path = HSTRING::from(path.as_os_str());
    let from = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    // SAFETY: the text is a whole path and ends with a zero. Its setup, which needs an administrator, put it there.
    let module = unsafe { LoadLibraryExW(&path, None, from) }.map_err(|_| Error::NoWinFsp)?;
    let loaded = load(module).ok_or(Error::NoWinFsp)?;
    Ok(LOADED.get_or_init(|| loaded))
}

/// The functions in `module`. None when one is missing.
fn load(module: HMODULE) -> Option<Library> {
    /// The function called `name`, as the type that is asked for.
    ///
    /// # Safety
    ///
    /// `T` is that function's type.
    unsafe fn find<T>(module: HMODULE, name: PCSTR) -> Option<T> {
        const { assert!(size_of::<T>() == size_of::<usize>()) };
        // SAFETY: the module stays loaded and the name ends with a zero. A function's address is as big as a `T`,
        // which the caller says it is.
        unsafe { GetProcAddress(module, name).map(|found| std::mem::transmute_copy(&found)) }
    }
    // SAFETY: the types are those of `winfsp.h`.
    unsafe {
        Some(Library {
            create: find(module, s!("FspFileSystemCreate"))?,
            delete: find(module, s!("FspFileSystemDelete"))?,
            set_mount_point: find(module, s!("FspFileSystemSetMountPoint"))?,
            start: find(module, s!("FspFileSystemStartDispatcher"))?,
            stop: find(module, s!("FspFileSystemStopDispatcher"))?,
            begin_list: find(module, s!("FspFileSystemAcquireDirectoryBuffer"))?,
            add_to_list: find(module, s!("FspFileSystemFillDirectoryBuffer"))?,
            end_list: find(module, s!("FspFileSystemReleaseDirectoryBuffer"))?,
            read_list: find(module, s!("FspFileSystemReadDirectoryBuffer"))?,
            delete_list: find(module, s!("FspFileSystemDeleteDirectoryBuffer"))?,
            status: find(module, s!("FspNtStatusFromWin32"))?,
        })
    }
}
