//! The copy queue: copies and moves that wait their turn, those of one drive one at a time and those between other
//! drives beside them, each showing how far it is, its speed and the file it's on; paused and resumed (a file half-copied waits where it is), cancelled, and
//! checked after copying when asked (each copy read back from the disk and compared with its original,
//! by BLAKE3). A name that's taken asks: replace it, skip it, or keep both (for the rest too). A move
//! within a drive is a rename; across drives, a copy whose originals go only once all of an item is
//! copied (and checked). Glint's own engine (`CopyFileEx`), for what Windows' copy dialog doesn't do;
//! Windows' own stays for every other copy.

mod add;
mod by_windows;
mod copy;
mod drives;
mod exact;
mod limit;
mod log;
mod names;
mod place;
mod plan;
mod resume;
mod run;
mod verify;

pub use add::queue_add;
pub use by_windows::queue_retry;
pub(crate) use copy::{look_like, workers};
pub(crate) use drives::{drives_of, in_turn, keep_in, slowest};
pub(crate) use limit::is_limited;
pub use limit::set_limit;
pub(crate) use names::{clear_read_only, free_name, is_same, key};
pub(crate) use plan::rename_into;
pub use resume::{LOCKED_FILE_SYSTEM, queue_continue, queue_discard, queue_keep_logs, queue_restore};

use crate::host::async_runtime::JoinError;
use crate::host::{AppHandle, Event};
use crate::marks::carry::Uncarried;
use crate::remote::smb::Refusal;
use drives::Drive;
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::paths::into_text;
use glint_win::power::Awake;
use log::{Before, Line, Log};
use run::run;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Why a job couldn't be added or changed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't a folder, so nothing can be put in it.
    #[error("{}", crate::said(english!("“{path}” isn't a folder"), &[("path", .0.as_str())]))]
    NotAFolder(String),
    /// A source is a folder that the destination is in or is.
    #[error("{}", crate::said(english!("“{path}” can't go into itself"), &[("path", .0.as_str())]))]
    IntoItself(String),
    /// Windows' own copy asks for an administrator's rights there; the queue has no way to.
    #[error(
        "{}",
        crate::said(
            english!("This account may not change “{path}” (Windows' own copy asks for the rights it needs)"),
            &[("path", .0.as_str())]
        )
    )]
    Protected(String),
    /// A share would be moved, or something put beside it, which only its server does. Holds the server.
    #[error("{}", crate::fsx::only_on_server(.0))]
    OnlyOnServer(String),
    /// A drive that a job was cut off on isn't there.
    #[error("{}", crate::said(english!("“{path}” isn't there. Connect its drive, then continue."), &[("path", .0.as_str())]))]
    DriveGone(String),
    /// Another drive has the letter that a job was cut off on.
    #[error("{}", crate::said(english!("Another drive is at “{path}” now. Connect the one the copy began on, then continue."), &[("path", .0.as_str())]))]
    OtherDrive(String),
    /// The id names no job, or the job was cleared from the list.
    #[error("{}", crate::said(english!("That job isn't in the queue any more"), &[]))]
    NoJob,
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
}

/// Why a file wasn't copied or checked.
#[derive(Debug, thiserror::Error)]
enum FileError {
    /// The job was cancelled.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// Windows couldn't copy the file.
    #[error("{}", crate::fsx::file_error(.0))]
    Copy(#[source] io::Error),
    /// The file or its copy couldn't be read for the check.
    #[error(transparent)]
    Check(#[from] io::Error),
    /// The copy couldn't get the rights of the file it was to replace.
    #[error(transparent)]
    Rights(#[from] glint_win::CallError),
    #[error("{}", crate::said(english!("Out of memory"), &[]))]
    OutOfMemory,
    /// The file that a copy was to replace isn't the one that was there when that was settled.
    #[error("{}", crate::said(english!("The file there was changed meanwhile, so it wasn't replaced"), &[]))]
    ChangedThere,
}

/// What went wrong with one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The item's path, as the window shows it.
    pub path: String,
    /// Whether the item went.
    pub kind: FailureKind,
    /// What went wrong, as a sentence.
    pub error: String,
}

/// Whether an item among a job's failures went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// It wasn't copied or moved, or its copy failed its check: a move leaves it where it was.
    NotDone,
    /// It was copied or moved, but its marks stayed with the item it came from.
    MarksLeft,
}

/// Tells `job` of each item whose marks didn't come along, once an item. A move carries an item's marks as its copy
/// is made and again as its original goes, so `left` may name one twice.
fn tell_left(job: &Job, kind: JobKind, left: &[Uncarried]) {
    let mut told = std::collections::HashSet::new();
    let failures: Vec<Failure> = left
        .iter()
        .filter(|left| told.insert(left.source.as_str()))
        .map(|left| Failure::marks_left(kind, left))
        .collect();
    if !failures.is_empty() {
        job.set(|v| v.errors.extend(failures));
    }
}

impl Failure {
    /// An item that didn't go, at `path`, and why.
    fn not_done(path: String, error: String) -> Failure {
        Failure {
            path,
            kind: FailureKind::NotDone,
            error,
        }
    }

