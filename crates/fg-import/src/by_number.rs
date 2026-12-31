//! A file by the number NTFS gave it, which it keeps when it is moved or renamed on its drive.

use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_ID_DESCRIPTOR,
    FILE_ID_DESCRIPTOR_0, FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileIdType, GetFileInformationByHandle, GetFinalPathNameByHandleW, OpenFileById,
};

/// Where the file with the number `id` is on the drive with this `root`.
#[must_use]
pub fn path_of(root: &Path, id: u64) -> Option<PathBuf> {
    let volume = std::fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(root)
        .ok()?;
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: u32::try_from(size_of::<FILE_ID_DESCRIPTOR>()).ok()?,
        Type: FileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            FileId: id.cast_signed(),
        },
    };
    // SAFETY: `volume` is open through the call, `descriptor` is a local with its size set, and no security attributes
    // are passed.
    let file = unsafe {
        OpenFileById(
            HANDLE(volume.as_raw_handle()),
            &raw const descriptor,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL,
        )
    }
    .ok()?;
    // SAFETY: `OpenFileById` just opened this handle, which nothing else owns or closes.
    let file = unsafe { std::fs::File::from_raw_handle(file.0) };
    final_path(&file)
}

/// The path of an open `file`, without the `\\?\` Windows puts in front.
fn final_path(file: &std::fs::File) -> Option<PathBuf> {
    // The longest path Windows has.
    let mut units = vec![0; 32_768];
    // SAFETY: `file` is open through the call, and the buffer is passed with its length.
    let len = unsafe { GetFinalPathNameByHandleW(HANDLE(file.as_raw_handle()), &mut units, FILE_NAME_NORMALIZED) };
    let path = units
        .get(..usize::try_from(len).ok()?)
        .filter(|path| !path.is_empty())?;
    let plain: Vec<u16> = r"\\?\".encode_utf16().collect();
    let path = path.strip_prefix(plain.as_slice()).unwrap_or(path);
    Some(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(path).into())
}

/// The number of the file at `path`. The file isn't opened to be read, so one kept online only isn't downloaded.
#[must_use]
pub fn number_of(path: &Path) -> Option<u64> {
    identity_of(path).map(|identity| identity.number)
}

/// A file among those of all drives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The serial number of its drive. A path can lead to another drive than the one it starts with.
    pub volume: u32,
    /// The number it has there.
    pub number: u64,
}

/// Which file is at `path`, read as [`number_of`] does.
#[must_use]
pub fn identity_of(path: &Path) -> Option<Identity> {
    let file = std::fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL).0)
        .open(path)
        .ok()?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is open through the call, and `about` is a local it writes.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut about) }.ok()?;
    Some(Identity {
        volume: about.dwVolumeSerialNumber,
        number: (u64::from(about.nFileIndexHigh) << 32) | u64::from(about.nFileIndexLow),
    })
}
