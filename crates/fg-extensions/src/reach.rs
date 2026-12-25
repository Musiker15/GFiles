//! What of the disk an extension reaches in one run: what is selected, the folder shown, and what it made itself. Every
//! path it names is looked at twice: as it is written, before anything touches the disk or the network, and as Windows
//! says where it really leads.

use crate::manifest::{Reads, is_device};
use crate::wire::MOST_BODY;
use glint_model::paths::into_text;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Component, Path, PathBuf};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::core::PCWSTR;

/// A file that is in the cloud and not on this PC: reading it would download it.
const ONLINE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// The most bytes of names that are told of a folder.
const MOST_NAMES: usize = 16 << 20;
/// How File Explorer notes that a file came from the internet.
const FROM_THE_WEB: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";

/// A place that can be read, or that was made.
pub(crate) struct Place {
    /// As the window has it.
    pub(crate) shown: PathBuf,
    /// Where it really is.
    real: PathBuf,
}

impl Place {
    /// None where Windows doesn't say where it is.
    fn at(shown: &Path) -> Option<Self> {
        Some(Self {
            shown: shown.to_path_buf(),
            real: fs::canonicalize(shown).ok()?,
        })
    }

    /// Follows a new name: `old` is `new` now, and the same for where they really are.
    fn moved(&mut self, old: &Self, new: &Self) {
        for (own, old, new) in [
            (&mut self.shown, &old.shown, &new.shown),
            (&mut self.real, &old.real, &new.real),
        ] {
            if within(own, old) {
                *own = new
                    .components()
                    .chain(own.components().skip(old.components().count()))
                    .collect();
            }
        }
    }
}

/// All of it.
#[derive(Default)]
pub(crate) struct Reach {
    /// Each with all that is below it.
    read: Vec<Place>,
    /// The folder for new files. None where it may write nothing.
    folder: Option<Place>,
    /// What is selected, which may get another name.
    selected: Vec<Place>,
    /// What was made.
    pub(crate) made: Vec<Place>,
    /// Folders in which nothing is written, whatever is shown: the app's own.
    closed: Vec<PathBuf>,
    /// What it writes may come from a server.
    marks: bool,
}

/// What stands in the way, for whoever wrote the extension.
type No = String;

fn no(error: &io::Error) -> No {
    error.to_string()
}

impl Reach {
    /// What a command reaches that has `items` selected in `folder`.
    pub(crate) fn new(reads: Reads, writes: bool, items: &[PathBuf], folder: Option<&Path>) -> Self {
        let read = match reads {
            Reads::Nothing => Vec::new(),
            Reads::Selection => items.iter().filter_map(|item| Place::at(item)).collect(),
            Reads::Folder => {
                let shown = folder.into_iter().chain(items.iter().map(PathBuf::as_path));
                shown.filter_map(Place::at).collect()
            }
        };
        Self {
            read,
            folder: folder.filter(|_| writes).and_then(Place::at),
            selected: if writes {
                items.iter().filter_map(|item| Place::at(item)).collect()
            } else {
                Vec::new()
            },
            ..Self::default()
        }
    }

    /// Keeps it from writing in these folders.
    pub(crate) fn closed(mut self, folders: impl IntoIterator<Item = PathBuf>) -> Self {
        self.closed = folders
            .into_iter()
            .filter_map(|folder| fs::canonicalize(folder).ok())
            .collect();
        self
    }

    /// Has what it writes marked as from the internet.
    pub(crate) fn marked(mut self, marks: bool) -> Self {
        self.marks = marks;
        self
    }

    /// Where `path` really is, if it may be read.
    ///
    /// # Errors
    ///
    /// When it may not, or it isn't there.
    fn readable(&self, path: &str) -> Result<PathBuf, No> {
        let path = plain(path)?;
        let places = self.read.iter().filter(|place| within(&path, &place.shown));
        let made = self.made.iter().filter(|made| same(&made.shown, &path));
        let (places, made): (Vec<_>, Vec<_>) = (places.collect(), made.collect());
        if places.is_empty() && made.is_empty() {
            return Err(not_allowed("read", &path));
        }
        let real = fs::canonicalize(&path).map_err(|error| no(&error))?;
        // As Windows writes them, letter for letter: a link leads out, and two names can differ only in their case.
        let is_there = places.iter().any(|place| real.starts_with(&place.real));
        if is_there || made.iter().any(|made| made.real == real) {
            Ok(real)
        } else {
            Err(not_allowed("read", &path))
        }
    }