    /// What a job of `kind` says of an item whose marks didn't come along, named by the item as it was.
    fn marks_left(kind: JobKind, left: &Uncarried) -> Failure {
        let why = left.why.to_string();
        let error = match kind {
            JobKind::Copy => crate::said(
                english!("Copied, but its marks didn't come along: {why}"),
                &[("why", &why)],
            ),
            JobKind::Move => crate::said(
                english!("Moved, but its marks didn't come along: {why}"),
                &[("why", &why)],
            ),
        };
        Failure {
            path: left.source.clone(),
            kind: FailureKind::MarksLeft,
            error,
        }
    }
}

/// An item made where it was copied or moved to: Undo's way back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Where the item came from.
    pub from: String,
    /// The item that was made.
    pub to: String,
}

/// What a job does with its sources.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobKind {
    /// Copies the sources and leaves them.
    #[default]
    Copy,
    /// Copies the sources, then deletes the originals that were copied.
    Move,
}

/// How a job came to the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The user sends copies to the queue.
    Asked {
        /// Whether each copy is read back and compared with its original.
        verify: bool,
    },
    /// Windows' copy engine would have done it otherwise. It still does what Glint doesn't do as well, and the job goes
    /// from the list once it is done.
    TakenOver,
}

/// Where a job is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobState {
    /// Not started, and waiting for its turn.
    #[default]
    Waiting,
    /// Listing its sources and counting the work.
    Planning,
    /// Copying or moving files.
    Copying,
    /// Reading the copies back to compare them with the originals.
    Checking,
    /// Stopped by the user, and can be resumed.
    Paused,
    /// Waiting for the user to choose what to do about a name that is taken. See `conflict`.
    Asking,
    /// Windows' copy engine is doing it, and says how far it is in its own window.
    WithWindows,
    /// GFiles was ended while it was at work or waited, and it goes on when it is told to ([`queue_continue`]).
    Interrupted,
    /// Finished. Items that failed, or went without their marks, are in `errors`.
    Done,
    /// Stopped by the user before it finished.
    Cancelled,
    /// Nothing was copied, there was no room, or the worker panicked. `errors` says which.
    Failed,
}

impl JobState {
    /// Done, cancelled or failed.
    #[must_use]
    pub fn finished(self) -> bool {
        matches!(self, JobState::Done | JobState::Cancelled | JobState::Failed)
    }

    /// Whether it is on its way to its end: it neither has ended nor was cut off.
    #[must_use]
    pub fn under_way(self) -> bool {
        !self.finished() && self != JobState::Interrupted
    }

    /// At work, neither waiting for its turn nor for the user.
    fn busy(self) -> bool {
        matches!(
            self,
            JobState::Planning | JobState::Copying | JobState::Checking | JobState::WithWindows
        )
    }
}

