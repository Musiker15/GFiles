//! A library: a file that shows several folders as one.

use crate::com::{in_sta, os_error, taken};
use glint_model::entries::{attr, natural_compare};
use glint_model::paths::same_path;
use glint_win::shell::known_folder;
use glint_win::text::wide_path;
use std::collections::BTreeSet;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STGM, STGM_READ, STGM_READWRITE};
use windows::Win32::UI::Shell::{
    DSFT_DETECT, FOLDERID_Libraries, IShellItem, IShellItemArray, IShellLibrary, LFF_ALLITEMS, LOF_PINNEDTONAVPANE,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, ShellLibrary,
};
use windows::core::PCWSTR;

/// How long Windows has to say what a library shows.
const ANSWERS: Duration = Duration::from_secs(8);

/// What a library shows. A place that is no folder on a drive, such as one of another app, isn't among it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    /// Its folders, whether they are there or not.
    pub folders: Vec<PathBuf>,
    /// The one that gets what is saved in the library.
    pub default: Option<PathBuf>,
}

/// A library with the file that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryFile {
    /// The file.
    pub path: PathBuf,
    /// What Windows calls it, in its own language.
    pub name: String,
    /// What it shows.
    pub shows: Library,
}

/// Whether `path` has the name of a library.
pub(crate) fn is_library(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("library-ms"))
}

/// Whether `one` and `other` are the same folder by their names.
fn same(one: &Path, other: &Path) -> bool {
    match (one.to_str(), other.to_str()) {
        (Some(one), Some(other)) => same_path(one, other),
        _ => one == other,
    }
}

/// The item at `path`, which has to be there.
///
/// # Errors
///
/// When there is nothing at `path`.
fn item(path: &Path) -> io::Result<IShellItem> {
    let path = wide_path(path);
    // SAFETY: `path` ends in a zero and outlives the call.
    unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.map_err(os_error)
}

/// The library in the file at `path`.
///
/// # Errors
///
/// When the file is no library, or can't be opened as `mode` says.
fn open(path: &Path, mode: STGM) -> io::Result<IShellLibrary> {
    let file = item(path)?;
    // SAFETY: a new object that reads the file. This thread is in an apartment, as the callers see to.
    unsafe {
        let library: IShellLibrary = CoCreateInstance(&ShellLibrary, None, CLSCTX_INPROC_SERVER).map_err(os_error)?;
        library.LoadLibraryFromItem(&file, mode.0).map_err(os_error)?;
        Ok(library)
    }
}

/// Where `item` is, if that is a place on a drive.
fn path_of(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: the text is the caller's to free, which `taken` does.
    let path = unsafe { taken(item.GetDisplayName(SIGDN_FILESYSPATH).ok()?) };
    (!path.is_empty()).then(|| path.into())
}

/// The folders of `library`, each with its path.
///
/// # Errors
///
/// When Windows can't tell them.
fn folders(library: &IShellLibrary) -> io::Result<Vec<(PathBuf, IShellItem)>> {
    // SAFETY: plain calls on objects that are alive.
    unsafe {
        let all: IShellItemArray = library.GetFolders(LFF_ALLITEMS).map_err(os_error)?;
        let mut folders = Vec::new();
        for at in 0..all.GetCount().map_err(os_error)? {
            let folder = all.GetItemAt(at).map_err(os_error)?;
            if let Some(path) = path_of(&folder) {
                folders.push((path, folder));
            }
        }
        Ok(folders)
    }
}

/// What the library at `path` shows.
///
/// # Errors
///
/// When the file is no library, or can't be read.
pub fn library(path: &Path) -> io::Result<Library> {
    in_sta(|| read(&open(path, STGM_READ)?))
}

/// The library at `path` with its name, whether File Explorer shows it at its side or not. Windows sometimes never
/// answers when it is asked for one, so it has a few seconds.
#[must_use]
pub fn library_file(path: &Path) -> Option<LibraryFile> {
    /// Those it was asked for and hasn't answered yet: asking again would only leave another thread waiting.
    static ASKED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
    let asked = || ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let (tell, told) = std::sync::mpsc::channel();
    let path = path.to_path_buf();
    if !asked().insert(path.clone()) {
        return None;
    }
    std::thread::spawn(move || {
        let read = in_sta(|| {
            let shows = read(&open(&path, STGM_READ)?)?;
            Ok(LibraryFile {
                name: name_of(&path)?,
                path: path.clone(),
                shows,
            })
        });
        asked().remove(&path);
        // Nobody waits any more once the time is over.
        tell.send(read).ok();
    });
    told.recv_timeout(ANSWERS).ok()?.ok()
}

