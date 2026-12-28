//! What a job writes down as it goes, so that it can go on after a crash or a restart: what goes where, the answers
//! about names that are taken, and the files that are under way and done. A file for each job, which only grows and which
//! is deleted when the job ends. One line is one thing said. A last line that was cut off counts as never written.

use super::{Answer, JobKind};
use glint_model::format::now_ms;
use glint_win::time::booted_ms;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};

/// What ends the name of a log.
pub(super) const ENDING: &str = "copylog";

/// The version of what is written. A log with a later one is left to the program that wrote it.
const VERSION: u32 = 1;

/// How far two times that Windows was started at may be apart and still be one: the clock is set right now and then.
const ONE_START: i64 = 10_000;

/// How long before Windows stopped a copy may have been written and still not be on the disk whole.
const NOT_YET_ON_DISK: i64 = 10 * 60 * 1000;

/// A path as it is written: as text, or as its UTF-16 units where it has an unpaired surrogate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Written {
    Text(String),
    Units(Vec<u16>),
}

impl From<&Path> for Written {
    fn from(path: &Path) -> Self {
        path.to_str().map_or_else(
            || Self::Units(path.as_os_str().encode_wide().collect()),
            |text| Self::Text(text.into()),
        )
    }
}

impl From<&PathBuf> for Written {
    fn from(path: &PathBuf) -> Self {
        path.as_path().into()
    }
}

impl From<Written> for PathBuf {
    fn from(path: Written) -> Self {
        match path {
            Written::Text(text) => text.into(),
            Written::Units(units) => OsString::from_wide(&units).into(),
        }
    }
}

/// What a job is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Head {
    version: u32,
    /// Whether it moves.
    moves: bool,
    pub(super) verify: bool,
    pub(super) taken_over: bool,
    sources: Vec<Written>,
    dest: Written,
    /// Folders of the job, each with the serial number of the volume it is on.
    places: Vec<(Written, u32)>,
}

impl Head {
    pub(super) fn new(
        kind: JobKind,
        (verify, taken_over): (bool, bool),
        sources: &[PathBuf],
        dest: &Path,
        places: &[(PathBuf, u32)],
    ) -> Self {
        Self {
            version: VERSION,
            moves: kind == JobKind::Move,
            verify,
            taken_over,
            sources: sources.iter().map(Written::from).collect(),
            dest: dest.into(),
            places: places.iter().map(|(place, serial)| (place.into(), *serial)).collect(),
        }
    }

    pub(super) fn kind(&self) -> JobKind {
        if self.moves { JobKind::Move } else { JobKind::Copy }
    }

    pub(super) fn sources(&self) -> Vec<PathBuf> {
        self.sources.iter().cloned().map(PathBuf::from).collect()
    }

    pub(super) fn dest(&self) -> PathBuf {
        self.dest.clone().into()
    }

    pub(super) fn places(&self) -> impl Iterator<Item = (PathBuf, u32)> {
        self.places
            .iter()
            .cloned()
            .map(|(place, serial)| (place.into(), serial))
    }
}

