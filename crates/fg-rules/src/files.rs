//! The files of a folder that rules may be for.

use crate::limits::is_locked;
use glint_core::recycle::is_connected;
use glint_win::files::ExposedPlaceholders;
use glint_win::volumes::NoDiskDialogs;
use std::collections::HashSet;
use std::fs::{self, DirEntry, Metadata};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// `FILE_ATTRIBUTE_*`: hidden, one of Windows' own, and one whose content isn't on this PC (offline, or read from the
/// cloud when it is opened).
const LEFT_OUT: u32 = 0x2 | 0x4 | 0x1000 | 0x0004_0000 | 0x0040_0000;

/// What a browser or another program calls a download until all of it is there.
const HALF: [&str; 9] = [
    "crdownload",
    "part",
    "partial",
    "opdownload",
    "download",
    "aria2",
    "filepart",
    "!ut",
    "!qb",
];

/// A file as it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Where it is.
    pub path: PathBuf,
    /// What it is called.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
    /// When it was last changed, in Unix milliseconds.
    pub modified: i64,
    /// Since when it is here as it is: when it was made on this drive, or changed if that was later. A file that was
    /// copied here or came out of an archive has the date of its last change from before.
    pub since: i64,
}

impl File {
    pub(crate) fn of(path: PathBuf, name: String, meta: &Metadata) -> Self {
        let modified = unix_ms(meta.modified());
        Self {
            path,
            name,
            size: meta.len(),
            modified,
            since: modified.max(unix_ms(meta.created())),
        }
    }

    /// What is at `path` now.
    pub(crate) fn at(path: &Path) -> Option<Self> {
        let _exposed = ExposedPlaceholders::on_this_thread();
        let meta = fs::symlink_metadata(path).ok().filter(is_plain)?;
        let name = path.file_name()?.to_str()?.to_owned();
        Some(Self::of(path.to_path_buf(), name, &meta))
    }
}

fn unix_ms(time: io::Result<SystemTime>) -> i64 {
    time.ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
}

/// Whether it is a file that rules may be for. What OneDrive keeps on this PC is one, though Windows has it as a kind of
/// link.
fn is_plain(meta: &Metadata) -> bool {
    meta.is_file() && !meta.file_type().is_symlink() && meta.file_attributes() & LEFT_OUT == 0
}

/// The files in `folder`, and with `subfolders` in the folders below it. Left out are hidden files and Windows' own,
/// links, files that are only online, downloads that aren't finished and web pages saved with a folder of their own.
/// What is in a hidden folder, behind a link or in a folder with a password is left out as well. Ends early once `stop`
/// is set.
///
/// # Errors
///
/// When `folder` can't be read. One below it that can't is left out.
pub fn files(folder: &Path, subfolders: bool, stop: &AtomicBool) -> io::Result<Vec<File>> {
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    let _exposed = ExposedPlaceholders::on_this_thread();
    let mut found = Vec::new();
    let mut below = read(folder, &mut found)?;
    while subfolders && !stop.load(Ordering::SeqCst) {
        let Some(next) = below.pop() else { break };
        if !is_locked(&next) {
            below.extend(read(&next, &mut found).unwrap_or_default());
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Puts the files in `folder` into `found` and gives the folders in it.
///
/// # Errors
///
/// Any error from reading the folder.
fn read(folder: &Path, found: &mut Vec<File>) -> io::Result<Vec<PathBuf>> {
    let mut entries: Vec<(DirEntry, Metadata)> = Vec::new();
    for entry in fs::read_dir(folder)? {
        // A stick that was pulled out can say so again and again.
        let entry = entry?;
        if let Ok(meta) = entry.metadata() {
            entries.push((entry, meta));
        }
    }
    let names: HashSet<String> = entries
        .iter()
        .filter_map(|(entry, _)| Some(entry.file_name().to_str()?.to_lowercase()))
        .collect();
    let loading = names.iter().any(|name| HALF.contains(&extension_of(name)));
    // Windows moves such a page and the folder of its pictures together.
    let pages: HashSet<String> = entries
        .iter()
        .filter(|(entry, meta)| meta.is_dir() && is_connected(&entry.path(), true))
        .filter_map(|(entry, _)| {
            let name = entry.file_name().to_str()?.to_lowercase();
            Some(name.rsplit_once(['_', '-', '.'])?.0.to_owned())
        })
        .collect();
    let is_whole = |name: &str, meta: &Metadata| {
        let page = name.strip_suffix(".html").or_else(|| name.strip_suffix(".htm"));
        // A browser keeps the place of a download with an empty file, not always called like it.
        !(HALF.contains(&extension_of(name))
            || HALF.iter().any(|half| names.contains(&format!("{name}.{half}")))
            || (loading && meta.len() == 0)
            || page.is_some_and(|page| pages.contains(page)))
    };
    let mut folders = Vec::new();
    for (entry, meta) in &entries {
        if meta.is_dir() && !meta.file_type().is_symlink() && meta.file_attributes() & LEFT_OUT == 0 {
            folders.push(entry.path());
        } else if is_plain(meta)
            && let Some(name) = entry.file_name().to_str()
            && is_whole(&name.to_lowercase(), meta)
        {
            found.push(File::of(entry.path(), name.to_owned(), meta));
        }
    }
    Ok(folders)
}

/// What is behind the last dot of `name`.
fn extension_of(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, extension)| extension)
}
