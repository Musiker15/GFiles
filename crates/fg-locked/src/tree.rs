//! The files and folders of a locked folder, found by the names they have when it is open.

use crate::content::{Content, size_of};
use crate::key::{Cost, Key};
use crate::names::Names;
use crate::{Error, key};
use data_encoding::HEXLOWER;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_FILENAME_EXCED_RANGE, HANDLE};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, FILETIME};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic,
    FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
};
use windows::Win32::System::SystemServices::{IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK};
use windows::core::HSTRING;
use zeroize::Zeroizing;

/// The folder with everything encrypted, in the locked one.
const FILES: &str = "files";
/// The attributes a file may have in an open folder. The others say how the encrypted one is kept.
const SHOWN: u32 = FILE_ATTRIBUTE_READONLY.0
    | FILE_ATTRIBUTE_HIDDEN.0
    | FILE_ATTRIBUTE_SYSTEM.0
    | FILE_ATTRIBUTE_ARCHIVE.0
    | FILE_ATTRIBUTE_DIRECTORY.0
    | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED.0;

/// `error` as Rust has it.
pub(crate) fn failed(error: windows::Win32::Foundation::WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(error.0.cast_signed())
}

/// A file or a folder in a locked one.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    /// What it is called when the folder is open.
    pub(crate) name: String,
    /// Where it is, encrypted.
    pub(crate) real: PathBuf,
    pub(crate) attributes: u32,
    /// How many bytes it holds.
    pub(crate) size: u64,
    pub(crate) created: u64,
    pub(crate) accessed: u64,
    pub(crate) written: u64,
}

impl Item {
    pub(crate) const fn is_folder(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    }

    /// It as it is now. Windows updates the size and time in a folder's list only once a file is closed.
    ///
    /// # Errors
    ///
    /// When it isn't there any more.
    pub(crate) fn now(mut self) -> io::Result<Self> {
        use std::os::windows::fs::MetadataExt;
        let facts = fs::symlink_metadata(&self.real)?;
        if !self.is_folder() {
            self.size = size_of(facts.file_size());
        }
        self.attributes = shown(facts.file_attributes());
        self.created = facts.creation_time();
        self.accessed = facts.last_access_time();
        self.written = facts.last_write_time();
        Ok(self)
    }
}

/// The attributes in `all` that an open folder shows.
pub(crate) const fn shown(all: u32) -> u32 {
    match all & SHOWN {
        0 => FILE_ATTRIBUTE_NORMAL.0,
        some => some,
    }
}

/// Keeps others from showing or deleting a locked folder, for as long as it is there.
pub struct Only {
    _file: File,
}

/// A new locked folder.
pub struct Made {
    /// It, open.
    pub tree: Tree,
    /// Its recovery key, which is kept nowhere.
    pub recovery: Zeroizing<String>,
}

/// A locked folder whose key is known.
pub struct Tree {
    root: PathBuf,
    key: Key,
    names: Names,
    /// Where folders are, by their small names. Only what makes looking again faster.
    folders: Mutex<HashMap<String, PathBuf>>,
}

impl Tree {
    /// Makes `folder`, which is empty or not there, a locked one.
    ///
    /// # Errors
    ///
    /// When there is something in it, or it can't be written.
    pub fn make(folder: &Path, password: &str, cost: Cost) -> Result<Made, Error> {
        let is_new = !folder.exists();
        if is_new {
            fs::create_dir(folder)?;
        } else if !folder.is_dir() || fs::read_dir(folder)?.next().is_some() {
            return Err(Error::PlaceTaken(glint_model::paths::into_text(folder)));
        }
        let key = Key::new()?;
        let made = fs::create_dir(folder.join(FILES))
            .map_err(Error::from)
            .and_then(|()| key.lock(folder, password, cost));
        if let Err(error) = made {
            // Only what was made here goes.
            let _ = fs::remove_dir(folder.join(FILES));
            let _ = fs::remove_file(folder.join(key::HEADER));
            if is_new {
                let _ = fs::remove_dir(folder);
            }
            return Err(error);
        }
        let recovery = key.recovery();
        Ok(Made {
            tree: Self::with(folder, key)?,
            recovery,
        })
    }

    /// Opens `folder` with `secret`, its password or its recovery key.
    ///
    /// # Errors
    ///
    /// When it is neither, or the folder can't be read.
    pub fn open(folder: &Path, secret: &str) -> Result<Self, Error> {
        Self::with(folder, Key::open(folder, secret)?)
    }