/// One thing said.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "lowercase")]
pub(super) enum Line {
    /// What the job is. The first line, and only that one.
    Job(Head),
    /// The job is worked on from now on, by Windows as it was started at `boot`.
    Runs { boot: i64, at: i64 },
    /// The answer for every name that is taken.
    Always { answer: String },
    /// The file `from` isn't copied, or goes to `to` and takes the place of the file there, which had this size and date.
    Named {
        from: Written,
        to: Option<Written>,
        replaces: Option<(u64, i64)>,
    },
    /// Every name is settled, and copying begins.
    Settled { files: u64, bytes: u64 },
    /// `from` is being copied to `to`, under the name `beside` until it is whole.
    Begin {
        from: Written,
        to: Written,
        beside: Option<Written>,
        at: i64,
    },
    /// `from`, as it was then, is copied to `to`.
    Done(DoneLine),
    /// `from` is where it was: it couldn't be copied or renamed.
    Not { from: Written },
    /// `from` is being renamed to `to`.
    Rename { from: Written, to: Written },
    /// The originals go from now on.
    Removing,
    /// A drive of the job isn't there any more.
    Lost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct DoneLine {
    pub(super) from: Written,
    pub(super) to: Written,
    pub(super) size: u64,
    pub(super) modified: i64,
    /// Whether it took the place of a file, and the number `from` had then.
    pub(super) replaced: bool,
    pub(super) number: Option<u64>,
    pub(super) at: i64,
}

/// The log of a job that is worked on or that waits. Nobody else can write to it or take it on, until the process ends.
#[derive(Debug)]
pub(super) struct Log {
    path: PathBuf,
    /// The folders of its job, each with the serial number of its volume.
    places: Vec<(PathBuf, u32)>,
    /// None once it has ended, or when it couldn't be written.
    file: Mutex<Option<File>>,
    /// Whether there is a file, for those that can't wait until it is written.
    kept: AtomicBool,
}

/// Opens the log at `path` for this process alone. It can be deleted while it is open.
///
/// # Errors
///
/// When it can't be opened, as when another process has it.
fn open(path: &Path, new: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(new)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0)
        .open(path)
}

impl Log {
    /// A log in `folder` for the job that `head` tells of.
    ///
    /// # Errors
    ///
    /// When it can't be written there.
    pub(super) fn begin(folder: &Path, head: Head) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        std::fs::create_dir_all(folder)?;
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        // They sort by when they were made.
        let path = folder.join(format!("{}-{}-{number}.{ENDING}", now_ms(), std::process::id()));
        let mut file = open(&path, true)?;
        let places = head.places().collect();
        let written = file
            .write_all(&in_lines(&[Line::Job(head), runs_now()]))
            .and_then(|()| file.sync_data());
        if let Err(error) = written {
            crate::fsx::tidy(std::fs::remove_file(&path));
            return Err(error);
        }
        Ok(Self::of(path, places, file))
    }

    fn of(path: PathBuf, places: Vec<(PathBuf, u32)>, file: File) -> Self {
        Self {
            path,
            places,
            file: Mutex::new(Some(file)),
            kept: AtomicBool::new(true),
        }
    }

    /// The folders of its job, each with the serial number of the volume it was on.
    pub(super) fn places(&self) -> &[(PathBuf, u32)] {
        &self.places
    }

    fn file(&self) -> MutexGuard<'_, Option<File>> {
        self.file.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes `lines`, together and in order. When that fails, the log is given up: one with a gap says too little.
    pub(super) fn say(&self, lines: &[Line]) {
        if lines.is_empty() {
            return;
        }
        let bytes = in_lines(lines);
        let mut file = self.file();
        if file.as_mut().is_some_and(|file| file.write_all(&bytes).is_err()) {
            self.drop_file(&mut file);
        }
    }

    /// Whether it is written, as it is until the job has ended.
    pub(super) fn is_kept(&self) -> bool {
        self.kept.load(Ordering::SeqCst)
    }

    /// Waits until all that was said is on the disk.
    pub(super) fn settle(&self) {
        if let Some(file) = self.file().as_ref() {
            crate::fsx::tidy(file.sync_data());
        }
    }

    /// The job has ended, and its log goes.
    pub(super) fn end(&self) {
        let mut file = self.file();
        if file.is_some() {
            self.drop_file(&mut file);
        }
    }

    fn drop_file(&self, file: &mut Option<File>) {
        self.kept.store(false, Ordering::SeqCst);
        crate::fsx::tidy(std::fs::remove_file(&self.path));
        *file = None;
    }

    /// What it says by now, for a job that waits once more to go on. None when it has ended.
    pub(super) fn look_back(&self) -> Option<Before> {
        let mut file = self.file();
        let file = file.as_mut()?;
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(0)).ok()?;
        file.read_to_end(&mut bytes).ok()?;
        match Before::read(&bytes, booted_ms()) {
            Found::Job(before) => Some(*before),
            Found::Later | Found::Nothing => None,
        }
    }

    /// The log at `path`, and what it says. None when another process has it, a later version wrote it, or it doesn't
    /// even say what the job is, which is deleted.
    pub(super) fn take(path: &Path) -> Option<(Self, Before)> {
        let mut file = open(path, false).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        match Before::read(&bytes, booted_ms()) {
            Found::Job(before) => {
                // What comes next must not be joined to a line that was cut off.
                file.set_len(before.length).ok()?;
                file.seek(SeekFrom::End(0)).ok()?;
                let log = Self::of(path.to_path_buf(), before.head.places().collect(), file);
                Some((log, *before))
            }
            Found::Later => None,
            Found::Nothing => {
                crate::fsx::tidy(std::fs::remove_file(path));
                None
            }
        }
    }
}

