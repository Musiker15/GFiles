//! What is kept of the rules between two starts: `rules.json`, and what was done by itself in `rules-done.json`.

use crate::by_itself::Handled;
use crate::limits::is_same;
use crate::rule::Folder;
use glint_core::fsx::write_whole;
use glint_core::host::PathResolver;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// The file with all rules.
const RULES: &str = "rules.json";

/// The file with what was done by itself.
const DONE: &str = "rules-done.json";

/// What a [`DONE`] is called that can't be understood.
const BROKEN: &str = "rules-done.broken.json";

/// The folder with both. `None` when Windows doesn't say where a program keeps its data.
#[must_use]
pub fn folder() -> Option<PathBuf> {
    PathResolver.app_local_data_dir().ok()
}

/// The rules of all folders that have some.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    folders: Vec<Folder>,
    /// What this GFiles can't read, from a newer one perhaps. It is written back as it was.
    strange: Vec<serde_json::Value>,
}

impl Saved {
    /// Those kept in `place`.
    ///
    /// # Errors
    ///
    /// When there are some that can't be read: they aren't to be written over then.
    pub fn load(place: &Path) -> io::Result<Self> {
        let text = match fs::read(place.join(RULES)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut saved = Self::default();
        for one in serde_json::from_slice::<Vec<serde_json::Value>>(&text)? {
            match serde_json::from_value::<Folder>(one.clone()) {
                Ok(read) => saved.folders.push(read),
                Err(_) => saved.strange.push(one),
            }
        }
        Ok(saved)
    }

    /// Keeps them in `place`.
    ///
    /// # Errors
    ///
    /// When they can't be written.
    pub fn save(&self, place: &Path) -> io::Result<()> {
        fs::create_dir_all(place)?;
        let known = self.folders.iter().map(serde_json::to_value);
        let all: Vec<_> = known
            .chain(self.strange.iter().cloned().map(Ok))
            .collect::<Result<_, _>>()?;
        write_whole(&place.join(RULES), &serde_json::to_vec_pretty(&all)?)
    }

    /// The rules of `folder`, none at first.
    #[must_use]
    pub fn of(&self, folder: &Path) -> Folder {
        let own = self.folders.iter().find(|own| is_same(&own.folder, folder));
        own.cloned().unwrap_or_else(|| Folder {
            folder: folder.to_path_buf(),
            ..Folder::default()
        })
    }

    /// Whether there are rules for `folder` that this GFiles can't read.
    #[must_use]
    pub fn is_strange(&self, folder: &Path) -> bool {
        let of = |one: &serde_json::Value| {
            let own = one.get("folder").and_then(serde_json::Value::as_str);
            own.is_some_and(|own| is_same(Path::new(own), folder))
        };
        self.strange.iter().any(of)
    }

    /// Takes `new` for the rules of its folder. Without a rule the folder is forgotten.
    pub fn set(&mut self, new: Folder) {
        let at = self.folders.iter().position(|own| is_same(&own.folder, &new.folder));
        match at {
            Some(at) if new.rules.is_empty() => drop(self.folders.remove(at)),
            Some(at) => self.folders.splice(at..=at, [new]).for_each(drop),
            None if new.rules.is_empty() => {}
            None => self.folders.push(new),
        }
    }

    /// The folders whose rules run by themselves.
    pub fn by_themselves(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter().filter(|folder| folder.by_itself)
    }
}

/// Holds what is kept in `place` for one change, as every window of GFiles is a process of its own.
///
/// # Errors
///
/// When the lock can't be made.
fn alone(place: &Path) -> io::Result<File> {
    fs::create_dir_all(place)?;
    let lock = at_file(&place.join("rules.lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// The file of a lock, made where there is none.
///
/// # Errors
///
/// When it can't be opened.
fn at_file(path: &Path) -> io::Result<File> {
    File::options().create(true).truncate(false).write(true).open(path)
}

/// Someone is at the rules, in any window of GFiles: none runs by itself for as long as this is there.
#[derive(Debug)]
pub struct AtThem {
    _lock: File,
}

impl AtThem {
    /// Begins.
    ///
    /// # Errors
    ///
    /// When the lock can't be made.
    pub fn begin(place: &Path) -> io::Result<Self> {
        fs::create_dir_all(place)?;
        let lock = at_file(&place.join("rules-open.lock"))?;
        // Several can be, and whoever looks whether there is one is done at once.
        lock.lock_shared()?;
        Ok(Self { _lock: lock })
    }

    /// Whether someone is, or may be: when Windows doesn't say so, none is to run either.
    #[must_use]
    pub fn is_any(place: &Path) -> bool {
        match at_file(&place.join("rules-open.lock")) {
            Ok(lock) => lock.try_lock().is_err(),
            // Without the folder there are no rules either.
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        }
    }
}

impl Saved {
    /// Takes `new` for the rules of its folder, which were `before`, and keeps them in `place`. Those of other folders
    /// stay as they are there now, whichever window changed them. When another one changed these since, nothing is
    /// written, and those that hold now come back.
    ///
    /// # Errors
    ///
    /// When those that are there can't be read, or these can't be written.
    pub fn change(place: &Path, before: &Folder, new: Folder) -> io::Result<Option<Folder>> {
        let _alone = alone(place)?;
        let mut saved = Self::load(place)?;
        let now = saved.of(&new.folder);
        // Without a rule nothing is kept, so its switches say nothing.
        let are_same = now == *before || (now.rules.is_empty() && before.rules.is_empty());
        if !are_same || saved.is_strange(&new.folder) {
            return Ok(Some(now));
        }
        saved.set(new);
        saved.save(place)?;
        Ok(None)
    }
}

impl Handled {
    /// Changes what is kept in `place`.
    ///
    /// # Errors
    ///
    /// When it can't be read or written.
    pub fn change(place: &Path, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        let _alone = alone(place)?;
        let mut handled = Self::load(place)?;
        change(&mut handled);
        handled.save(place)
    }

    /// What was kept in `place`. A file that makes no sense is put aside: nothing is known then.
    ///
    /// # Errors
    ///
    /// When Windows doesn't let it be read now. It is still there then, and isn't to be written over.
    pub fn load(place: &Path) -> io::Result<Self> {
        let path = place.join(DONE);
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        if let Ok(handled) = serde_json::from_slice(&text) {
            return Ok(handled);
        }
        fs::rename(&path, place.join(BROKEN))?;
        Ok(Self::default())
    }

    /// Keeps it in `place`.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn save(&self, place: &Path) -> io::Result<()> {
        fs::create_dir_all(place)?;
        write_whole(&place.join(DONE), &serde_json::to_vec(self)?)
    }
}