/// A job, as the app shows it.
#[derive(Clone, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each says one thing of the job, and any of them can be true"
)]
pub struct JobView {
    /// The job's number, unique while Glint runs.
    pub id: u64,
    /// Whether the job copies or moves.
    pub kind: JobKind,
    /// The paths of the items to copy or move, as text for the window: U+FFFD stands for an unpaired surrogate.
    pub sources: Vec<String>,
    /// The folder they go into, as text.
    pub dest: String,
    /// Whether the copies are read back and compared with the originals.
    pub verify: bool,
    /// Whether it is in the queue in place of Windows' copy engine ([`Origin::TakenOver`]).
    pub taken_over: bool,
    /// Where the job is.
    pub state: JobState,
    /// The files to process. 0 until planning has counted them.
    pub files: u64,
    /// The files processed so far.
    pub files_done: u64,
    /// The bytes to process. 0 until planning has counted them.
    pub bytes: u64,
    /// The bytes processed so far.
    pub bytes_done: u64,
    /// Files read back and found the same as their originals.
    pub verified: u64,
    /// The file being processed, as a path. None when the job isn't at a file.
    pub current: Option<String>,
    /// Bytes a second, lately.
    pub speed: f64,
    /// When it started and finished, in ms since 1970.
    pub started: Option<i64>,
    /// When it finished, in ms since 1970. None while it runs.
    pub finished: Option<i64>,
    /// The items that failed, and those that went without their marks.
    pub errors: Vec<Failure>,
    /// How many of them Windows' copy engine can try again ([`queue_retry`]).
    pub again: usize,
    /// The name that's taken, while it asks what to do.
    pub conflict: Option<String>,
    /// What Undo takes back: the items made. Of a move that took anything away it is only what left where it was.
    pub made: Vec<Made>,
    /// What a move took away from where it was, with where it is now. A folder that something stayed in isn't among them,
    /// but the files that left it are.
    pub went: Vec<Made>,
    /// Whether a move took nothing away, for its originals all had to stay: what it `made` are copies.
    pub stayed: bool,
    /// Whether it goes on at the next start if GFiles is ended now ([`queue_restore`]).
    pub can_go_on: bool,
    /// Why a job that was cut off couldn't go on when it was told to.
    pub trouble: Option<String>,
}

impl JobView {
    /// How many of its failures are of `kind`.
    #[must_use]
    pub fn failures(&self, kind: FailureKind) -> usize {
        self.errors.iter().filter(|failure| failure.kind == kind).count()
    }
}

/// What to do with a name that's taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Replace,
    /// Replace it if the file that comes was changed later, else skip.
    Newer,
    Skip,
    Both,
}

/// What a running job is told, kept under the lock that `Job::wake` waits with, so that a change can't fall between
/// a wait's look and the wait.
#[derive(Default)]
struct Control {
    paused: bool,
    cancelled: bool,
    /// The answer about the name taken that the job asks about, once there is one.
    answer: Option<Answer>,
}

/// A file or folder that a job couldn't copy or move.
struct Again {
    from: PathBuf,
    /// Where it was to go.
    to: PathBuf,
    /// What the job says of it.
    failure: Failure,
}

struct Job {
    view: Mutex<JobView>,
    /// The items and the folder as the file system holds them. The view's text has U+FFFD where a name has an
    /// unpaired surrogate, which also reads as a different name, so what the job works on is kept as paths.
    sources: Vec<PathBuf>,
    dest: PathBuf,
    /// The drives it is between.
    drives: Mutex<Vec<Drive>>,
    /// What couldn't be copied, for Windows' copy engine to try.
    again: Mutex<Vec<Again>>,
    /// Set for a job that has Windows' copy engine try those again.
    retrying: AtomicBool,
    /// Keeps the PC awake while the job is at work.
    awake: Mutex<Option<Awake>>,
    /// Its `made` has been told: the first event that says it finished carries it, and only that one.
    made_told: AtomicBool,
    control: Mutex<Control>,
    /// Whether `control` says paused or cancelled. Written only under its lock, and read without it, so that a job
    /// that's neither goes on without taking the lock.
    interrupted: AtomicBool,
    /// The answer for every name taken from now on, once one's said "for the rest too".
    always: Mutex<Option<Answer>>,
    /// Woken by every change to `control`.
    wake: Condvar,
    /// What it writes down, so that it can go on after GFiles was ended.
    log: Option<Log>,
    /// How far it had got when it was cut off, until it goes on.
    before: Mutex<Option<Before>>,
}

impl Job {
    fn new(view: JobView, sources: Vec<PathBuf>, dest: PathBuf) -> Self {
        Job {
            drives: Mutex::new(drives_of(sources.iter().chain([&dest]).map(PathBuf::as_path))),
            again: Mutex::default(),
            retrying: AtomicBool::new(false),
            awake: Mutex::new(None),
            view: Mutex::new(view),
            sources,
            dest,
            made_told: AtomicBool::new(false),
            control: Mutex::default(),
            interrupted: AtomicBool::new(false),
            always: Mutex::new(None),
            wake: Condvar::new(),
            log: None,
            before: Mutex::default(),
        }
    }

    /// Writes `lines` into its log, if it has one.
    fn say(&self, lines: &[Line]) {
        if let Some(log) = &self.log {
            log.say(lines);
        }
    }

