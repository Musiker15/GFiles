//! The state of the mouse's buttons and of the Shift, Ctrl, Alt and Windows keys, and how long nobody has used any of them.

use glint_num::size_u32;
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyState, GetLastInputInfo, LASTINPUTINFO, VIRTUAL_KEY, VK_CONTROL,
    VK_LBUTTON, VK_LWIN, VK_MENU, VK_RBUTTON, VK_RWIN, VK_SHIFT,
};

/// Whether the left or the right mouse button is down now, whichever of them is the primary one.
#[must_use]
pub fn left_or_right_button_down() -> bool {
    key_held(VK_LBUTTON) || key_held(VK_RBUTTON)
}

/// How long after one press of a button another one still makes a double click with it, as Windows is set.
#[must_use]
pub fn double_click_time() -> Duration {
    // SAFETY: a number only.
    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }))
}

/// How long ago somebody last used the mouse, the keyboard, a pen or a finger, in whatever program that was.
#[must_use]
pub fn idle() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_u32::<LASTINPUTINFO>(),
        dwTime: 0,
    };
    // SAFETY: the structure is this function's own, and says how big it is.
    if !unsafe { GetLastInputInfo(&raw mut last) }.as_bool() {
        return Duration::ZERO;
    }
    // SAFETY: a number only.
    since(last.dwTime, unsafe { GetTickCount() })
}

/// How long before `now` the input at `then` came, both in milliseconds of Windows' clock. It starts over at zero every
/// 49.7 days, and an input that a program makes says itself when it came, which can be a little after `now`.
fn since(then: u32, now: u32) -> Duration {
    let ago = now.wrapping_sub(then);
    Duration::from_millis(if ago > u32::MAX / 2 { 0 } else { ago.into() })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_nobody_has_used_the_pc_counts_over_the_clocks_start() {
        for (then, now, ago) in [
            (1_000, 1_000, 0),
            (1_000, 61_000, 60_000),
            (u32::MAX - 499, 500, 1_000),
            // An input that says it came later than now.
            (1_015, 1_000, 0),
            (5, u32::MAX - 5, 0),
        ] {
            assert_eq!(since(then, now), Duration::from_millis(ago), "{then} {now}");
        }
        // Whatever it is here, it began after the PC did, and time only adds to it as long as nobody uses it.
        assert!(idle() < Duration::from_hours(25 * 24));
    }
}
