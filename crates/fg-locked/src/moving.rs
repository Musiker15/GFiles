//! Copies a folder into a locked one and back. Neither needs `WinFsp`.

use crate::content::BLOCK;
use crate::tree::{Item, Tree};
use crate::{Error, tree};
use glint_model::paths::into_text;
use std::fs::{self, File, FileTimes};
use std::io::{self, Read, Write};
use std::os::windows::fs::{FileTimesExt, MetadataExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{ERROR_FILENAME_EXCED_RANGE, ERROR_INVALID_PARAMETER};
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, FILE_WRITE_ATTRIBUTES, SetFileAttributesW};
use windows::core::HSTRING;

/// How much is copied at once.
const STEP: usize = 32 * BLOCK;

/// How far a copy is, and what it left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// How many files are copied.
    pub files: u64,
    /// How many bytes these had.
    pub bytes: u64,
    /// What stayed behind: links, which a locked folder can't have, or what GFiles can't read in a locked one.
    pub left_out: Vec<String>,
    /// Files whose other data streams stayed behind, beside where they were downloaded from.
    pub streams: Vec<String>,
}

/// One copy.
struct Copy<'a> {
    tree: &'a Tree,
    moved: Moved,
    says: &'a dyn Fn(&Moved),
    stop: &'a AtomicBool,
}

impl Tree {
    /// Copies all that is in the folder `from` into this one, reads each file back and compares it.
    ///
    /// # Errors
    ///
    /// When a file can't be read or written, or a name is too long. What is copied by then stays.
    pub fn take_in(&self, from: &Path, says: &dyn Fn(&Moved), stop: &AtomicBool) -> Result<Moved, Error> {
        let mut copy = Copy {
            tree: self,
            moved: Moved::default(),
            says,
            stop,
        };
        copy.folder_in(&fs::canonicalize(from)?, "")?;
        Ok(copy.moved)
    }

    /// Copies all that is in this folder into the folder `to`, as it was before it was encrypted, and compares each file.
    ///
    /// # Errors
    ///
    /// When a file can't be read or written. What is copied by then stays.
    pub fn take_out(&self, to: &Path, says: &dyn Fn(&Moved), stop: &AtomicBool) -> Result<Moved, Error> {
        let mut copy = Copy {
            tree: self,
            moved: Moved::default(),
            says,
            stop,
        };
        copy.folder_out(self.root(), &fs::canonicalize(to)?)?;
        copy.moved.left_out.extend(self.beside()?.iter().map(into_text));
        Ok(copy.moved)
    }

    /// Something in the folder `plain` that this one doesn't have, or has with another size or time: it was changed
    /// since [`Self::take_in`] or [`Self::take_out`]. Links don't count.
    ///
    /// # Errors
    ///
    /// When one of the two can't be read.
    pub fn lacks(&self, plain: &Path) -> Result<Option<String>, Error> {
        self.lacks_in(&fs::canonicalize(plain)?, "")
    }