    fn drives(&self) -> MutexGuard<'_, Vec<Drive>> {
        self.drives.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn view(&self) -> MutexGuard<'_, JobView> {
        self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, change: impl FnOnce(&mut JobView)) {
        let turned = {
            let mut view = self.view();
            let before = view.state.busy();
            change(&mut view);
            view.state.busy() != before
        };
        if turned {
            self.mind_sleep();
        }
        tell(false);
    }

    /// Keeps the PC awake while the job is at work, and lets it sleep when it isn't. Called after each change between
    /// the two, so the last one sees how the job is.
    fn mind_sleep(&self) {
        let mut awake = self.awake.lock().unwrap_or_else(PoisonError::into_inner);
        if self.view().state.busy() {
            if awake.is_none() {
                *awake = keep_awake();
            }
        } else {
            *awake = None;
        }
    }

    fn again(&self) -> MutexGuard<'_, Vec<Again>> {
        self.again.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether nobody needs to see it on the list any more: one taken over from Windows, whose window goes too once
    /// everything is copied.
    fn is_over_with(&self) -> bool {
        let view = self.view();
        view.taken_over && view.errors.is_empty() && matches!(view.state, JobState::Done | JobState::Cancelled)
    }

    /// Notes that the file `from` couldn't be copied to `to`, and why.
    fn failed(&self, from: &Path, to: &Path, why: String) {
        self.to_try(Again {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            failure: Failure::not_done(into_text(from), why),
        });
    }

    /// Puts what couldn't be copied on the list of failures, and on the one of what can be tried again.
    fn to_try(&self, item: Again) {
        let failure = item.failure.clone();
        let again = {
            let mut again = self.again();
            again.push(item);
            again.len()
        };
        self.set(|v| {
            v.errors.push(failure);
            v.again = v.again.max(again);
        });
    }

    /// Gives up a second try that hasn't begun: what it was for is on the list again. Whether there was one.
    fn give_up_retry(&self) -> bool {
        if !self.retrying.swap(false, Ordering::SeqCst) {
            return false;
        }
        let failures: Vec<Failure> = self.again().iter().map(|item| item.failure.clone()).collect();
        self.set(|v| {
            v.again = failures.len();
            v.errors.extend(failures);
        });
        true
    }

    fn control(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes what the job is told, under the lock its waits look under, and wakes them to look again.
    fn steer(&self, change: impl FnOnce(&mut Control)) {
        let mut control = self.control();
        change(&mut control);
        self.interrupted
            .store(control.paused || control.cancelled, Ordering::SeqCst);
        drop(control);
        self.wake.notify_all();
    }

    /// Whether it's paused or cancelled by now.
    fn is_interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }

    /// Waits while it's paused (false once it's cancelled).
    fn hold(&self) -> bool {
        // Neither paused nor cancelled, nearly always: no lock to take. A pause or a cancel that lands after this look
        // is seen at the next one. Only a look under the lock leads to a wait, so no wake-up is missed.
        if !self.is_interrupted() {
            return true;
        }
        let control = self
            .wake
            .wait_while(self.control(), |control| control.paused && !control.cancelled)
            .unwrap_or_else(PoisonError::into_inner);
        !control.cancelled
    }

    /// [`hold`](Self::hold) for a job that is at `state`, which it goes on with: it says that it is paused as long.
    fn hold_at(&self, state: JobState) -> bool {
        if !self.paused() {
            return !self.stop();
        }
        self.set(|v| v.state = JobState::Paused);
        let goes_on = self.hold();
        if goes_on {
            self.set(|v| v.state = state);
        }
        goes_on
    }

    /// Waits for the answer about the name taken that it asks about (None once it's cancelled).
    fn answer(&self) -> Option<Answer> {
        let control = self
            .wake
            .wait_while(self.control(), |control| control.answer.is_none() && !control.cancelled)
            .unwrap_or_else(PoisonError::into_inner);
        if control.cancelled { None } else { control.answer }
    }

    fn paused(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst) && self.control().paused
    }

    fn stop(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst) && self.control().cancelled
    }
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Arc<Job>>,
    waiting: VecDeque<u64>,
    next: u64,
    app: Option<AppHandle>,
    /// The jobs that have started and haven't ended.
    running: Vec<Arc<Job>>,
}