    /// `folder`, whose key is known.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn with(folder: &Path, key: Key) -> Result<Self, Error> {
        // The long form, which knows no limit of 260 letters.
        let root = fs::canonicalize(folder.join(FILES))?;
        let names = Names::new(&key).ok_or(Error::Damaged)?;
        Ok(Self {
            root,
            key,
            names,
            folders: Mutex::default(),
        })
    }

    /// Keeps others on this PC from showing this folder too, for as long as the file is there. Two at once would write
    /// over each other.
    ///
    /// # Errors
    ///
    /// [`Error::InUse`] when another does.
    pub fn only_here(&self) -> Result<Only, Error> {
        // It says nothing about the folder to whoever sees it.
        let name = HEXLOWER.encode(self.key.derive::<16>("only one", &[]).as_slice());
        OpenOptions::new()
            .create(true)
            .access_mode(FILE_GENERIC_WRITE.0 | DELETE.0)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(std::env::temp_dir().join(format!("gfiles-open-{name}")))
            .map(|file| Only { _file: file })
            .map_err(|error| {
                if is(&error, ERROR_SHARING_VIOLATION) {
                    Error::InUse
                } else {
                    error.into()
                }
            })
    }

    /// Where the encrypted files are.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    /// What is at `path`, which begins at the open folder and has its parts behind `\`.
    ///
    /// # Errors
    ///
    /// When there is nothing, or the folder around it isn't there either.
    pub(crate) fn find(&self, path: &str) -> io::Result<Item> {
        let (around, name) = split(path);
        if name.is_empty() {
            return self.root_item();
        }
        let folder = self.folder(around)?;
        match self.find_in(&folder, name) {
            Err(error) if is(&error, ERROR_PATH_NOT_FOUND) => {
                // Something else moved it on the disk.
                self.forget_folders();
                self.find_in(&self.folder(around)?, name)?
            }
            other => other?,
        }
        .ok_or_else(|| failed(ERROR_FILE_NOT_FOUND))
    }

    /// The open folder itself.
    ///
    /// # Errors
    ///
    /// When it isn't there any more.
    fn root_item(&self) -> io::Result<Item> {
        use std::os::windows::fs::MetadataExt;
        let facts = fs::metadata(&self.root)?;
        Ok(Item {
            name: String::new(),
            real: self.root.clone(),
            attributes: FILE_ATTRIBUTE_DIRECTORY.0,
            size: 0,
            created: facts.creation_time(),
            accessed: facts.last_access_time(),
            written: facts.last_write_time(),
        })
    }

    /// Where the folder at `path` is, encrypted.
    ///
    /// # Errors
    ///
    /// `ERROR_PATH_NOT_FOUND` when there is none.
    fn folder(&self, path: &str) -> io::Result<PathBuf> {
        if path.is_empty() {
            return Ok(self.root.clone());
        }
        let small = path.to_lowercase();
        let known = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(real) = known.get(&small) {
            return Ok(real.clone());
        }
        drop(known);
        let (around, name) = split(path);
        let found = self.find_in(&self.folder(around)?, name)?;
        let folder = found
            .filter(Item::is_folder)
            .ok_or_else(|| failed(ERROR_PATH_NOT_FOUND))?;
        let mut known = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        known.insert(small, folder.real.clone());
        Ok(folder.real)
    }

    /// Folders may be elsewhere now.
    pub(crate) fn forget_folders(&self) {
        self.folders.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// What is called `name` in the encrypted `folder`, whatever the case.
    ///
    /// # Errors
    ///
    /// When the folder can't be read.
    fn find_in(&self, folder: &Path, name: &str) -> io::Result<Option<Item>> {
        let small = name.to_lowercase();
        let all = self.look(folder, &format!("{}*", self.names.finds(name)), &mut Vec::new())?;
        let mut same = all.into_iter().filter(|item| item.name.to_lowercase() == small);
        Ok(same.next())
    }

    /// All that is in the encrypted `folder`. What GFiles didn't put there is left out.
    ///
    /// # Errors
    ///
    /// When the folder can't be read.
    pub(crate) fn list(&self, folder: &Path) -> io::Result<Vec<Item>> {
        self.look(folder, "*", &mut Vec::new())
    }

    /// As [`Self::list`], with the places of what was left out put into `strange`.
    ///
    /// # Errors
    ///
    /// As there.
    pub(crate) fn list_all(&self, folder: &Path, strange: &mut Vec<PathBuf>) -> io::Result<Vec<Item>> {
        self.look(folder, "*", strange)
    }

    /// What lies in the locked folder beside what GFiles put there, which is lost when the folder is deleted.
    ///
    /// # Errors
    ///
    /// When the folder can't be read.
    pub(crate) fn beside(&self) -> io::Result<Vec<PathBuf>> {
        let Some(around) = self.root.parent() else {
            return Ok(Vec::new());
        };
        let mut all = Vec::new();
        for entry in fs::read_dir(around)? {
            let name = entry?.file_name();
            if ![FILES, key::HEADER, key::COPY].iter().any(|ours| name == *ours) {
                all.push(around.join(name));
            }
        }
        Ok(all)
    }

    /// What Windows finds for `pattern` in `folder`, as far as it is ours. The rest goes into `strange`.
    ///
    /// # Errors
    ///
    /// When the folder can't be read.
    fn look(&self, folder: &Path, pattern: &str, strange: &mut Vec<PathBuf>) -> io::Result<Vec<Item>> {
        let mut data = WIN32_FIND_DATAW::default();
        let what = HSTRING::from(folder.join(pattern).as_os_str());
        // SAFETY: the text ends with a zero and `data` is what the call fills for this kind of search.
        let search = unsafe {
            FindFirstFileExW(
                &what,
                FindExInfoBasic,
                (&raw mut data).cast(),
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let search = match search {
            Ok(search) => Search(search),
            Err(error) => {
                let error = io::Error::from(error);
                return if is(&error, ERROR_FILE_NOT_FOUND) {
                    Ok(Vec::new())
                } else {
                    Err(error)
                };
            }
        };
        let mut all = Vec::new();
        loop {
            match self.item(folder, &data) {
                Some(item) => all.push(item),
                None => strange.extend(real_name(&data).map(|name| folder.join(name))),
            }
            // SAFETY: the search is open, and `data` is as above.
            if let Err(error) = unsafe { FindNextFileW(search.0, &raw mut data) } {
                let error = io::Error::from(error);
                return if is(&error, ERROR_NO_MORE_FILES) {
                    Ok(all)
                } else {
                    Err(error)
                };
            }
        }
    }

    /// What `data` says about something in `folder`. None when it isn't ours.
    fn item(&self, folder: &Path, data: &WIN32_FIND_DATAW) -> Option<Item> {
        let length = data.cFileName.iter().position(|unit| *unit == 0)?;
        let sealed = String::from_utf16(data.cFileName.get(..length)?).ok()?;
        // A link would lead out of the folder.
        let is_link = data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            && [IO_REPARSE_TAG_SYMLINK, IO_REPARSE_TAG_MOUNT_POINT].contains(&data.dwReserved0);
        if is_link {
            return None;
        }
        let long = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
        let time = |time: FILETIME| long(time.dwHighDateTime, time.dwLowDateTime);
        let is_folder = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        Some(Item {
            name: self.names.open(&sealed)?,
            real: folder.join(sealed),
            attributes: shown(data.dwFileAttributes),
            size: if is_folder {
                0
            } else {
                size_of(long(data.nFileSizeHigh, data.nFileSizeLow))
            },
            created: time(data.ftCreationTime),
            accessed: time(data.ftLastAccessTime),
            written: time(data.ftLastWriteTime),
        })
    }

    /// Where something new at `path` goes.
    ///
    /// # Errors
    ///
    /// When there is something already, no folder around it, or its name is too long.
    fn place(&self, path: &str) -> io::Result<PathBuf> {
        match self.find(path) {
            Ok(_) => return Err(failed(ERROR_ALREADY_EXISTS)),
            Err(error) if is(&error, ERROR_FILE_NOT_FOUND) => {}
            Err(error) => return Err(error),
        }
        let (around, name) = split(path);
        let sealed = self
            .names
            .seal(name)
            .ok_or_else(|| failed(ERROR_FILENAME_EXCED_RANGE))?;
        Ok(self.folder(around)?.join(sealed))
    }

    /// Makes the folder `path`.
    ///
    /// # Errors
    ///
    /// As [`Self::create`].
    pub(crate) fn create_folder(&self, path: &str) -> io::Result<()> {
        fs::create_dir(self.place(path)?)
    }

    /// Makes the file `path`, which holds nothing.
    ///
    /// # Errors
    ///
    /// When there is something already, no folder around it, or its name is too long.
    pub(crate) fn create(&self, path: &str) -> io::Result<Content> {
        let mut how = shared();
        let file = how.read(true).write(true).create_new(true).open(self.place(path)?)?;
        Content::begin(file, &self.key)
    }

    /// Opens the file `item`, to write in it as well where that is allowed.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub(crate) fn content(&self, item: &Item) -> io::Result<Content> {
        self.content_of(encrypted(&item.real)?.0)
    }

    /// What is in the encrypted `file`.
    ///
    /// # Errors
    ///
    /// When it can't be read, or isn't one of ours.
    pub(crate) fn content_of(&self, file: File) -> io::Result<Content> {
        Content::open(file, &self.key)
    }

    /// Deletes `item`, for good. A folder has to be empty.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    pub(crate) fn remove(&self, item: &Item) -> io::Result<()> {
        if item.is_folder() {
            self.forget_folders();
            fs::remove_dir(&item.real)
        } else {
            fs::remove_file(&item.real)
        }
    }

    /// Moves `item` to `path`. What is there is replaced if `replace`, unless one of the two is a folder.
    ///
    /// # Errors
    ///
    /// When there is something already, no folder around it, or its name is too long.
    pub(crate) fn rename(&self, item: &Item, path: &str, replace: bool) -> io::Result<()> {
        let there = match self.find(path) {
            // Only the case of its name changes.
            Ok(there) if there.real == item.real => None,
            Ok(there) => Some(there),
            Err(error) if is(&error, ERROR_FILE_NOT_FOUND) => None,
            Err(error) => return Err(error),
        };
        if let Some(there) = &there
            && (!replace || there.is_folder() || item.is_folder())
        {
            let is_folder = replace && (there.is_folder() || item.is_folder());
            return Err(if is_folder {
                io::ErrorKind::PermissionDenied.into()
            } else {
                failed(ERROR_ALREADY_EXISTS)
            });
        }
        let (around, name) = split(path);
        let sealed = self
            .names
            .seal(name)
            .ok_or_else(|| failed(ERROR_FILENAME_EXCED_RANGE))?;
        let new = self.folder(around)?.join(sealed);
        // What is replaced goes in one step with the move. If its name had another case, it gets the new one after that.
        let first = there.map_or_else(|| new.clone(), |there| there.real);
        fs::rename(&item.real, &first)?;
        if item.is_folder() {
            self.forget_folders();
        }
        if first == new { Ok(()) } else { fs::rename(&first, &new) }
    }
}