    /// The first `most` bytes of a file. Without `most` all of it, or none if that is too much.
    ///
    /// # Errors
    ///
    /// When it may not, or it can't be read.
    pub(crate) fn read(&self, path: &str, most: Option<u64>) -> Result<Vec<u8>, No> {
        let real = self.readable(path)?;
        let about = fs::metadata(&real).map_err(|error| no(&error))?;
        if about.is_dir() {
            return Err(["a folder: ", path].concat());
        }
        if about.file_attributes() & ONLINE != 0 {
            return Err(["only online: ", path].concat());
        }
        let whole = MOST_BODY as u64;
        if most.is_none() && about.len() > whole {
            return Err(["more than 64 MB, so say how much of it with { most }: ", path].concat());
        }
        let most = most.map_or(whole, |most| most.min(whole));
        let mut bytes = Vec::new();
        let file = File::open(&real).map_err(|error| no(&error))?;
        file.take(most).read_to_end(&mut bytes).map_err(|error| no(&error))?;
        Ok(bytes)
    }

    /// What is in a folder: path, whether it is a folder, size.
    ///
    /// # Errors
    ///
    /// When it may not, or it can't be read.
    pub(crate) fn list(&self, path: &str, most: usize) -> Result<Vec<(String, bool, u64)>, No> {
        let real = self.readable(path)?;
        let shown = plain(path)?;
        let (mut found, mut names) = (Vec::new(), 0);
        for entry in fs::read_dir(&real).map_err(|error| no(&error))?.flatten() {
            let Ok(about) = entry.metadata() else { continue };
            // A name that is no text can't be told to JavaScript, which would then name another file.
            if let Some(path) = shown.join(entry.file_name()).to_str() {
                names += path.len();
                found.push((path.to_owned(), about.is_dir(), about.len()));
                if names > MOST_NAMES || found.len() > most {
                    return Err(["too much in this folder: ", &shown.display().to_string()].concat());
                }
            }
        }
        Ok(found)
    }