impl Queue {
    /// Takes the waiting jobs that can start now, which then count as running: those that share no drive with a job
    /// that runs, or with one that waits longer.
    fn take_ready(&mut self) -> Vec<Arc<Job>> {
        let mut taken: Vec<Drive> = self.running.iter().flat_map(|job| job.drives().clone()).collect();
        let mut ready = Vec::new();
        for id in std::mem::take(&mut self.waiting) {
            let Some(job) = self.jobs.iter().find(|job| job.view().id == id) else {
                continue;
            };
            let drives = job.drives().clone();
            if drives
                .iter()
                .any(|drive| taken.iter().any(|other| other.id == drive.id))
            {
                self.waiting.push_back(id);
            } else {
                ready.push(Arc::clone(job));
            }
            taken.extend(drives);
        }
        self.running.extend(ready.iter().cloned());
        ready
    }

    /// Whether a job that is at work or waits for its turn is on `drive`.
    fn is_at(&self, drive: &Drive) -> bool {
        self.jobs
            .iter()
            .any(|job| job.view().state.under_way() && job.drives().iter().any(|other| other.id == drive.id))
    }
}

/// Keeps the PC awake while files are copied, packed or unpacked, as long as what it gives lives. `None` when Windows
/// doesn't take the request, which no copy fails for.
pub(crate) fn keep_awake() -> Option<Awake> {
    Awake::new(&crate::said(english!("Files are being copied or packed"), &[])).ok()
}

/// One queue for the whole app, so that copies started from any tab take their turns.
static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Default::default);
/// When the jobs were last told, held from the check to the emit so that the app hears reports in the order
/// they were taken. Apart from `QUEUE` so that a throttled call never waits for the queue's lock.
static TOLD: Mutex<Option<Instant>> = Mutex::new(None);

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells the app how the jobs are (every 150 ms at most while bytes flow; at once when `now`). One report at a
/// time, from its snapshot to its emit, so that they are heard in the order they were taken.
fn tell(now: bool) {
    let mut told_at = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    if !now && told_at.is_some_and(|t| t.elapsed() < Duration::from_millis(150)) {
        return;
    }
    *told_at = Some(Instant::now());
    let (app, views) = {
        let q = queue();
        (q.app.clone(), q.jobs.iter().map(|j| told(j)).collect::<Vec<_>>())
    };
    #[cfg(test)]
    hold_report();
    if let Some(app) = app {
        app.emit(Event::CopyQueue(views));
    }
}

/// A report a test holds between its snapshot and its emit, to show the order two of them are said in.
#[cfg(test)]
struct HeldReport {
    /// The thread whose report is held; any other passes.
    thread: std::thread::ThreadId,
    /// Said once the report is held.
    reached: std::sync::mpsc::Sender<()>,
    /// Waited on until the test lets the report go.
    release: std::sync::mpsc::Receiver<()>,
}

/// The report a test asked to hold ([`HeldReport`]).
#[cfg(test)]
static HELD_REPORT: Mutex<Option<HeldReport>> = Mutex::new(None);

/// Waits where a test asked this thread's report to be held, between the snapshot and the emit.
#[cfg(test)]
fn hold_report() {
    let mut slot = HELD_REPORT.lock().unwrap_or_else(PoisonError::into_inner);
    if !slot
        .as_ref()
        .is_some_and(|held| held.thread == std::thread::current().id())
    {
        return;
    }
    let held = slot.take().expect("it was just seen");
    drop(slot);
    held.reached.send(()).expect("the test waits for the report");
    held.release.recv().expect("the test lets the report go");
}

/// A job as an event tells it. What it made and what went (an entry for every item copied or moved so far) are what
/// the app offers Undo for and follows once the job has finished: they go in the first event that says so and in no
/// other, where they made every event of a big copy longer than the one before.
fn told(job: &Job) -> JobView {
    let view = job.view();
    let finished = view.state.finished();
    let (made, went) = if finished && !job.made_told.swap(true, Ordering::SeqCst) {
        (view.made.clone(), view.went.clone())
    } else {
        Default::default()
    };
    JobView {
        id: view.id,
        kind: view.kind,
        sources: view.sources.clone(),
        dest: view.dest.clone(),
        verify: view.verify,
        taken_over: view.taken_over,
        state: view.state,
        files: view.files,
        files_done: view.files_done,
        bytes: view.bytes,
        bytes_done: view.bytes_done,
        verified: view.verified,
        current: view.current.clone(),
        speed: view.speed,
        started: view.started,
        finished: view.finished,
        errors: view.errors.clone(),
        again: view.again,
        conflict: view.conflict.clone(),
        made,
        went,
        can_go_on: job.log.as_ref().is_some_and(Log::is_kept),
        trouble: view.trouble.clone(),
        stayed: view.stayed,
    }
}