/// What `data` calls something. None for the folder itself and the one around it.
fn real_name(data: &WIN32_FIND_DATAW) -> Option<std::ffi::OsString> {
    let length = data.cFileName.iter().position(|unit| *unit == 0)?;
    let name = std::ffi::OsString::from_wide(data.cFileName.get(..length)?);
    (name != "." && name != "..").then_some(name)
}

/// A search of Windows' that ends with it.
struct Search(HANDLE);

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: the search is open, and nothing uses it after this.
        let _ = unsafe { FindClose(self.0) };
    }
}

/// Whether `error` is Windows' `code`.
pub(crate) fn is(error: &io::Error, code: windows::Win32::Foundation::WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(code.0.cast_signed()) || error.raw_os_error() == Some(code.to_hresult().0)
}

/// How files are opened here: others may read, write, move and delete them meanwhile, which `WinFsp` looks after.
fn shared() -> OpenOptions {
    let mut how = File::options();
    how.share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0);
    how
}

/// The encrypted file `real`, open as for [`Tree::content`], and whether it can be written.
///
/// # Errors
///
/// When it can't be read.
pub(crate) fn encrypted(real: &Path) -> io::Result<(File, bool)> {
    match shared().read(true).write(true).open(real) {
        // Its attributes can be changed all the same.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let mut how = shared();
            how.access_mode(FILE_GENERIC_READ.0 | FILE_WRITE_ATTRIBUTES.0);
            how.open(real).map(|file| (file, false))
        }
        other => other.map(|file| (file, true)),
    }
}

/// Opens the folder `real` so that nobody can move or delete it meanwhile.
///
/// # Errors
///
/// When Windows can't.
pub(crate) fn kept_in_place(real: &Path) -> io::Result<File> {
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let mut how = shared();
    how.access_mode(FILE_READ_ATTRIBUTES.0 | windows::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(real)
}

/// Opens a file or a folder for what is said about it only.
///
/// # Errors
///
/// When Windows can't.
pub(crate) fn facts_of(real: &Path, more: u32) -> io::Result<File> {
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    shared()
        .access_mode(FILE_READ_ATTRIBUTES.0 | more)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(real)
}

/// `path` in the folder around it and the name.
fn split(path: &str) -> (&str, &str) {
    let path = path.trim_end_matches('\\');
    path.rsplit_once('\\').unwrap_or(("", path))
}

/// The text in `units`. None when it isn't any, such as half a letter.
pub(crate) fn text(units: &[u16]) -> Option<String> {
    std::ffi::OsString::from_wide(units).into_string().ok()
}