    /// [`Self::lacks`] for the folder `from`, which is `to` in this one.
    ///
    /// # Errors
    ///
    /// As there.
    fn lacks_in(&self, from: &Path, to: &str) -> Result<Option<String>, Error> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let path = entry.path();
            let facts = fs::symlink_metadata(&path)?;
            if facts.is_symlink() {
                continue;
            }
            let name = entry.file_name().into_string();
            let there = name.map(|name| format!(r"{to}\{name}")).unwrap_or_default();
            let Ok(item) = self.find(&there).and_then(Item::now) else {
                return Ok(Some(into_text(&path)));
            };
            if facts.is_dir() != item.is_folder() || !facts.is_dir() && !is_same(&item, &facts) {
                return Ok(Some(into_text(&path)));
            }
            if facts.is_dir()
                && let Some(other) = self.lacks_in(&path, &there)?
            {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// Something in this one that the folder `plain` doesn't have, or has with another size or time. What GFiles can't
    /// read counts too, as nobody can say what it is.
    ///
    /// # Errors
    ///
    /// When one of the two can't be read.
    pub fn is_missing_in(&self, plain: &Path) -> Result<Option<String>, Error> {
        if let Some(strange) = self.beside()?.first() {
            return Ok(Some(into_text(strange)));
        }
        self.missing_in(self.root(), plain)
    }

    /// [`Self::is_missing_in`] for the encrypted folder `from`, which is `to` outside.
    ///
    /// # Errors
    ///
    /// As there.
    fn missing_in(&self, from: &Path, to: &Path) -> Result<Option<String>, Error> {
        let mut strange = Vec::new();
        let all = self.list_all(from, &mut strange)?;
        if let Some(strange) = strange.first() {
            return Ok(Some(into_text(strange)));
        }
        for item in all {
            let (there, item) = (to.join(&item.name), item.now()?);
            let is_there = fs::symlink_metadata(&there)
                .is_ok_and(|facts| facts.is_dir() == item.is_folder() && (facts.is_dir() || is_same(&item, &facts)));
            if !is_there {
                return Ok(Some(into_text(&there)));
            }
            if item.is_folder()
                && let Some(other) = self.missing_in(&item.real, &there)?
            {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }
}

/// Whether the file with `facts` has the size of `item` and was written when it was.
fn is_same(item: &Item, facts: &fs::Metadata) -> bool {
    item.size == facts.file_size() && item.written == facts.last_write_time()
}

impl Copy<'_> {
    /// Says how far it is, and whether to go on.
    ///
    /// # Errors
    ///
    /// When it was stopped.
    fn goes_on(&self) -> Result<(), Error> {
        (self.says)(&self.moved);
        if self.stop.load(Ordering::SeqCst) {
            return Err(Error::Stopped);
        }
        Ok(())
    }

    /// Copies what is in the folder `from` to `to` in the locked one.
    ///
    /// # Errors
    ///
    /// As [`Tree::take_in`].
    fn folder_in(&mut self, from: &Path, to: &str) -> Result<(), Error> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let path = entry.path();
            let facts = fs::symlink_metadata(&path)?;
            let Ok(name) = entry.file_name().into_string() else {
                return Err(Error::Name(into_text(&path)));
            };
            if facts.is_symlink() {
                self.moved.left_out.push(into_text(&path));
                continue;
            }
            if has_more(&path)? {
                self.moved.streams.push(into_text(&path));
            }
            let there = format!(r"{to}\{name}");
            let too_long = |error: io::Error| {
                if tree::is(&error, ERROR_FILENAME_EXCED_RANGE) {
                    Error::Name(into_text(&path))
                } else {
                    error.into()
                }
            };
            if facts.is_dir() {
                self.tree.create_folder(&there).map_err(too_long)?;
                self.folder_in(&path, &there)?;
            } else {
                self.file_in(&path, &there).map_err(|error| match error {
                    Error::Io(error) => too_long(error),
                    other => other,
                })?;
            }
            let item = self.tree.find(&there)?;
            dress(&item.real, facts.file_attributes(), &times(&facts))?;
        }
        Ok(())
    }

    /// Copies the file `from` to `to` in the locked folder, and reads it back.
    ///
    /// # Errors
    ///
    /// As [`Tree::take_in`].
    fn file_in(&mut self, from: &Path, to: &str) -> Result<(), Error> {
        let (mut file, mut content) = (File::open(from)?, self.tree.create(to)?);
        let (mut part, mut at) = (vec![0; STEP], 0);
        loop {
            self.goes_on()?;
            let count = fill(&mut file, &mut part)?;
            if count == 0 {
                break;
            }
            content.write(at, &part[..count])?;
            at += count as u64;
            self.moved.bytes += count as u64;
        }
        content.file().sync_all()?;
        // Whoever deletes the original has to be sure of this one.
        let content = self.tree.content(&self.tree.find(to)?)?;
        let (mut file, mut there, mut at) = (File::open(from)?, vec![0; STEP], 0);
        loop {
            self.goes_on()?;
            let count = fill(&mut file, &mut part)?;
            if content.read(at, &mut there)? != count || part[..count] != there[..count] {
                return Err(Error::Differs(into_text(from)));
            }
            if count == 0 {
                break;
            }
            at += count as u64;
        }
        self.moved.files += 1;
        Ok(())
    }

