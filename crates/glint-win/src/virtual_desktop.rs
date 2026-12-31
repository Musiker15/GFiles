//! Windows' virtual desktops.

use crate::com;
use crate::window::Hwnd;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

/// Whether `window`, of any process, is on the desktop shown now. One that is on every desktop is. `None` when Windows
/// can't tell, as of a window that was never shown.
///
/// The shell answers, which can take a while: call it off the UI thread.
#[must_use]
pub fn is_on_current(window: Hwnd) -> Option<bool> {
    com::mta();
    // SAFETY: the class and the interface are the pair the shell documents, and the object is released when dropped.
    let desktops: IVirtualDesktopManager =
        unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok()?;
    // SAFETY: a method of a live object, which checks the handle.
    let here = unsafe { desktops.IsWindowOnCurrentVirtualDesktop(window.get()) }.ok()?;
    Some(here.as_bool())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_isnt_there_is_on_no_desktop() {
        assert_eq!(is_on_current(Hwnd::from_raw(0)), None);
    }
}