/// The job `id` of the queue.
///
/// # Errors
///
/// When there is no job with that id.
fn job(id: u64) -> Result<Arc<Job>, Error> {
    queue()
        .jobs
        .iter()
        .find(|j| j.view().id == id)
        .cloned()
        .ok_or(Error::NoJob)
}

/// Pauses the job `id`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_pause(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.paused = true);
    job.set(|v| {
        if v.state == JobState::Copying || v.state == JobState::Waiting {
            v.state = JobState::Paused;
        }
    });
    tell(true);
    Ok(())
}

/// Resumes the paused job `id`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_resume(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.paused = false);
    job.set(|v| {
        if v.state == JobState::Paused {
            v.state = if v.started.is_some() {
                JobState::Copying
            } else {
                JobState::Waiting
            };
        }
    });
    tell(true);
    Ok(())
}

/// Cancels the job `id`, leaving the files it copied or moved as they are.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_cancel(id: u64) -> Result<(), Error> {
    let job = job(id)?;
    job.steer(|control| control.cancelled = true);
    let waiting = {
        let mut q = queue();
        let before = q.waiting.len();
        q.waiting.retain(|&w| w != id);
        before != q.waiting.len()
    };
    if waiting {
        job.give_up_retry();
        if let Some(log) = &job.log {
            log.end();
        }
        job.set(|v| {
            v.state = JobState::Cancelled;
            v.finished = Some(now_ms());
        });
        // Said before it goes from the list, as of one that ran.
        tell(true);
        if job.is_over_with() {
            queue().jobs.retain(|other| !Arc::ptr_eq(other, &job));
        }
        // It may have been what others waited for.
        start_ready();
    }
    tell(true);
    Ok(())
}

/// Answers a job asking about a name that's taken: "replace", "newer" (replace it only with a file changed later),
/// "skip" or "both", for the rest too if `all`.
///
/// # Errors
///
/// When there is no job with that id.
pub fn queue_answer(id: u64, answer: &str, all: bool) -> Result<(), Error> {
    let job = job(id)?;
    let answer = Answer::of(answer).unwrap_or(Answer::Both);
    if all {
        job.say(&[Line::Always {
            answer: answer.name().into(),
        }]);
        *job.always.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
    }
    job.steer(|control| control.answer = Some(answer));
    Ok(())
}

/// Whether a job that is at work or waits for its turn is on the disk of the drive `root`.
pub(crate) fn is_at(root: &Path) -> bool {
    let drive = Drive::of(root);
    queue().is_at(&drive)
}

/// The jobs in the queue, in the order they were added.
#[must_use]
pub fn queue_jobs() -> Vec<JobView> {
    queue().jobs.iter().map(|j| j.view().clone()).collect()
}

/// Takes the finished jobs off the list.
pub fn queue_clear() {
    queue().jobs.retain(|j| !j.view().state.finished());
    tell(true);
}

/// Starts each waiting job whose drives are free, on a thread of its own, which starts those that waited for it once it
/// has ended.
fn start_ready() {
    let ready = queue().take_ready();
    for job in ready {
        crate::named_thread("queue", move || {
            run_one(&job, run);
            {
                let mut q = queue();
                q.running.retain(|other| !Arc::ptr_eq(other, &job));
                if job.is_over_with() {
                    q.jobs.retain(|other| !Arc::ptr_eq(other, &job));
                }
            }
            start_ready();
            tell(true);
        });
    }
}

/// Runs a job. One that panics is finished as failed: the panic must not take the thread down, or every job that waits
/// for its drives would wait for good.
fn run_one(job: &Job, run: impl FnOnce(&Job)) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job))).is_err() {
        finish(job, JobState::Failed);
    }
}

/// A file to copy: where from, where to, its size, and the item it belongs to (by index).
struct Step {
    from: PathBuf,
    to: PathBuf,
    size: u64,
    /// When it was changed, as the listing says.
    modified: i64,
    item: usize,
}

fn finish(job: &Job, state: JobState) {
    if let Some(log) = &job.log {
        log.end();
    }
    job.set(|v| {
        v.state = state;
        v.current = None;
        v.conflict = None;
        v.finished = Some(now_ms());
    });
    tell(true);
}

#[cfg(test)]
mod tests;
