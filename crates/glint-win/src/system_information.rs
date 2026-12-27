//! The Windows build this process runs on, the memory that is free, and whether the session is ending.

use crate::error::{CallError, Named};
use glint_num::size_u32;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX, OSVERSIONINFOW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN};

/// The build number of the Windows this process runs on, whatever compatibility mode the process is in.
///
/// # Errors
///
/// When Windows can't say.
pub fn windows_build() -> Result<u32, CallError> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_u32::<OSVERSIONINFOW>(),
        ..Default::default()
    };
    // SAFETY: `info` is a local OSVERSIONINFOW with its size set, as RtlGetVersion requires, which the call writes.
    unsafe { RtlGetVersion(&raw mut info) }.ok().named("RtlGetVersion")?;
    Ok(info.dwBuildNumber)
}

/// The bytes of memory that programs can take before Windows has to move others' to the disk.
///
/// # Errors
///
/// When Windows can't say.
pub fn available_memory() -> Result<u64, CallError> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_u32::<MEMORYSTATUSEX>(),
        ..Default::default()
    };
    // SAFETY: `status` is a local MEMORYSTATUSEX with its length set, as GlobalMemoryStatusEx requires, which the call
    // writes.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.named("GlobalMemoryStatusEx")?;
    Ok(status.ullAvailPhys)
}

/// Whether Windows is signing out, restarting or shutting down.
#[must_use]
pub fn shutting_down() -> bool {
    // SAFETY: no pointers.
    let ending = unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) };
    ending != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_is_one_of_windows_10_or_later() {
        // 10240 is the first build of Windows 10.
        assert!(windows_build().is_ok_and(|build| build >= 10240));
    }

    #[test]
    fn some_memory_is_free_while_tests_run() {
        assert!(available_memory().is_ok_and(|bytes| bytes > 1 << 20));
    }

    #[test]
    fn the_session_isnt_ending_while_tests_run() {
        assert!(!shutting_down());
    }
}
