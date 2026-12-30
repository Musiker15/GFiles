//! An index of the account's own, for a copy of the app without the service: `glint-index own` as a process beside the
//! app, on a pipe of its own. It ends with the app, however that ends, as its input closes then. The app's further
//! windows are processes that ask the same index ([`of`]).

#![forbid(unsafe_code)]

use super::{ADMINISTRATORS, Error, connect_to, pool};
use crate::win::{self, Handle};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Write as _};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

/// One that ends on its own sooner than this isn't started again: it would end again.
const LASTS: Duration = Duration::from_secs(60);

/// The process, while it is wanted.
struct Running {
    pipe: String,
    process: u32,
    /// Closed, it tells the process to end. Something written to it before says that nothing is to be kept.
    input: ChildStdin,
}

#[derive(Default)]
struct State {
    running: Option<Running>,
    /// Processes that haven't ended yet, among them those that were told to.
    alive: usize,
}

/// Process-wide, as every request of the app takes its connection from here ([`connect`]).
static STATE: Mutex<State> = Mutex::new(State {
    running: None,
    alive: 0,
});
static ENDED: Condvar = Condvar::new();

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

const PIPES: &str = r"\\.\pipe\";

/// What the name of the pipe begins with for the index that the process `app` started.
fn name_of(app: u32) -> String {
    format!("GlintIndex.Own.{app:x}.")
}

/// A name for the pipe that can't be guessed, so no other program has it first.
fn name() -> String {
    let random = || RandomState::new().build_hasher().finish();
    format!(
        "{PIPES}{}{:016x}{:016x}",
        name_of(std::process::id()),
        random(),
        random()
    )
}

/// The index of another process, for one of the app's further windows.
struct Shared {
    app: u32,
    /// The program that serves it.
    exe: PathBuf,
    /// Its pipe and its process, once they were found.
    found: Option<(String, u32)>,
    looked: Option<Instant>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// How long it takes until an index is looked for again that wasn't there.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// Has this process ask the index that the process `app` starts with the program `exe`, whenever that has one.
pub fn of(app: u32, exe: PathBuf) {
    *shared() = Some(Shared {
        app,
        exe,
        found: None,
        looked: None,
    });
}

fn shared() -> MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// A connection to it.
    ///
    /// # Errors
    ///
    /// As [`connect_served`].
    fn connect(&mut self) -> Result<Handle, Error> {
        if let Some((name, process)) = &self.found
            && let Ok(pipe) = connect_served(name, *process)
        {
            return Ok(pipe);
        }
        self.found = None;
        if self.looked.is_some_and(|looked| looked.elapsed() < LOOK_AGAIN) {
            return Err(Error::NotRunning);
        }
        self.looked = Some(Instant::now());
        let (begins, me) = (name_of(self.app), win::current_user_sid().map_err(Error::Io)?);
        let pipes = std::fs::read_dir(PIPES).map_err(Error::Io)?.flatten();
        for name in pipes.filter_map(|pipe| pipe.file_name().into_string().ok()) {
            if !name.starts_with(&begins) {
                continue;
            }
            let name = format!("{PIPES}{name}");
            let Ok(pipe) = connect_to(&name, &|owner| owner == me || owner == ADMINISTRATORS) else {
                continue;
            };
            // Any program of this account could make such a pipe, also one that may do less than this.
            if let Ok(process) = win::pipe_server(&pipe)
                && glint_win::process::image_path(process).is_some_and(|image| is_same(&image, &self.exe))
            {
                self.found = Some((name, process));
                return Ok(pipe);
            }
        }
        Err(Error::NotRunning)
    }
}

/// Whether both paths lead to one file.
fn is_same(one: &Path, other: &Path) -> bool {
    match (one.canonicalize(), other.canonicalize()) {
        (Ok(one), Ok(other)) => one == other,
        _ => false,
    }
}

/// Starts the index with the program `exe`, unless it runs already. With `keep`, a folder, it is saved there for the
/// next time. One that ends unasked is started again, though not over and over.
///
/// # Errors
///
/// Any error from starting the program.
pub fn start(exe: &Path, keep: Option<&Path>) -> io::Result<()> {
    let mut state = state();
    if state.running.is_some() {
        return Ok(());
    }
    let (exe, keep) = (exe.to_path_buf(), keep.map(Path::to_path_buf));
    let (child, running) = launch(&exe, keep.as_deref())?;
    state.running = Some(running);
    state.alive += 1;
    drop(state);
    std::thread::spawn(move || look_after(child, &exe, keep.as_ref(), LASTS));
    Ok(())
}