/// The line that says that the job is worked on from now on.
pub(super) fn runs_now() -> Line {
    Line::Runs {
        boot: booted_ms(),
        at: now_ms(),
    }
}

fn in_lines(lines: &[Line]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(lines.len() * 256);
    for line in lines {
        // Text and numbers can always be written.
        if serde_json::to_writer(&mut bytes, line).is_ok() {
            bytes.push(b'\n');
        }
    }
    bytes
}

/// A file that was being copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Begun {
    pub(super) to: PathBuf,
    /// The name its copy had until it was whole.
    pub(super) beside: Option<PathBuf>,
    pub(super) at: i64,
}

/// A file that was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copied {
    pub(super) to: PathBuf,
    /// The size of the original and when it was changed, as it was copied.
    pub(super) was: (u64, i64),
    pub(super) replaced: bool,
    pub(super) number: Option<u64>,
    /// Whether its copy may not have reached the disk whole. A move doubts all: it deletes their originals.
    pub(super) in_doubt: bool,
    at: i64,
}

/// Where a file goes that doesn't just go where it would.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub(super) to: PathBuf,
    /// The size and date of the file whose place it takes.
    pub(super) replaces: Option<(u64, i64)>,
}

/// How far a job had got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Before {
    pub(super) head: Head,
    pub(super) always: Option<Answer>,
    /// The files that don't just go where they would: not at all, or to another name, or in the place of a file.
    pub(super) named: HashMap<PathBuf, Option<Place>>,
    /// The files and bytes there were to copy, once copying had begun.
    pub(super) settled: Option<(u64, u64)>,
    pub(super) begun: HashMap<PathBuf, Begun>,
    pub(super) done: HashMap<PathBuf, Copied>,
    /// The items that were renamed, in their order.
    pub(super) renamed: Vec<(PathBuf, PathBuf)>,
    /// Whether the last thing said was that an item is being renamed.
    pub(super) renaming: bool,
    pub(super) removing: bool,
    /// When Windows was started, and when something was said last.
    boot: i64,
    at: i64,
    /// The bytes up to the end of the last whole line.
    length: u64,
}

/// What a file that should be a log holds.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Job(Box<Before>),
    /// Written by a later version.
    Later,
    Nothing,
}

