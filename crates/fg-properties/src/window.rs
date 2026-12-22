//! What the properties window needs of Windows for itself.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_MAXIMIZEBOX};

/// Takes away that `window`, a window of this thread, can be maximized, by a double click on its title or by a key. It
/// can still be made larger.
pub fn never_maximized(window: isize) {
    let hwnd = HWND(window as *mut _);
    let maximize = WS_MAXIMIZEBOX.0.cast_signed() as isize;
    // SAFETY: both calls take any handle, and fail on one that is no window. The style is the window's own but for a bit.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if style != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !maximize);
        }
    }
}