/// Starts the program itself.
///
/// # Errors
///
/// Any error from starting it, or when it has no input to end it by.
fn launch(exe: &Path, keep: Option<&Path>) -> io::Result<(Child, Running)> {
    let pipe = name();
    let mut command = Command::new(exe);
    command.args(["own", &pipe]);
    if let Some(keep) = keep {
        command.arg("--keep").arg(keep);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()?;
    let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let running = Running {
        pipe,
        process: child.id(),
        input,
    };
    Ok((child, running))
}

/// Waits for the process to end, and starts another in its place when nobody told it to and it lasted for `lasts`.
fn look_after(mut child: Child, exe: &Path, keep: Option<&PathBuf>, lasts: Duration) {
    loop {
        let started = Instant::now();
        let process = child.id();
        // It fails only for a process that was waited for already.
        let _ = child.wait();
        let mut state = state();
        let wanted = state.running.as_ref().is_some_and(|running| running.process == process);
        if wanted {
            state.running = None;
            if started.elapsed() >= lasts
                && let Ok((next, running)) = launch(exe, keep.map(PathBuf::as_path))
            {
                state.running = Some(running);
                child = next;
                continue;
            }
        }
        state.alive -= 1;
        drop(state);
        ENDED.notify_all();
        return;
    }
}

/// Tells the index to end, and waits until it has, for as long as `patience`: it may still have to save what it keeps.
/// Unless it `keeps`, it saves nothing. Returns whether none is left.
pub fn stop(patience: Duration, keeps: bool) -> bool {
    let mut state = state();
    if let Some(mut running) = state.running.take()
        && !keeps
    {
        // It fails only when the process has ended.
        let _ = running.input.write_all(b"\n");
    }
    pool::pool_clear();
    let (state, _) = ENDED
        .wait_timeout_while(state, patience, |state| state.alive > 0)
        .unwrap_or_else(PoisonError::into_inner);
    state.alive == 0
}

/// Whether such an index was started and is still there.
#[must_use]
pub fn is_running() -> bool {
    state().running.is_some()
}

/// A connection to the index.
///
/// # Errors
///
/// `NotRunning` when there is none, and as [`connect_served`] for any other error.
pub(super) fn connect() -> Result<Handle, Error> {
    let Some((name, process)) = state().running.as_ref().map(|r| (r.pipe.clone(), r.process)) else {
        return shared().as_mut().map_or(Err(Error::NotRunning), Shared::connect);
    };
    connect_served(&name, process)
}

/// Opens the pipe `name`, if it is this account's and `process` serves it.
///
/// # Errors
///
/// `NotRunning` when nobody listens there yet, `Untrusted` when something else has the pipe, and as [`connect_to`] for
/// any other error.
fn connect_served(name: &str, process: u32) -> Result<Handle, Error> {
    let me = win::current_user_sid().map_err(Error::Io)?;
    // What an administrator's process makes belongs to the group.
    let pipe = connect_to(name, &|owner| owner == me || owner == ADMINISTRATORS)?;
    if win::pipe_server(&pipe).map_err(Error::Io)? != process {
        return Err(Error::Untrusted("another program".into()));
    }
    Ok(pipe)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win::TestPipe;

    #[test]
    fn a_pipe_is_only_the_indexs_when_its_process_serves_it() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let name = name();
        let me = std::process::id();
        assert!(matches!(connect_served(&name, me), Err(Error::NotRunning)));
        let _served = TestPipe::create(&name).unwrap();
        // Another program had the name first, with the same account.
        assert!(matches!(connect_served(&name, me ^ 4), Err(Error::Untrusted(_))));
        let _served = TestPipe::create(&format!("{name}-2")).unwrap();
        connect_served(&format!("{name}-2"), me).unwrap();
    }

    #[test]
    fn a_further_window_finds_the_pipe_of_the_first_one_and_no_other() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let me = std::process::id();
        let mine = std::env::current_exe().unwrap();
        let looks = |app, exe: &Path| Shared {
            app,
            exe: exe.to_path_buf(),
            found: None,
            looked: None,
        };
        let name = name();
        assert!(matches!(looks(me, &mine).connect(), Err(Error::NotRunning)));
        let _served = TestPipe::create(&name).unwrap();
        // The program that serves it isn't the index, and the index of another app is none of ours.
        assert!(matches!(looks(me, Path::new(ENDS)).connect(), Err(Error::NotRunning)));
        assert!(matches!(looks(me ^ 4, &mine).connect(), Err(Error::NotRunning)));
        // The one client this pipe takes was the first of those.
        let name = format!("{name}-2");
        let _served = TestPipe::create(&name).unwrap();
        let mut shared = looks(me, &mine);
        shared.connect().unwrap();
        assert_eq!(shared.found, Some((name, me)));
    }

    #[test]
    fn names_of_pipes_are_never_the_same() {
        assert_ne!(name(), name());
    }

    /// It knows no index and ends with an error.
    const ENDS: &str = r"C:\Windows\System32\where.exe";

    /// The tests of one process have one index between them, and one that looks for its pipe finds those of the others.
    static TURN: Mutex<()> = Mutex::new(());

    #[test]
    fn one_that_lasted_is_started_again_until_it_is_told_to_end() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let (child, running) = launch(Path::new(ENDS), None).unwrap();
        let first = running.process;
        {
            let mut state = state();
            state.running = Some(running);
            state.alive += 1;
        }
        let looking = std::thread::spawn(move || look_after(child, Path::new(ENDS), None, Duration::ZERO));
        let until = Instant::now() + Duration::from_secs(30);
        while state().running.as_ref().is_none_or(|running| running.process == first) {
            assert!(Instant::now() < until, "no other was started");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(stop(Duration::from_secs(30), false));
        looking.join().unwrap();
        assert!(!is_running());
    }

    #[test]
    fn one_that_ends_at_once_is_not_started_over_and_over() {
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        start(Path::new(ENDS), None).unwrap();
        let mut state = state();
        while state.alive > 0 {
            state = ENDED.wait(state).unwrap();
        }
        assert!(state.running.is_none());
    }
}