    /// Copies what is in the encrypted folder `from` to `to`.
    ///
    /// # Errors
    ///
    /// As [`Tree::take_out`].
    fn folder_out(&mut self, from: &Path, to: &Path) -> Result<(), Error> {
        let mut strange = Vec::new();
        let all = self.tree.list_all(from, &mut strange)?;
        self.moved.left_out.extend(strange.iter().map(into_text));
        for item in all {
            let (there, item) = (to.join(&item.name), item.now()?);
            if item.is_folder() {
                fs::create_dir(&there)?;
                self.folder_out(&item.real, &there)?;
            } else {
                self.file_out(&item, &there)?;
            }
            let times = [item.created, item.accessed, item.written].map(time);
            dress(&there, item.attributes, &times)?;
        }
        Ok(())
    }

    /// Copies `item` to `to`, and reads it back.
    ///
    /// # Errors
    ///
    /// As [`Tree::take_out`].
    fn file_out(&mut self, item: &Item, to: &Path) -> Result<(), Error> {
        let content = self.tree.content(item)?;
        let mut file = File::create_new(to)?;
        let (mut part, mut at) = (vec![0; STEP], 0);
        loop {
            self.goes_on()?;
            let count = content.read(at, &mut part)?;
            if count == 0 {
                break;
            }
            file.write_all(&part[..count])?;
            at += count as u64;
            self.moved.bytes += count as u64;
        }
        file.sync_all()?;
        drop(file);
        let (mut file, mut there, mut at) = (File::open(to)?, vec![0; STEP], 0);
        loop {
            self.goes_on()?;
            let count = fill(&mut file, &mut there)?;
            if content.read(at, &mut part)? != count || part[..count] != there[..count] {
                return Err(Error::Differs(into_text(to)));
            }
            if count == 0 {
                break;
            }
            at += count as u64;
        }
        self.moved.files += 1;
        Ok(())
    }
}

/// Whether something at `path` is kept beside its content, but for where it was downloaded from.
///
/// # Errors
///
/// When Windows can't say.
fn has_more(path: &Path) -> io::Result<bool> {
    let streams = match glint_win::files::streams(path) {
        // This kind of disk has none.
        Err(error) if tree::is(&error, ERROR_INVALID_PARAMETER) => return Ok(false),
        other => other?,
    };
    Ok(streams
        .iter()
        .any(|stream| stream.size > 0 && stream.name != "::$DATA" && stream.name != ":Zone.Identifier:$DATA"))
}

/// Reads until `out` is full or the file ends.
///
/// # Errors
///
/// When it can't be read.
fn fill(file: &mut File, out: &mut [u8]) -> io::Result<usize> {
    let mut done = 0;
    while done < out.len() {
        match file.read(&mut out[done..]) {
            Ok(0) => break,
            Ok(count) => done += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(done)
}

/// When a file was made, read and written.
type Times = [Option<SystemTime>; 3];

fn times(facts: &fs::Metadata) -> Times {
    [facts.created().ok(), facts.accessed().ok(), facts.modified().ok()]
}

/// `ticks` of Windows' clock as Rust has it.
fn time(ticks: u64) -> Option<SystemTime> {
    let begin = SystemTime::UNIX_EPOCH.checked_sub(Duration::from_hours(3_234_576))?;
    begin.checked_add(Duration::from_nanos_u128(u128::from(ticks) * 100))
}

/// Gives the file or folder `path` its times and attributes.
///
/// # Errors
///
/// When Windows can't.
fn dress(path: &Path, attributes: u32, [created, accessed, written]: &Times) -> io::Result<()> {
    let mut times = FileTimes::new();
    if let Some(created) = created {
        times = times.set_created(*created);
    }
    if let Some(accessed) = accessed {
        times = times.set_accessed(*accessed);
    }
    if let Some(written) = written {
        times = times.set_modified(*written);
    }
    tree::facts_of(path, FILE_WRITE_ATTRIBUTES.0)?.set_times(times)?;
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: the text ends with a zero.
    unsafe { SetFileAttributesW(&path, FILE_FLAGS_AND_ATTRIBUTES(tree::shown(attributes))) }?;
    Ok(())
}