/// What Windows calls the item at `path`.
///
/// # Errors
///
/// When there is none.
fn name_of(path: &Path) -> io::Result<String> {
    // SAFETY: the text is the caller's to free, which `taken` does.
    Ok(unsafe { taken(item(path)?.GetDisplayName(SIGDN_NORMALDISPLAY).map_err(os_error)?) })
}

/// What `library` shows.
///
/// # Errors
///
/// When Windows can't tell its folders.
fn read(library: &IShellLibrary) -> io::Result<Library> {
    // SAFETY: a plain call on an object that is alive. A library without folders has no default.
    let default = unsafe { library.GetDefaultSaveFolder::<IShellItem>(DSFT_DETECT) }.ok();
    Ok(Library {
        folders: folders(library)?.into_iter().map(|(path, _)| path).collect(),
        default: default.as_ref().and_then(path_of),
    })
}

/// The libraries of this account that File Explorer shows at its side, by name.
///
/// # Errors
///
/// When Windows can't say where they are, or the folder can't be read.
pub fn libraries() -> io::Result<Vec<LibraryFile>> {
    libraries_in(&known_folder(&FOLDERID_Libraries).map_err(io::Error::other)?)
}

/// Those in `folder`. A hidden one, one without folders, one that File Explorer doesn't show at its side and one that
/// can't be read are left out.
///
/// # Errors
///
/// When the folder can't be read.
pub fn libraries_in(folder: &Path) -> io::Result<Vec<LibraryFile>> {
    let files: Vec<PathBuf> = std::fs::read_dir(folder)?
        .flatten()
        .filter(|entry| {
            let shown = |found: std::fs::Metadata| found.is_file() && found.file_attributes() & attr::HIDDEN == 0;
            is_library(&entry.path()) && entry.metadata().is_ok_and(shown)
        })
        .map(|entry| entry.path())
        .collect();
    let mut libraries = in_sta(|| Ok(files.into_iter().filter_map(at_the_side).collect::<Vec<_>>()))?;
    libraries.sort_by(|one, other| natural_compare(&one.name.to_lowercase(), &other.name.to_lowercase()));
    Ok(libraries)
}

/// The library in the file at `path`, if File Explorer shows it at its side and it has a folder.
fn at_the_side(path: PathBuf) -> Option<LibraryFile> {
    let library = open(&path, STGM_READ).ok()?;
    // SAFETY: a plain call on an object that is alive.
    let options = unsafe { library.GetOptions() }.ok()?;
    let shows = read(&library).ok()?;
    if options.0 & LOF_PINNEDTONAVPANE.0 == 0 || shows.folders.is_empty() {
        return None;
    }
    let name = name_of(&path).ok()?;
    Some(LibraryFile { path, name, shows })
}

/// Has the library at `path` show what `after` says. Only what differs from `before` is written: its icon, its template
/// and the places nobody was shown stay as they are.
///
/// # Errors
///
/// When the library can't be written, or a folder that is new in it isn't there.
pub fn write_library(path: &Path, before: &Library, after: &Library) -> io::Result<()> {
    let lacks = |folders: &[PathBuf], folder: &Path| !folders.iter().any(|one| same(one, folder));
    in_sta(|| {
        let library = open(path, STGM_READWRITE)?;
        let now = folders(&library)?;
        let is_there = |folder: &Path| now.iter().any(|(one, _)| same(one, folder));
        // SAFETY: plain calls on objects that are alive.
        unsafe {
            for folder in &after.folders {
                if lacks(&before.folders, folder) && !is_there(folder) {
                    library.AddFolder(&item(folder)?).map_err(os_error)?;
                }
            }
            // Before the folder goes that was the default until now.
            if after.default != before.default
                && let Some(default) = &after.default
            {
                library
                    .SetDefaultSaveFolder(DSFT_DETECT, &item(default)?)
                    .map_err(os_error)?;
            }
            for (folder, gone) in &now {
                if !lacks(&before.folders, folder) && lacks(&after.folders, folder) {
                    library.RemoveFolder(gone).map_err(os_error)?;
                }
            }
            library.Commit().map_err(os_error)
        }
    })
}
