//! The running index: one worker per NTFS drive reads the MFT or loads the last snapshot, catches up
//! with the journal, then follows it. The engine also answers the app's requests.

#![forbid(unsafe_code)]

use crate::filetime;
use crate::history::History;
#[cfg(test)]
use crate::history::Paths;
use crate::proto::{UsageSummary, VolumeState, VolumeStatus};
use crate::tree::Tree;
use crate::volume;
use crate::win;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod away;
mod follow;
mod leave;
mod log;
mod marks;
mod queries;
mod stop;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_leave;
#[cfg(test)]
mod tests_own;
mod watch;

pub(crate) use log::Log;
pub(crate) use stop::Stop;

#[cfg(test)]
pub(crate) use marks::encode_marks;
#[cfg(any(test, fuzzing))]
pub(crate) use marks::{read_marks, read_tags};
pub(crate) use queries::collect_hits;

/// The error a write gets when the client has gone; the pipe server doesn't log it.
const ERROR_BROKEN_PIPE: i32 = windows::Win32::Foundation::ERROR_BROKEN_PIPE.0.cast_signed();

/// The wait after a panic. The same data can cause another one, and reading a whole drive is slow.
const RETRY_AFTER_PANIC: Duration = Duration::from_mins(10);

/// Results per frame.
const BATCH: usize = 4096;

/// Cap on hits for a search with no limit, more than any list can show.
pub(crate) const MAX_HITS: usize = 500_000;

/// Drives and folders one search scans at most. Each is a pass over every name on its drive, so a request naming
/// thousands would keep the service busy. The rest are answered as not indexed, like a drive still being read,
/// and the app searches them with fd.
const MAX_TARGETS: usize = 64;

/// Disk-usage maps go at most this deep, far more than a screen can show.
const MAX_USAGE_DEPTH: u32 = 32;

/// Disk-usage maps hold at most this many items.
const MAX_USAGE_ITEMS: usize = 500_000;

/// Events a history request gets at most.
const MAX_HISTORY: usize = 10_000;

/// The time now, in Unix milliseconds. A time before 1970 or past the `i64` range reads as 0, the
/// same rule `glint_model::format::now_ms` follows.
pub(crate) fn now_ms() -> i64 {
    ms_of(SystemTime::now().duration_since(UNIX_EPOCH).ok())
}

