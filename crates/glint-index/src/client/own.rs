//! An index of the account's own, for a copy of the app without the service: `glint-index own` as a process beside the
//! app, on a pipe that nobody else knows. It ends with the app, however that ends, as its input closes then.

#![forbid(unsafe_code)]

use super::{ADMINISTRATORS, Error, connect_to, pool};
use crate::win::{self, Handle};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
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
    /// Closed, it tells the process to end.
    _input: ChildStdin,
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

/// A name for the pipe that can't be guessed, so no other program has it first.
fn name() -> String {
    let random = || RandomState::new().build_hasher().finish();
    format!(r"\\.\pipe\GlintIndex.Own.{:016x}{:016x}", random(), random())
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
    std::thread::spawn(move || look_after(child, &exe, keep.as_ref()));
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
        _input: input,
    };
    Ok((child, running))
}

/// Waits for the process to end, and starts another in its place when nobody told it to.
fn look_after(mut child: Child, exe: &Path, keep: Option<&PathBuf>) {
    loop {
        let started = Instant::now();
        let process = child.id();
        // It fails only for a process that was waited for already.
        let _ = child.wait();
        let mut state = state();
        let wanted = state.running.as_ref().is_some_and(|running| running.process == process);
        if wanted {
            state.running = None;
            if started.elapsed() >= LASTS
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
/// Returns whether none is left.
pub fn stop(patience: Duration) -> bool {
    let mut state = state();
    state.running = None;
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
        return Err(Error::NotRunning);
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
    fn names_of_pipes_are_never_the_same() {
        assert_ne!(name(), name());
    }

    #[test]
    fn one_that_ends_at_once_is_not_started_over_and_over() {
        // It knows no index and ends with an error.
        let program = Path::new(r"C:\Windows\System32\where.exe");
        start(program, None).unwrap();
        let mut state = state();
        while state.alive > 0 {
            state = ENDED.wait(state).unwrap();
        }
        assert!(state.running.is_none());
    }
}
