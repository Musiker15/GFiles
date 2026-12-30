//! The Windows build this process runs on, the processor it was made for, the memory that is free, and whether the session is ending.

use crate::error::{CallError, Named};
use glint_num::size_u32;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::{
    GlobalMemoryStatusEx, IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_ARM64, MEMORYSTATUSEX, OSVERSIONINFOW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, IsWow64Process2};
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

/// Whether the PC has an ARM processor, also when this process was made for another one and Windows translates it.
///
/// # Errors
///
/// When Windows can't say.
pub fn is_arm64() -> Result<bool, CallError> {
    let (mut process, mut native) = (IMAGE_FILE_MACHINE::default(), IMAGE_FILE_MACHINE::default());
    // SAFETY: the handle of this process needs no closing, and both values are local, which the call writes.
    unsafe { IsWow64Process2(GetCurrentProcess(), &raw mut process, Some(&raw mut native)) }
        .named("IsWow64Process2")?;
    Ok(native == IMAGE_FILE_MACHINE_ARM64)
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
    fn a_program_made_for_arm_runs_on_nothing_else() {
        let is_arm = is_arm64().unwrap();
        assert!(is_arm || cfg!(not(target_arch = "aarch64")));
    }

    #[test]
    fn the_processor_is_the_one_that_windows_was_set_up_with() {
        // Not the variable of this process, which is x64's where Windows translates it.
        let environment = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
        let key = windows_registry::LOCAL_MACHINE.open(environment).unwrap();
        let processor = key.get_string("PROCESSOR_ARCHITECTURE").unwrap();
        assert_eq!(is_arm64().unwrap(), processor == "ARM64");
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