impl Before {
    /// What the log with these `bytes` says, now that Windows runs since `boot`.
    fn read(bytes: &[u8], boot: i64) -> Found {
        let mut lines = bytes.split_inclusive(|&byte| byte == b'\n').map_while(|line| {
            let whole = line.strip_suffix(b"\n")?;
            Some((line.len() as u64, whole))
        });
        let Some((length, first)) = lines.next() else {
            return Found::Nothing;
        };
        let head = match serde_json::from_slice(first) {
            Ok(Line::Job(head)) if head.version <= VERSION => head,
            Ok(Line::Job(_)) => return Found::Later,
            _ => {
                #[derive(Deserialize)]
                struct Any {
                    version: u32,
                }
                return match serde_json::from_slice::<Any>(first) {
                    Ok(any) if any.version > VERSION => Found::Later,
                    _ => Found::Nothing,
                };
            }
        };
        let mut before = Self {
            head,
            always: None,
            named: HashMap::new(),
            settled: None,
            begun: HashMap::new(),
            done: HashMap::new(),
            renamed: Vec::new(),
            renaming: false,
            removing: false,
            boot,
            at: 0,
            length,
        };
        let mut first_run = true;
        for (length, line) in lines {
            // What follows a line that can't be read isn't believed either: Windows can leave zeros when it stops.
            let Ok(line) = serde_json::from_slice(line) else {
                break;
            };
            if first_run && let Line::Runs { boot, .. } = &line {
                before.boot = *boot;
                first_run = false;
            }
            before.hear(line);
            before.length += length;
        }
        before.started_at(boot);
        if before.head.moves {
            for copied in before.done.values_mut() {
                copied.in_doubt = true;
            }
        }
        Found::Job(Box::new(before))
    }

    /// Takes in one line.
    fn hear(&mut self, line: Line) {
        self.renaming = matches!(line, Line::Rename { .. });
        match line {
            Line::Job(_) => {}
            Line::Runs { boot, at } => {
                self.started_at(boot);
                self.at = at;
            }
            Line::Always { answer } => self.always = Answer::of(&answer),
            Line::Named { from, to, replaces } => {
                let from = PathBuf::from(from);
                // Whatever became of a copy before, it isn't what counts now.
                self.begun.remove(&from);
                self.done.remove(&from);
                let place = to.map(|to| Place {
                    to: to.into(),
                    replaces,
                });
                self.named.insert(from, place);
            }
            Line::Settled { files, bytes } => self.settled = Some((files, bytes)),
            Line::Begin { from, to, beside, at } => {
                let from = PathBuf::from(from);
                self.done.remove(&from);
                let begun = Begun {
                    to: to.into(),
                    beside: beside.map(PathBuf::from),
                    at,
                };
                self.begun.insert(from, begun);
                self.at = at;
            }
            Line::Done(done) => {
                let from = PathBuf::from(done.from);
                self.begun.remove(&from);
                let copied = Copied {
                    to: done.to.into(),
                    was: (done.size, done.modified),
                    replaced: done.replaced,
                    number: done.number,
                    in_doubt: false,
                    at: done.at,
                };
                self.done.insert(from, copied);
                self.at = done.at;
            }
            Line::Not { from } => {
                let from = PathBuf::from(from);
                self.begun.remove(&from);
                // It was said just before.
                self.renamed.pop_if(|(renamed, _)| *renamed == from);
            }
            Line::Rename { from, to } => self.renamed.push((from.into(), to.into())),
            Line::Removing => self.removing = true,
            Line::Lost => self.doubt_the_last(),
        }
    }

    /// Windows runs since `boot`. When that is another start than the last, copies made shortly before may not have
    /// reached the disk. They stay in doubt, also when the job goes on and is cut off once more.
    fn started_at(&mut self, boot: i64) {
        if boot.abs_diff(self.boot) > ONE_START.unsigned_abs() {
            self.doubt_the_last();
        }
        self.boot = boot;
    }

    /// Doubts the copies made shortly before the last thing said.
    fn doubt_the_last(&mut self) {
        let since = self.at.saturating_sub(NOT_YET_ON_DISK);
        for copied in self.done.values_mut() {
            copied.in_doubt |= copied.at >= since;
        }
    }
}

impl Answer {
    /// The answer called `name`, as the window and the log call it.
    pub(super) fn of(name: &str) -> Option<Self> {
        match name {
            "replace" => Some(Self::Replace),
            "newer" => Some(Self::Newer),
            "skip" => Some(Self::Skip),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Replace => "replace",
            Self::Newer => "newer",
            Self::Skip => "skip",
            Self::Both => "both",
        }
    }
}

#[cfg(test)]
mod tests;
