//! What is in folders: how many files and folders, and how big they are together.

use glint_model::entries::attr;
use glint_win::text::{exact_path, from_wide};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FileFullDirectoryInfo,
    GetFileInformationByHandleEx,
};

/// How often the count says how far it is.
const EVERY: Duration = Duration::from_millis(100);

/// `IO_REPARSE_TAG_MOUNT_POINT` and `IO_REPARSE_TAG_SYMLINK`: what leads to a place that is counted there, or that
/// goes round in circles.
const LEADS_AWAY: [u32; 2] = [0xA000_0003, 0xA000_000C];

/// The numbers a listing is read into at once.
const BLOCK: usize = 8 * 1024;

/// What was counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// How many files.
    pub files: u64,
    /// How many folders. Of several items those among them count too, a single folder doesn't count itself.
    pub folders: u64,
    /// The files' bytes.
    pub size: u64,
    /// The bytes they take on the drive.
    pub on_disk: u64,
    /// How many folders couldn't be read, or not to their end.
    pub unread: u64,
}

/// Counts the files at `paths` and everything in the folders there. Links to other places aren't followed, except one
/// that is itself in `paths`. What is in a folder of `paths` and in `paths` itself counts once. `progress` hears of it now and then. `None` once `stop` is set.
pub fn count(paths: &[PathBuf], stop: &AtomicBool, progress: &dyn Fn(Totals)) -> Option<Totals> {
    let mut totals = Totals::default();
    let mut waiting = Vec::new();
    let mut asked = HashSet::with_capacity(paths.len());
    asked.extend(paths.iter().map(PathBuf::as_path));
    let apart = |path: &&PathBuf| !path.ancestors().skip(1).any(|above| asked.contains(above));
    for path in paths.iter().filter(apart) {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match std::fs::symlink_metadata(exact_path(path)) {
            Ok(found) if found.file_attributes() & attr::DIRECTORY != 0 => {
                totals.folders += u64::from(paths.len() > 1);
                waiting.push(path.clone());
            }
            Ok(found) => {
                totals.files += 1;
                totals.size += found.file_size();
                totals.on_disk += crate::overview::on_disk(path).unwrap_or(0);
            }
            Err(_) => totals.unread += 1,
        }
    }
    let mut said = Instant::now();
    let mut block = vec![0u64; BLOCK];
    while let Some(folder) = waiting.pop() {
        let read = list(&folder, &mut block, &mut |entry| {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            if entry.attributes & attr::REPARSE_POINT != 0 && LEADS_AWAY.contains(&entry.tag) {
                return true;
            }
            if entry.attributes & attr::DIRECTORY != 0 {
                totals.folders += 1;
                waiting.push(folder.join(from_wide(entry.name)));
            } else {
                totals.files += 1;
                totals.size += entry.size;
                totals.on_disk += entry.on_disk;
            }
            true
        });
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if read.is_err() {
            totals.unread += 1;
        }
        if said.elapsed() >= EVERY {
            said = Instant::now();
            progress(totals);
        }
    }
    Some(totals)
}

/// An item of a folder.
struct Entry<'a> {
    name: &'a [u16],
    attributes: u32,
    /// Where it leads, for a reparse point.
    tag: u32,
    size: u64,
    on_disk: u64,
}

/// Gives `each` item of `folder` but `.` and `..`, until it answers false.
///
/// # Errors
///
/// When the folder can't be read, or not to its end.
fn list(folder: &Path, block: &mut [u64], each: &mut dyn FnMut(&Entry<'_>) -> bool) -> io::Result<()> {
    let folder = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(exact_path(folder))?;
    while fill(&folder, block)? {
        let mut at = 0;
        loop {
            let (entry, next) = entry_at(block, at).ok_or(io::ErrorKind::InvalidData)?;
            let dots = matches!(entry.name, [46] | [46, 46]);
            if !dots && !each(&entry) {
                return Ok(());
            }
            if next == 0 {
                break;
            }
            at += next;
        }
    }
    Ok(())
}

/// Reads the next items of `folder` into `block`. False when there are no more.
///
/// # Errors
///
/// When Windows can't read them.
fn fill(folder: &File, block: &mut [u64]) -> io::Result<bool> {
    let size = u32::try_from(size_of_val(block)).unwrap_or(0);
    // SAFETY: `folder` is open through the call, and `block`, aligned to 8 bytes as the structures ask, is passed with
    // its size in bytes.
    let read = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(folder.as_raw_handle()),
            FileFullDirectoryInfo,
            block.as_mut_ptr().cast(),
            size,
        )
    };
    match read {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// The item `at` this byte of `block`, and how many bytes after it the next one starts: 0 for the last. `None` when it
/// isn't all in the block.
fn entry_at(block: &[u64], at: usize) -> Option<(Entry<'_>, usize)> {
    let bytes = size_of_val(block);
    let names = at.checked_add(std::mem::offset_of!(FILE_FULL_DIR_INFO, FileName))?;
    if !at.is_multiple_of(size_of::<u64>()) || at.checked_add(size_of::<FILE_FULL_DIR_INFO>())? > bytes {
        return None;
    }
    let start = block
        .as_ptr()
        .wrapping_add(at / size_of::<u64>())
        .cast::<FILE_FULL_DIR_INFO>();
    // SAFETY: the structure is within `block`, aligned to 8 as its numbers are, and any bytes are valid for it.
    let info = unsafe { &*start };
    let len = usize::try_from(info.FileNameLength).ok()?;
    if names.checked_add(len)? > bytes {
        return None;
    }
    // SAFETY: the name starts within the structure and all of its bytes are within `block`, whose borrow it keeps.
    let name = unsafe { std::slice::from_raw_parts((&raw const (*start).FileName).cast::<u16>(), len / 2) };
    let entry = Entry {
        name,
        attributes: info.FileAttributes,
        tag: info.EaSize,
        size: info.EndOfFile.cast_unsigned(),
        on_disk: info.AllocationSize.cast_unsigned(),
    };
    Some((entry, usize::try_from(info.NextEntryOffset).ok()?))
}
