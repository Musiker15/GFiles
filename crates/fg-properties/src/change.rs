//! Changing what the general page shows: attributes, compression, and the mark of a download. Each reads what is there
//! right before it writes and leaves the rest as it is, and none of them makes a file.

use crate::overview::COMPRESSED;
use glint_model::entries::attr;
use glint_win::files::streams;
use glint_win::files::{attributes, set_attributes};
use glint_win::text::exact_path;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    COMPRESSION_FORMAT, COMPRESSION_FORMAT_DEFAULT, COMPRESSION_FORMAT_NONE, FILE_FLAG_BACKUP_SEMANTICS,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::FSCTL_SET_COMPRESSION;

/// Attributes to be set (`Some(true)`), taken away (`Some(false)`) or left as they are (`None`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// Whether the item can't be written to.
    pub read_only: Option<bool>,
    /// Whether it is hidden.
    pub hidden: Option<bool>,
    /// Whether its drive keeps it compressed. What a folder has holds for what comes into it later.
    pub compressed: Option<bool>,
}

/// Changes the attributes of the file or folder at `path`: those `flags` names, and no other.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't change it. What was changed until then stays.
pub fn set_flags(path: &Path, flags: Flags) -> io::Result<()> {
    if let Some(compressed) = flags.compressed
        && (attributes(path)? & COMPRESSED != 0) != compressed
    {
        writable(path, || compress(path, compressed))?;
    }
    let found = attributes(path)?;
    let wanted = with(with(found, attr::READONLY, flags.read_only), attr::HIDDEN, flags.hidden);
    if wanted == found {
        return Ok(());
    }
    set_attributes(path, wanted)
}

/// `attributes` with `bit` as `on` says.
fn with(attributes: u32, bit: u32, on: Option<bool>) -> u32 {
    match on {
        Some(true) => attributes | bit,
        Some(false) => attributes & !bit,
        None => attributes,
    }
}

/// Runs `act` on the file at `path` without its write protection, which it has again afterwards whatever came of it.
///
/// # Errors
///
/// That of `act`, or when the protection can't be taken away or given back.
fn writable(path: &Path, act: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    let found = attributes(path)?;
    if found & attr::READONLY == 0 || found & attr::DIRECTORY != 0 {
        return act();
    }
    set_attributes(path, found & !attr::READONLY)?;
    let acted = act();
    // `act` may have changed others.
    let given_back = attributes(path).and_then(|now| set_attributes(path, now | attr::READONLY));
    acted.and(given_back)
}

/// Has the drive keep the item at `path` compressed, or not.
///
/// # Errors
///
/// When it can't be opened to be written to, or its drive can't do it.
fn compress(path: &Path, on: bool) -> io::Result<()> {
    let item = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(exact_path(path))?;
    let format = if on {
        COMPRESSION_FORMAT_DEFAULT
    } else {
        COMPRESSION_FORMAT_NONE
    };
    let mut written = 0u32;
    // SAFETY: the handle is open until the end of this function, `format` is a local passed with its size, and
    // `written` a local the call writes. The call is over when it returns, as the handle isn't an overlapped one.
    unsafe {
        DeviceIoControl(
            HANDLE(item.as_raw_handle()),
            FSCTL_SET_COMPRESSION,
            Some((&raw const format).cast()),
            u32::try_from(size_of::<COMPRESSION_FORMAT>()).unwrap_or(0),
            None,
            0,
            Some(&raw mut written),
            None,
        )
    }?;
    Ok(())
}

/// Takes from the file at `path` the mark that it came from the internet. Its other streams stay.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't take it away. A file without the mark is left as it is.
pub fn unblock(path: &Path) -> io::Result<()> {
    const MARK: &str = "Zone.Identifier";
    let marked = streams(path)?
        .iter()
        .any(|stream| stream.name.eq_ignore_ascii_case(format!(":{MARK}:$DATA")));
    if !marked {
        return Ok(());
    }
    let mut mark = exact_path(path).into_owned().into_os_string();
    mark.push(":");
    mark.push(MARK);
    writable(path, || std::fs::remove_file(PathBuf::from(mark)))
}