/// `elapsed` since 1970 as Unix milliseconds, 0 when there is none (a clock before 1970) or it is past
/// what an `i64` holds.
fn ms_of(elapsed: Option<Duration>) -> i64 {
    elapsed
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

/// The day `ms` (Unix ms) falls on in the local time zone, counted from 1601.
/// Growth marks are taken one per local day.
fn local_day(ms: i64) -> i64 {
    let utc = filetime::from_unix_ms(ms);
    win::local_file_time(utc).unwrap_or(utc) / 864_000_000_000
}

/// Whether the service reads the marks a record doesn't show (`far.rs`).
///
/// The read opens each item by its file reference (`OpenFileById`), never by a path. The service runs as
/// LocalSystem, and an account that can write a folder could swap part of a path for a link and redirect the
/// open, even to another computer. A reference walks no path, and links are not followed.
const FAR_READS: bool = true;

/// Merges counts from several drives, as [`crate::tree::counted_names`] counts: names alike in any case are one,
/// spelled as most of their items spell it; most used first, then by name.
fn merged(counts: impl Iterator<Item = (String, u64)>) -> Vec<(String, u64)> {
    let counts: Vec<(String, u64)> = counts.collect();
    crate::tree::counted_names(counts.iter().map(|(name, count)| (name.as_str(), *count)))
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// A map's frame, its items as of a mark (when asked), and its summary.
type MapAnswer = (Vec<u8>, Option<Vec<u8>>, UsageSummary);

/// Why the index can't answer about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum FolderError {
    #[error("Not a folder on a local drive")]
    NotLocal,
    #[error("This drive isn't indexed")]
    DriveNotIndexed,
    #[error("This folder isn't in the index")]
    NotThere,
    #[error("Not a folder")]
    NotAFolder,
    #[error("Some marks here are still being read")]
    MarksPending,
}

/// One drive's index and its status.
struct Slot {
    letter: char,
    tree: RwLock<Tree>,
    ready: AtomicBool,
    status: Mutex<VolumeStatus>,
    /// Renames, moves and deletions. Lock order: before `tree` when both are held.
    history: Mutex<History>,
    /// The serial of the drive whose saved history was read. It is read once, so it survives a new read of the disk.
    history_of: Mutex<Option<u64>>,
    /// The tree's counts and when they were computed.
    counted: Mutex<Option<(Instant, crate::tree::TreeStats)>>,
    /// True while `Engine::save` holds `tree.read()`, so `far_round` doesn't take `tree.write()`
    /// and starve concurrent queries on the `SRWLock`.
    saving: AtomicBool,
    /// When an unreadable record was last logged. At most one is logged per [`UNREADABLE_EVERY`],
    /// because an unreadable record can be named again with every change.
    unreadable_logged: Mutex<Option<Instant>>,
    /// Whether Windows wants the drive back. Whatever opens something on it holds it.
    drive: Arc<leave::Drive>,
}

/// How often a drive logs a journal record that couldn't be read.
const UNREADABLE_EVERY: Duration = Duration::from_secs(3600);

/// How long cached tree counts are reused. Counting visits every record under the tree lock, and the app asks
/// for the status before filtered searches and about once a second while a drive is read.
const COUNTED_FOR: Duration = Duration::from_secs(2);

impl Slot {
    /// Has the status say that the drive couldn't be read, and `why`.
    fn failed(&self, why: String) {
        let mut status = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        status.state = VolumeState::Error;
        status.error = Some(why);
    }

    fn new(letter: char, tree: Tree, ready: bool, status: VolumeStatus) -> Slot {
        Slot {
            letter,
            tree: RwLock::new(tree),
            ready: AtomicBool::new(ready),
            status: Mutex::new(status),
            history: Mutex::default(),
            history_of: Mutex::new(None),
            counted: Mutex::new(None),
            saving: AtomicBool::new(false),
            unreadable_logged: Mutex::new(None),
            drive: Arc::default(),
        }
    }

    /// Whether an unreadable record is logged now. The first is, then one per `every`.
    fn unreadable_due(&self, every: Duration) -> bool {
        let mut last = self.unreadable_logged.lock().unwrap_or_else(PoisonError::into_inner);
        let due = last.is_none_or(|at| at.elapsed() >= every);
        if due {
            *last = Some(Instant::now());
        }
        due
    }

    /// The tree's counts, recomputed once they are [`COUNTED_FOR`] old.
    fn counts(&self) -> crate::tree::TreeStats {
        let mut counted = self.counted.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, stats)) = *counted
            && at.elapsed() < COUNTED_FOR
        {
            return stats;
        }
        let stats = self.tree.read().unwrap_or_else(PoisonError::into_inner).stats();
        *counted = Some((Instant::now(), stats));
        stats
    }
}

struct RequestGuard<'a>(&'a std::sync::atomic::AtomicUsize);

impl Drop for RequestGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// What the index may do on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rights {
    /// Those of the service: it reads whole volumes and keeps its files in its data folder.
    Service,
    /// Those of the account that runs the app, for a copy of it without the service (own.rs). It leaves no trace on the
    /// PC but, with `keep`, the last index in the data folder it is given.
    Own { keep: bool },
}

pub(crate) struct Engine {
    data: PathBuf,
    /// Index only these drives (for testing from a console). All fixed NTFS drives when `None`.
    only: Option<Vec<char>>,
    slots: RwLock<Vec<Arc<Slot>>>,
    stop: Stop,
    workers: Mutex<Vec<JoinHandle<()>>>,
    /// Interactive requests now running. The hourly recount and compaction wait until it is zero, because they
    /// hold the tree's write lock. The count is only advisory, so `Relaxed` is enough.
    active_requests: std::sync::atomic::AtomicUsize,
    rights: Rights,
    /// What it read isn't to be kept after all.
    forgets: AtomicBool,
    /// The indexes of drives that aren't connected, as far as a search asked for them lately.
    loaded: Mutex<Vec<away::Loaded>>,
    pub log: Log,
}

