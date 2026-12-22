//! What calls to the shell's objects have in common.

use glint_win::com::Sta;
use std::io;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::PWSTR;

/// Runs `work` on a thread of its own in a single-threaded apartment, which the shell's classes want that read and
/// write files. The threads work is done on in the background may be in the other one already.
///
/// # Errors
///
/// When the thread can't be made, or `work` fails.
pub(crate) fn in_sta<T: Send>(work: impl FnOnce() -> io::Result<T> + Send) -> io::Result<T> {
    std::thread::scope(|threads| {
        let working = std::thread::Builder::new()
            .name("shell".into())
            .spawn_scoped(threads, || {
                let _apartment = Sta::enter().map_err(io::Error::other)?;
                work()
            })?;
        working
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the shell's thread panicked")))
    })
}

/// `error` as Windows' own calls give it: an object says "sharing violation" by another number than `CreateFileW`.
pub(crate) fn os_error(error: windows::core::Error) -> io::Error {
    /// The part of an `HRESULT` that says it holds a code of Windows' own calls.
    const WIN32: u32 = 0x8007;
    let code = error.code().0.cast_unsigned();
    match i32::try_from(code & 0xFFFF) {
        Ok(plain) if code >> 16 == WIN32 => io::Error::from_raw_os_error(plain),
        _ => error.into(),
    }
}

/// The text at `given`, which is freed.
///
/// # Safety
///
/// `given` is null or ends in a zero, was given by a call that leaves it to the caller, and isn't used again.
pub(crate) unsafe fn taken(given: PWSTR) -> String {
    if given.is_null() {
        return String::new();
    }
    // SAFETY: it isn't null and ends in a zero, as the caller says.
    let read = display(unsafe { given.as_wide() });
    // SAFETY: it is the caller's to free, and this is the one time.
    unsafe { CoTaskMemFree(Some(given.as_ptr().cast())) };
    read
}

/// `units` as text, with a mark for what is none.
pub(crate) fn display(units: &[u16]) -> String {
    glint_win::text::from_wide(units).display().to_string()
}
