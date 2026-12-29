//! What rules that run by themselves leave alone.

use crate::files::File;
use crate::limits::{is_in, is_same};
use crate::plan::{Becomes, Step};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a file has to stay as it is before a rule takes it.
pub const QUIET: Duration = Duration::from_secs(30);

/// How many files [`Handled`] knows. The oldest go first.
const MOST: usize = 10_000;

/// `ERROR_SHARING_VIOLATION`: a program has the file open.
const IN_USE: i32 = 32;

/// Since when each file of a folder is as it is.
#[derive(Debug, Default)]
pub struct Settling {
    seen: HashMap<PathBuf, (File, Instant)>,
}

impl Settling {
    /// Those of `files`, all that the folder has at `now`, that are as they were [`QUIET`] ago. One that is seen for the
    /// first time isn't, whatever its date says: it may still be written.
    pub fn quiet(&mut self, files: &[File], now: Instant) -> Vec<File> {
        let mut seen = HashMap::with_capacity(files.len());
        let mut quiet = Vec::new();
        for file in files {
            let before = self.seen.remove(&file.path).filter(|(before, _)| before == file);
            let since = before.map_or(now, |(_, since)| since);
            if now.saturating_duration_since(since) >= QUIET {
                quiet.push(file.clone());
            }
            seen.insert(file.path.clone(), (file.clone(), since));
        }
        self.seen = seen;
        quiet
    }
}

/// Whether no program has the file at `path` open, so that it can be moved without anyone losing it. A program must not
/// run either: Windows lets others read it then.
#[must_use]
pub fn is_free(path: &Path) -> bool {
    const RUNS: [&str; 5] = ["exe", "dll", "msi", "scr", "com"];
    let extension = path.extension().and_then(|extension| extension.to_str());
    let runs = extension.is_some_and(|own| RUNS.iter().any(|one| own.eq_ignore_ascii_case(one)));
    if OpenOptions::new().read(true).share_mode(0).open(path).is_err() {
        return false;
    }
    match OpenOptions::new().write(runs).read(true).open(path) {
        // One that nobody may write to is no reason: this is about who has it open.
        Err(error) => error.kind() == io::ErrorKind::PermissionDenied && error.raw_os_error() != Some(IN_USE),
        Ok(_) => true,
    }
}

/// What was done with files, so that rules that run by themselves don't do it again: not to a file that someone put back
/// or wanted to stay, and not to one that has its name from a rule already.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Handled {
    files: Vec<Done>,
}

/// A file that a rule took.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Done {
    /// Where it was.
    was: PathBuf,
    size: u64,
    modified: i64,
    /// Where it went. `None` for the Recycle Bin, and once it was put back.
    is: Option<PathBuf>,
    /// The rules changed since, so where it went it is a file like others.
    #[serde(default)]
    anew: bool,
}

impl Done {
    fn new(file: &File, is: Option<PathBuf>) -> Self {
        Self {
            was: file.path.clone(),
            size: file.size,
            modified: file.modified,
            is,
            anew: false,
        }
    }

    /// Whether `file` is this one, back where it was. Some drives only know the time to two seconds.
    fn is_back(&self, file: &File) -> bool {
        self.was == file.path && self.size == file.size && self.modified.abs_diff(file.modified) <= 2000
    }
}

impl Handled {
    /// Remembers `steps`, which were done.
    pub fn add(&mut self, steps: &[Step]) {
        let done = steps.iter().map(|step| {
            let is = match &step.becomes {
                Becomes::At(place) => Some(place.clone()),
                Becomes::Recycled | Becomes::Stays(_) => None,
            };
            Done::new(&step.file, is)
        });
        self.put(done.collect());
    }

    /// Remembers that someone wants `files` to stay as they are.
    pub fn leave(&mut self, files: &[File]) {
        self.put(files.iter().map(|file| Done::new(file, None)).collect());
    }

    /// All of `new` is kept, and of the rest as much as there is room for. Another file of the same name may have gone
    /// before, and is still where it went: that one stays known, too.
    fn put(&mut self, new: Vec<Done>) {
        let was: HashSet<&PathBuf> = new.iter().map(|done| &done.was).collect();
        self.files
            .retain(|done| !was.contains(&done.was) || done.is.as_ref().is_some_and(|place| !is_gone(place)));
        let room = MOST.max(new.len());
        self.files.extend(new);
        self.files.drain(..self.files.len().saturating_sub(room));
    }

    /// The rules of `folder` changed: what they made of a file before doesn't keep it from the new ones. What someone put
    /// back still stays.
    pub fn rules_changed(&mut self, folder: &Path) {
        for done in self.files.iter_mut().filter(|done| is_in(&done.was, folder)) {
            done.anew = true;
        }
    }

    /// Takes in that `files`, found where rules took them from, were put back: it holds from now on, whatever comes to
    /// the place they had.
    pub fn were_put_back(&mut self, files: &[File]) {
        for file in files {
            for done in self.files.iter_mut().filter(|done| done.is_back(file)) {
                done.is = None;
            }
        }
    }

    /// What of `files`, those of `folder`, stays by what was done before.
    #[must_use]
    pub fn known(&self, files: &[File], folder: &Path) -> Known {
        let mut was: HashMap<&Path, Vec<&Done>> = HashMap::new();
        let mut is: HashSet<&Path> = HashSet::new();
        for done in &self.files {
            was.entry(&done.was).or_default().push(done);
            if let Some(place) = done.is.as_deref().filter(|_| !done.anew && is_in(&done.was, folder)) {
                is.insert(place);
            }
        }
        let mut known = Known::default();
        for file in files {
            let back = was.get(file.path.as_path()).into_iter().flatten();
            // The same file, unpacked or copied here once more while the first is still where it went, is another one.
            // One that only got other letters is still there for Windows, whichever it has.
            let gone = |done: &&&Done| {
                let went = |place: &PathBuf| is_gone(place) || is_same(place, &file.path);
                done.is_back(file) && done.is.as_ref().is_none_or(went)
            };
            if let Some(done) = back.into_iter().find(gone) {
                known.stay.insert(file.path.clone());
                if done.is.is_some() {
                    known.back.push(file.clone());
                }
            } else if is.contains(file.path.as_path()) {
                known.stay.insert(file.path.clone());
            }
        }
        known
    }
}

/// What [`Handled`] knows of some files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// Those that rules leave alone when they run by themselves.
    pub stay: HashSet<PathBuf>,
    /// Those that someone put back since the last look, for [`Handled::were_put_back`].
    pub back: Vec<File>,
}

fn is_gone(path: &Path) -> bool {
    matches!(path.symlink_metadata(), Err(error) if error.kind() == io::ErrorKind::NotFound)
}