impl Engine {
    /// Whether it reads the drives with nothing but the account's rights ([`Rights::Own`]).
    pub(crate) fn is_own(&self) -> bool {
        self.rights != Rights::Service
    }

    /// Whether it keeps what it read for its next start.
    fn keeps(&self) -> bool {
        self.rights != Rights::Own { keep: false } && !self.forgets.load(Ordering::SeqCst)
    }

    /// Has it save nothing any more.
    pub(crate) fn keep_nothing(&self) {
        self.forgets.store(true, Ordering::SeqCst);
    }

    fn begin_request(&self) -> RequestGuard<'_> {
        self.active_requests.fetch_add(1, Ordering::Relaxed);
        RequestGuard(&self.active_requests)
    }

    pub(crate) fn start(data: PathBuf, only: Option<Vec<char>>, echo: bool) -> Arc<Engine> {
        Engine::start_with(data, only, echo, Rights::Service)
    }

    /// [`start`](Self::start) with the `rights` the index has. An index of the account's own keeps no log, and nothing
    /// in `data` unless it is told to.
    pub(crate) fn start_with(data: PathBuf, only: Option<Vec<char>>, echo: bool, rights: Rights) -> Arc<Engine> {
        let keeps = rights != Rights::Own { keep: false };
        let made = if keeps { fs::create_dir_all(&data) } else { Ok(()) };
        let log = if rights == Rights::Service {
            Log::open(&data.join("service.log"), echo)
        } else {
            Log {
                file: Mutex::new(None),
                echo,
            }
        };
        if let Err(e) = made {
            log.line(&format!("couldn't create {}: {e}", data.display()));
        }
        let engine = Arc::new(Engine {
            data,
            only,
            slots: RwLock::default(),
            stop: Stop::default(),
            workers: Mutex::default(),
            active_requests: std::sync::atomic::AtomicUsize::new(0),
            rights,
            forgets: AtomicBool::new(false),
            loaded: Mutex::default(),
            log,
        });
        engine.log.line(&format!(
            "starting {} {}",
            crate::Names::CURRENT.service,
            crate::VERSION
        ));
        engine.discover();
        // Drives can appear later (an external disk, a volume unlocked by BitLocker).
        let watcher = engine.clone();
        let handle = thread::spawn(move || {
            while !watcher.stop.sleep(Duration::from_secs(60)) {
                watcher.log.catch("looking for drives", || watcher.discover());
                watcher.give_back_away();
            }
        });
        engine
            .workers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
        // Marks a record doesn't show are read through the file system, on a thread no search waits for.
        // It is not in `workers`, so `stop` doesn't join it. Another program can hold an oplock and keep an
        // open waiting indefinitely, and the service must still stop.
        if FAR_READS && !engine.is_own() {
            let far = engine.clone();
            thread::spawn(move || {
                while !far.stop.is_set() {
                    let rest = match far.log.catch("reading marks", || far.far_round()) {
                        Some(0) => Duration::from_secs(1),
                        Some(_) => continue,
                        None => RETRY_AFTER_PANIC,
                    };
                    if far.stop.sleep(rest) {
                        break;
                    }
                }
            });
        }
        engine
    }

    /// Drains the far records (`far::drain`) of every ready drive once and returns how many it took.
    /// No engine lock is held while a drive drains. Runs on its own thread, see [`FAR_READS`].
    fn far_round(&self) -> usize {
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner).clone();
        slots
            .iter()
            .filter(|s| s.ready.load(Ordering::SeqCst) && !s.saving.load(Ordering::Acquire))
            .filter_map(|s| {
                let _hold = s.drive.hold()?;
                Some(crate::far::drain(&s.tree, s.letter, &|| self.leaves(s)))
            })
            .sum()
    }

    /// Whether what is open on the drive of `slot` is to be closed: the service stops, or Windows wants the drive.
    fn leaves(&self, slot: &Slot) -> bool {
        self.stop.is_set() || slot.drive.is_leaving()
    }

    /// Takes a drive that is gone from the ones indexed. When it comes back, it is found as a new one is.
    fn forget(&self, slot: &Slot) {
        self.log.line(&format!("{}: the drive was removed", slot.letter));
        slot.ready.store(false, Ordering::SeqCst);
        self.slots
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|other| !std::ptr::eq(Arc::as_ptr(other), slot));
    }

    /// An engine serving one ready drive from `tree`, with no workers.
    #[cfg(test)]
    pub(crate) fn with_tree(letter: char, tree: Tree) -> Arc<Engine> {
        Engine::with_trees([(letter, tree)])
    }

    /// [`Engine::with_tree`], serving several drives.
    #[cfg(test)]
    pub(crate) fn with_trees(trees: impl IntoIterator<Item = (char, Tree)>) -> Arc<Engine> {
        let slots = trees.into_iter().map(|(letter, tree)| {
            let status = VolumeStatus {
                volume: format!("{letter}:"),
                state: VolumeState::Ready,
                ..Default::default()
            };
            Arc::new(Slot::new(letter, tree, true, status))
        });
        let log = Log {
            file: Mutex::new(None),
            echo: false,
        };
        Arc::new(Engine {
            data: PathBuf::new(),
            only: None,
            slots: RwLock::new(slots.collect()),
            stop: Stop::default(),
            workers: Mutex::default(),
            active_requests: std::sync::atomic::AtomicUsize::new(0),
            rights: Rights::Service,
            forgets: AtomicBool::new(false),
            loaded: Mutex::default(),
            log,
        })
    }

    /// Feeds journal records to the first drive's history, as following the journal does.
    ///
    /// # Panics
    ///
    /// If the engine has no drive, or a lock is poisoned.
    #[cfg(test)]
    pub(crate) fn feed_history(&self, records: &[crate::usn::UsnRecord]) {
        let slot = self.slots.read().unwrap()[0].clone();
        let mut history = slot.history.lock().unwrap();
        let tree = slot.tree.read().unwrap();
        let mut paths = Paths::new(&tree, slot.letter);
        paths.learn(records);
        history.feed(records, &mut paths);
    }

    /// Stops every worker. Each saves its snapshot if anything changed since the last one.
    pub(crate) fn stop(&self) {
        self.stop.set();
        let workers = std::mem::take(&mut *self.workers.lock().unwrap_or_else(PoisonError::into_inner));
        for worker in workers {
            let _ = worker.join();
        }
        self.log.line("stopped");
    }

    fn discover(self: &Arc<Self>) {
        // The ones that are indexed aren't asked again, which would open them for a moment.
        let known: Vec<char> = {
            let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner);
            slots.iter().map(|slot| slot.letter).collect()
        };
        let drives = volume::fixed_indexed_drives(&known, self.is_own());
        // The threads of drives that are gone have ended.
        self.workers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|worker| !worker.is_finished());
        let mut slots = self.slots.write().unwrap_or_else(PoisonError::into_inner);
        for letter in drives {
            if self.stop.is_set()
                || self.only.as_ref().is_some_and(|only| !only.contains(&letter))
                || slots.iter().any(|s| s.letter == letter)
            {
                continue;
            }
            let status = VolumeStatus {
                volume: format!("{letter}:"),
                state: VolumeState::Scanning,
                ..Default::default()
            };
            let slot = Arc::new(Slot::new(letter, Tree::default(), false, status));
            let (engine, its_slot) = (self.clone(), slot.clone());
            let worker = thread::Builder::new()
                .name(format!("index {letter}:"))
                .spawn(move || engine.worker(&its_slot));
            match worker {
                Ok(handle) => {
                    slots.push(slot);
                    self.workers.lock().unwrap_or_else(PoisonError::into_inner).push(handle);
                }
                // No slot was added, so the next discovery pass tries this drive again.
                Err(e) => self.log.line(&format!("can't start the index of {letter}: {e}")),
            }
        }
    }
}

#[cfg(test)]
mod now_tests {
    use super::ms_of;
    use std::time::Duration;

    #[test]
    fn a_time_outside_the_range_reads_as_the_epoch() {
        assert_eq!(ms_of(None), 0);
        assert_eq!(ms_of(Some(Duration::from_millis(1_500))), 1_500);
        assert_eq!(ms_of(Some(Duration::from_millis(i64::MAX.unsigned_abs()))), i64::MAX);
        assert_eq!(ms_of(Some(Duration::from_millis(u64::MAX))), 0);
    }
}
