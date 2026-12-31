//! A program that runs, to be closed as the X on its windows does, or ended.

use crate::error::{CallError, Named};
use crate::sync::wait;
use crate::window::{Hwnd, allow_to_front, each_top_level};
use std::ops::ControlFlow;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;
use windows::Win32::Foundation::{FILETIME, HANDLE, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetProcessTimes, IsProcessCritical, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, TerminateProcess,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
use windows::core::BOOL;

/// A running program that this process may end. Windows gives its number to no other while this is there.
#[derive(Debug)]
pub struct Program {
    process: OwnedHandle,
    id: u32,
}

impl Program {
    /// The program of process `id`, which began at `started` (a `FILETIME`'s ticks). `None` when it has ended, also when
    /// another process has its number now, when Windows needs it to run, and when this process isn't let end it, as one
    /// with an administrator's rights where this has none.
    #[must_use]
    pub fn open(id: u32, started: u64) -> Option<Self> {
        let rights = PROCESS_TERMINATE | PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: numbers only. The handle it gives is owned below.
        let process = unsafe { OpenProcess(rights, false, id) }.ok()?;
        // SAFETY: a handle just opened, which nothing else owns or closes.
        let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
        let program = Self { process, id };
        let is_it = program.started() == Some(started) && !program.is_critical();
        (is_it && !program.has_ended(Duration::ZERO)).then_some(program)
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.process.as_raw_handle())
    }

    /// When it began.
    fn started(&self) -> Option<u64> {
        let mut times = [FILETIME::default(); 4];
        let [made, exited, kernel, user] = &mut times;
        // SAFETY: the handle is open while `self` is there, and the times are locals the call writes.
        unsafe { GetProcessTimes(self.handle(), made, exited, kernel, user) }.ok()?;
        Some(ticks(times[0]))
    }

    /// Whether Windows stops when it ends.
    fn is_critical(&self) -> bool {
        let mut critical = BOOL(0);
        // SAFETY: the handle is open while `self` is there, and `critical` is a local the call writes.
        let known = unsafe { IsProcessCritical(self.handle(), &raw mut critical) };
        // What can't be told of is left alone.
        known.is_err() || critical.as_bool()
    }

    /// The windows it has on screen, minimized ones too, that a person could close, without its dialogs.
    fn windows(&self) -> Vec<Hwnd> {
        let mut windows = Vec::new();
        each_top_level(|window| {
            // Some programs have a hidden window that owns all the others.
            let on_its_own = window.owner().is_none_or(|owner| !owner.is_visible());
            if window.process_id() == self.id && window.is_visible() && on_its_own {
                windows.push(window);
            }
            ControlFlow::Continue(())
        });
        windows
    }

    /// Whether it has a window on screen.
    #[must_use]
    pub fn has_windows(&self) -> bool {
        !self.windows().is_empty()
    }

    /// Asks each of its windows to close, as the X on it does, and lets it come to the front with a question of its own.
    /// Whether one was asked: none is where the program has no window, or a dialog has to be answered first.
    #[must_use]
    pub fn ask_to_close(&self) -> bool {
        allow_to_front(self.id);
        let mut asked = false;
        for window in self.windows() {
            if window.is_enabled() {
                // SAFETY: Windows checks the handle, and the message has no pointers.
                asked |= unsafe { PostMessageW(Some(window.get()), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok();
            } else {
                window.bring_to_front();
            }
        }
        asked
    }

    /// Whether it has ended, after waiting up to `timeout` for that.
    #[must_use]
    pub fn has_ended(&self, timeout: Duration) -> bool {
        wait(self.process.as_handle(), timeout).unwrap_or(false)
    }

    /// Ends it at once. What it hasn't saved is lost.
    ///
    /// # Errors
    ///
    /// When Windows doesn't.
    pub fn end(&self) -> Result<(), CallError> {
        // SAFETY: the handle is open while `self` is there, and was opened with the right for this.
        unsafe { TerminateProcess(self.handle(), 1) }.named("TerminateProcess")
    }
}

/// A `FILETIME` as one number.
pub(crate) fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    /// A program without a window that runs until it is ended.
    fn runs() -> Child {
        Command::new("cmd.exe")
            .args(["/D", "/K"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a command prompt")
    }

    /// When `child` began.
    fn began(child: &Child) -> u64 {
        let mut times = [FILETIME::default(); 4];
        let [made, exited, kernel, user] = &mut times;
        // SAFETY: the child's handle is open, and the times are locals the call writes.
        unsafe { GetProcessTimes(HANDLE(child.as_raw_handle()), made, exited, kernel, user) }.expect("its times");
        ticks(times[0])
    }

    #[test]
    fn a_program_is_the_one_with_its_number_and_its_start() {
        let mut child = runs();
        let started = began(&child);
        assert!(
            Program::open(child.id(), started + 1).is_none(),
            "another one had the number"
        );
        let program = Program::open(child.id(), started).expect("the program");
        assert!(
            !program.has_windows() && !program.ask_to_close(),
            "it has nothing to ask"
        );
        assert!(!program.has_ended(Duration::from_millis(20)));
        program.end().expect("it ends");
        assert!(program.has_ended(Duration::from_secs(10)));
        assert!(Program::open(child.id(), started).is_none(), "it has ended");
        child.wait().expect("its end");
    }
}