    /// The real place of something new at `path`.
    ///
    /// # Errors
    ///
    /// When nothing may be made there.
    fn new_at(&self, path: &str) -> Result<(PathBuf, PathBuf), No> {
        let path = plain(path)?;
        let refused = || not_allowed("write", &path);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(refused());
        };
        let folder = self.folder.as_ref().ok_or_else(refused)?;
        if !same(parent, &folder.shown) && !self.made.iter().any(|made| same(&made.shown, parent)) {
            return Err(refused());
        }
        is_name(name)?;
        let real = fs::canonicalize(parent).map_err(|error| no(&error))?;
        let inside = real.starts_with(&folder.real);
        if !inside || self.closed.iter().any(|closed| within(&real, closed)) {
            return Err(refused());
        }
        Ok((real.join(name), path.clone()))
    }

    /// Makes a file with `bytes` in it, where there is none.
    ///
    /// # Errors
    ///
    /// When it may not, something is there, or it can't be written.
    pub(crate) fn write(&mut self, path: &str, bytes: &[u8]) -> Result<(), No> {
        let (real, shown) = self.new_at(path)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&real)
            .map_err(|error| no(&error))?;
        self.made.push(Place {
            shown,
            real: real.clone(),
        });
        if let Err(error) = file.write_all(bytes) {
            drop(file);
            let _ = fs::remove_file(&real);
            self.made.pop();
            return Err(no(&error));
        }
        if self.marks {
            let mut mark = real.into_os_string();
            mark.push(":Zone.Identifier");
            // A disk without streams has no such marks.
            let _ = fs::write(mark, FROM_THE_WEB);
        }
        Ok(())
    }

    /// Makes a folder.
    ///
    /// # Errors
    ///
    /// When it may not, or something is there.
    pub(crate) fn make_folder(&mut self, path: &str) -> Result<(), No> {
        let (real, shown) = self.new_at(path)?;
        fs::create_dir(&real).map_err(|error| no(&error))?;
        self.made.push(Place { shown, real });
        Ok(())
    }

    /// Gives something selected, or made in this run, another name in its folder: where it is then.
    ///
    /// # Errors
    ///
    /// When it may not, or something has the name.
    pub(crate) fn rename(&mut self, path: &str, name: &str) -> Result<String, No> {
        let path = plain(path)?;
        let refused = || not_allowed("rename", &path);
        let mut mine = self.selected.iter().chain(&self.made);
        let parent = path.parent().filter(|_| mine.any(|one| same(&one.shown, &path)));
        let parent = parent.ok_or_else(refused)?;
        is_name(OsStr::new(name))?;
        let real = fs::canonicalize(parent).map_err(|error| no(&error))?;
        if self.closed.iter().any(|closed| within(&real, closed)) {
            return Err(refused());
        }
        let old = Place {
            real: real.join(path.file_name().unwrap_or_default()),
            shown: path.clone(),
        };
        let new = Place {
            shown: parent.join(name),
            real: real.join(name),
        };
        move_to_free(&old.real, &new.real).map_err(|error| no(&error))?;
        // Everything that was known below it goes with it. An old path left here would allow whatever gets that name next.
        let known = self.read.iter_mut().chain(&mut self.selected).chain(&mut self.made);
        for place in known.chain(&mut self.folder) {
            place.moved(&old, &new);
        }
        Ok(into_text(new.shown))
    }
}

fn not_allowed(what: &str, path: &Path) -> No {
    ["not allowed to ", what, ": ", &path.display().to_string()].concat()
}

/// `path` as a whole path in which nothing leads back up, and no name has a stream.
///
/// # Errors
///
/// When it is something else.
fn plain(path: &str) -> Result<PathBuf, No> {
    let whole = Path::new(path);
    let fits = whole.is_absolute()
        && whole.components().all(|part| match part {
            Component::Prefix(_) | Component::RootDir => true,
            Component::Normal(name) => !name
                .as_encoded_bytes()
                .iter()
                .any(|byte| matches!(byte, b':' | b'/' | 0)),
            Component::CurDir | Component::ParentDir => false,
        });
    if fits {
        Ok(whole.components().collect())
    } else {
        Err(["not a whole path: ", path].concat())
    }
}

/// Whether `name` can be the name of a file here. The real path goes past Windows' own look at it.
///
/// # Errors
///
/// When it can't.
fn is_name(name: &OsStr) -> Result<(), No> {
    let text = name.to_str().unwrap_or("");
    let wrong = |c: char| c.is_control() || "<>:\"/\\|?*".contains(c);
    if text.is_empty()
        || text.len() > 255
        || text.contains(wrong)
        || text.ends_with(['.', ' '])
        || text == ".."
        || is_device(text)
    {
        return Err(["not a name: ", text].concat());
    }
    Ok(())
}

/// Whether the two paths are the same, whatever the case of their letters.
fn same(one: &Path, other: &Path) -> bool {
    one.components().count() == other.components().count() && within(one, other)
}

/// Whether `path` is `folder` or below it.
fn within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    let alike = |one: &OsStr, other: &OsStr| {
        one == other
            || matches!((one.to_str(), other.to_str()), (Some(one), Some(other)) if one.to_lowercase() == other.to_lowercase())
    };
    folder
        .components()
        .all(|part| parts.next().is_some_and(|own| alike(own.as_os_str(), part.as_os_str())))
}

/// Moves `from` to `to`, if nothing is there.
///
/// # Errors
///
/// When something is, or Windows can't.
pub(crate) fn move_to_free(from: &Path, to: &Path) -> io::Result<()> {
    let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both end with a zero and live until the call returns.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) }.map_err(io::Error::from)
}
