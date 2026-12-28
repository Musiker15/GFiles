//! The state of the mouse's buttons and of the Shift, Ctrl, Alt and Windows keys.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RBUTTON, VK_RWIN, VK_SHIFT,
};

/// Whether the left or the right mouse button is down now, whichever of them is the primary one.
#[must_use]
pub fn left_or_right_button_down() -> bool {
    key_held(VK_LBUTTON) || key_held(VK_RBUTTON)
}

/// Whether Shift was down as of the latest keyboard message this thread read, rather than now.
#[must_use]
pub fn shift_down() -> bool {
    key_down(VK_SHIFT)
}

/// Whether Ctrl was down as of the latest keyboard message this thread read, rather than now.
#[must_use]
pub fn control_down() -> bool {
    key_down(VK_CONTROL)
}

/// Whether Shift is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn shift_held() -> bool {
    key_held(VK_SHIFT)
}

/// Whether Ctrl is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn control_held() -> bool {
    key_held(VK_CONTROL)
}

/// Whether Alt is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn alt_held() -> bool {
    key_held(VK_MENU)
}

/// Whether a Windows key is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn win_held() -> bool {
    key_held(VK_LWIN) || key_held(VK_RWIN)
}

fn key_held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a number only.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    // The state's top bit is set while the key is down.
    state < 0
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a number only.
    let state = unsafe { GetKeyState(i32::from(key.0)) };
    // The state's top bit is set while the key is down.
    state < 0
}
