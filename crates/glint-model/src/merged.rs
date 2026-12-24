//! Files that stand for several folders shown as one: Windows' libraries. An app says how one is read; until it does,
//! they are files like any other. What was read last is remembered, for what can't wait for it: the name in a tab, the
//! folder that gets what is put into it, and which folders to watch.

use crate::location::Location;
use crate::paths::{into_text, path_key, same_path};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

const EXTENSION: &str = "library-ms";

/// Several folders shown as one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// What it is called.
    pub name: String,
    /// The folders.
    pub folders: Vec<PathBuf>,
    /// The one that gets what is put into it.
    pub into: PathBuf,
}

/// Reads the file, which can take a while. `None` when it can't be read, or holds no folder.
pub type Reads = fn(&Path) -> Option<Merged>;

static READS: OnceLock<Reads> = OnceLock::new();
static KNOWN: RwLock<Option<HashMap<String, Arc<Merged>>>> = RwLock::new(None);

fn key(file: &Path) -> String {
    path_key(&into_text(file.to_path_buf()))
}

/// Has such files opened as folders from now on, read by `reads`. The first one stays.
pub fn read_with(reads: Reads) {
    // Said once, before the first folder opens.
    let _ = READS.set(reads);
}

/// Whether `path` is the name of such a file.
#[must_use]
pub fn is(path: &Path) -> bool {
    let named = path
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(EXTENSION));
    named && READS.get().is_some()
}

/// Whether `location` is such a file, and so shows several folders as one.
#[must_use]
pub fn is_at(location: &Location) -> bool {
    matches!(location, Location::Disk(file) if is(file))
}

/// Reads `file`, off the UI thread, and remembers what it shows.
#[must_use]
pub fn read(file: &Path) -> Option<Arc<Merged>> {
    let found = READS.get().and_then(|reads| reads(file)).map(Arc::new)?;
    remember(file, found.clone());
    Some(found)
}

/// `file` shows `merged`.
pub fn remember(file: &Path, merged: Arc<Merged>) {
    let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
    known.get_or_insert_default().insert(key(file), merged);
}

/// What `file` showed when it was read last. `None` for any other path.
#[must_use]
pub fn known(file: &Path) -> Option<Arc<Merged>> {
    if !is(file) {
        return None;
    }
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    known.as_ref()?.get(&key(file)).cloned()
}

/// The folder on the disk that gets what is put into `folder`: that of a library, or `folder` itself.
#[must_use]
pub fn target(folder: &Path) -> PathBuf {
    known(folder).map_or_else(|| folder.to_path_buf(), |merged| merged.into.clone())
}

/// The folders on the disk that `folder` shows: those of a library, or itself.
#[must_use]
pub fn folders(folder: &Path) -> Vec<PathBuf> {
    known(folder).map_or_else(|| vec![folder.to_path_buf()], |merged| merged.folders.clone())
}

/// Whether what changes in `changed` shows in `folder`.
#[must_use]
pub fn shows(folder: &Path, changed: &str) -> bool {
    let is = |one: &Path| same_path(&into_text(one.to_path_buf()), changed);
    is(folder) || known(folder).is_some_and(|merged| merged.folders.iter().any(|one| is(one)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_stands_for_its_folders_and_a_folder_for_itself() {
        read_with(|file| {
            let there = file.file_stem()? == "Papers";
            there.then(|| Merged {
                name: "Papers".into(),
                folders: vec![r"C:\a".into(), r"D:\b".into()],
                into: r"D:\b".into(),
            })
        });
        let (library, folder) = (Path::new(r"C:\L\Papers.library-ms"), Path::new(r"C:\L"));
        assert!(is(library) && is(Path::new(r"C:\L\papers.LIBRARY-MS")) && !is(folder));
        // Nothing is known of it before it was read.
        assert_eq!(target(library), library);
        assert!(read(Path::new(r"C:\L\Gone.library-ms")).is_none());
        assert_eq!(read(library).unwrap().name, "Papers");
        assert_eq!(target(Path::new(r"c:\l\papers.library-ms")), Path::new(r"D:\b"));
        assert_eq!(folders(library).len(), 2);
        assert!(shows(library, r"c:\A") && shows(folder, r"c:\l") && !shows(library, r"C:\"));
        assert_eq!((target(folder), folders(folder)), (folder.into(), vec![folder.into()]));
    }
}
