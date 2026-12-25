//! Starting the app again, as a new language needs it: it ends as when someone quits, and another one starts that waits
//! for that end and brings the tabs back.

use crate::compact;
use crate::{NAME, notices, updates};
use fg_views::closing;
use fg_views::properties::when_saved;
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_win::process::{OpenError, Process};
use std::ffi::OsStr;
use std::rc::Rc;
use std::time::Duration;

/// The option that names the process to wait for. One word: what stands alone after an option is a folder to open.
const AFTER: &str = "--after=";

/// How long a start waits for the one before it. It writes what it kept within moments, so one that takes longer hangs,
/// and is then asked to open its window instead.
const PATIENCE: Duration = Duration::from_secs(10);

/// Set in a start that follows another, whose tabs come back whatever the settings say.
pub(crate) struct Again;

impl Global for Again {}

/// The process that the argument `arg` says to wait for.
fn process_in(arg: &OsStr) -> Option<u32> {
    arg.to_str()?.strip_prefix(AFTER)?.parse().ok()
}

/// Waits for the app that started this one to end, if the command line's first argument `first` names it. Says whether
/// it does.
#[must_use]
pub fn wait_for_the_last(first: Option<&OsStr>) -> bool {
    let Some(process) = first.and_then(process_in) else {
        return false;
    };
    if !wait_for(process, PATIENCE) {
        glint_core::crash::note(format_args!("{NAME} started again before the last one had ended"));
    }
    true
}

/// Waits up to `patience` for `process` to end: whether it has.
pub(crate) fn wait_for(process: u32, patience: Duration) -> bool {
    match Process::open_to_wait(process) {
        Ok(process) => process.wait(patience).unwrap_or(false),
        Err(OpenError::NoSuchProcess) => true,
        Err(OpenError::Call(_)) => false,
    }
}

/// Ends the app and starts it again, asked first in `window` while something runs.
pub(crate) fn start_again(window: &mut Window, cx: &mut App) {
    if let Some(hwnd) = core_bridge::hwnd_of(window) {
        compact::save_place(hwnd);
    }
    end_and(launch, window, cx);
}

/// [`start_again`], which starts the next one with `launch`. Nothing starts and nothing ends if the question is
/// cancelled.
pub(crate) fn end_and(launch: impl Fn() -> std::io::Result<()> + 'static, window: &mut Window, cx: &mut App) {
    // What a properties window is writing is written to its end.
    let launch = Rc::new(launch);
    let leave = move |cx: &mut App| {
        let launch = launch.clone();
        when_saved(cx, move |cx| leave(&*launch, cx));
    };
    let later = leave.clone();
    if closing::may_close_or(window, cx, move |_, cx| later(cx)) {
        leave(cx);
    }
}

/// Quits once the next one runs. Without it the app stays.
fn leave(launch: &dyn Fn() -> std::io::Result<()>, cx: &mut App) {
    match launch() {
        Ok(()) => {
            updates::not_this_time(cx);
            cx.quit();
        }
        Err(error) => {
            let note = Notification::error(error.to_string()).title(t!("Couldn't start {app} again", app = NAME));
            // Not in the middle of the window's own update.
            cx.defer(move |cx| notices::say(note, cx));
        }
    }
}

/// The argument with which the next one waits for this process.
pub(crate) fn after_this() -> String {
    format!("{AFTER}{}", std::process::id())
}

/// Starts this program, to wait for this process.
///
/// # Errors
///
/// When Windows doesn't say which program this is, or doesn't start it.
fn launch() -> std::io::Result<()> {
    std::process::Command::new(std::env::current_exe()?)
        .args(glint_core::profile::own_argument())
        .arg(after_this())
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn after_waits_for_the_process_and_not_for_ever() {
        let mut other = Command::new("cmd")
            .args(["/d", "/c", "set /p line="])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(!wait_for(other.id(), Duration::from_millis(50)), "it still runs");
        drop(other.stdin.take());
        assert!(wait_for(other.id(), Duration::from_secs(30)));
        other.wait().unwrap();
        // Ids are multiples of four, so this is nobody's.
        assert!(wait_for(u32::MAX, PATIENCE));
    }

    #[test]
    fn only_a_start_after_another_says_so() {
        assert_eq!(process_in(OsStr::new("--after=1234")), Some(1234));
        for other in ["--after", "--after=", "--after=x", "--tray", "C:\\x", "1234"] {
            assert_eq!(process_in(OsStr::new(other)), None, "{other}");
            assert!(!wait_for_the_last(Some(OsStr::new(other))));
        }
        assert!(!wait_for_the_last(None));
    }
}
