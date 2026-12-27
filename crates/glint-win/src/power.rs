//! Keeping the PC awake while something is at work that a sleep would interrupt.

use crate::error::{CallError, Named};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
use windows::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
use windows::core::PWSTR;

/// While this lives, the PC doesn't fall asleep by itself. The screen may still go dark, and closing the lid or
/// choosing Sleep still puts it to sleep.
#[derive(Debug)]
pub struct Awake(OwnedHandle);

impl Awake {
    /// Keeps the PC awake for `reason`, which `powercfg /requests` shows.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take the request.
    pub fn new(reason: &str) -> Result<Self, CallError> {
        let mut reason: Vec<u16> = reason.encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        // SAFETY: `context` and the text it points to, which ends in a zero, outlive the call. Windows copies both.
        let request = unsafe { PowerCreateRequest(&raw const context) }.named("PowerCreateRequest")?;
        // SAFETY: PowerCreateRequest just returned this handle, and nothing else owns or closes it.
        let request = Self(unsafe { OwnedHandle::from_raw_handle(request.0) });
        // SAFETY: the handle is an open power request.
        unsafe { PowerSetRequest(request.raw(), PowerRequestSystemRequired) }.named("PowerSetRequest")?;
        Ok(request)
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        // SAFETY: the handle is an open power request, closed only after this. One that wasn't set only fails here, and
        // closing the handle ends the request either way.
        let _ = unsafe { PowerClearRequest(self.raw(), PowerRequestSystemRequired) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_takes_a_request_again_and_again() {
        for _ in 0..3 {
            let first = Awake::new("a test").unwrap();
            let _second = Awake::new("another test").unwrap();
            drop(first);
        }
    }
}
