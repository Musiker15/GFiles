//! The small window that stays in front of all others (Files' compact overlay,
//! `Actions/Global/EnterCompactOverlayAction.cs`), for dropping files into while working in another program. Only the tabs,
//! the address and the files are in it. Where the big window was is kept for as long as the app runs, and saved before,
//! so that a start never begins with the small one.

use crate::window::FilesWindow;
use glint_explorer::core_bridge;
use glint_explorer::platform::window_state;
use glint_kit::kit::prelude::*;
use glint_win::window::{Hwnd, Placement, Rect, Show};
use std::sync::{Mutex, PoisonError};

/// As small as the window gets, in pixels at 100 %. Files has 400 by 350.
const SIZE: (i32, i32) = (520, 360);
/// The air to the edges of the screen.
const AIR: i32 = 16;

/// Where the big window was, while the small one is there.
static BEFORE: Mutex<Option<Placement>> = Mutex::new(None);

/// Whether the window is the small one.
pub(crate) fn is_on() -> bool {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// The place of the small window on a screen with the work area `area` at `dpi`: at its top end, as Windows puts such
/// windows.
fn place(area: Rect, dpi: u32) -> Rect {
    let scaled = |length: i32| i32::try_from(i64::from(length) * i64::from(dpi) / 96).unwrap_or(length);
    let (width, height, air) = (scaled(SIZE.0), scaled(SIZE.1), scaled(AIR));
    // On a small screen it takes what there is.
    let left = (area.right - air - width).max(area.left);
    let top = (area.top + air).min(area.bottom - height).max(area.top);
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// Makes the window small and keeps it in front, or puts it back where it was.
pub(crate) fn set(on: bool, window: &mut Window, cx: &mut Context<FilesWindow>) {
    if on == is_on() || window.is_fullscreen() {
        return;
    }
    let Some(hwnd) = core_bridge::hwnd_of(window) else {
        return;
    };
    let before = if on {
        // A start in the meantime, after a crash say, has the big one.
        window_state::save_hwnd(hwnd);
        let Ok(placement) = hwnd.placement() else { return };
        BEFORE.lock().unwrap_or_else(PoisonError::into_inner).replace(placement);
        None
    } else {
        BEFORE.lock().unwrap_or_else(PoisonError::into_inner).take()
    };
    // Moving a window sends it messages: not in the middle of one.
    core_bridge::post_to_ui(move || match before {
        None => shrink(hwnd),
        Some(before) => grow(hwnd, before),
    });
    cx.notify();
}

/// Keeps where the window is for the next start. The small one's place isn't kept: the big one's was when it shrank.
pub(crate) fn save_place(hwnd: Hwnd) {
    if !is_on() {
        window_state::save_hwnd(hwnd);
    }
}

fn shrink(hwnd: Hwnd) {
    let Ok(area) = hwnd.monitor_work_area() else { return };
    // A maximized window can't have another size.
    hwnd.show(Show::Normal);
    hwnd.set_topmost(true);
    hwnd.move_to(place(area, hwnd.dpi())).ok();
}

fn grow(hwnd: Hwnd, before: Placement) {
    hwnd.set_topmost(false);
    let show = if before.maximized {
        Show::Maximized
    } else {
        Show::Normal
    };
    hwnd.set_normal_place(before.normal, show).ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn it_is_at_the_top_end_of_its_screen_whatever_the_scale() {
        assert_eq!(place(rect(0, 0, 1920, 1040), 96), rect(1384, 16, 1904, 376));
        assert_eq!(place(rect(0, 0, 3840, 2080), 192), rect(2768, 32, 3808, 752));
        // A second screen to the left.
        assert_eq!(place(rect(-1920, 100, 0, 1140), 96), rect(-536, 116, -16, 476));
    }

    #[test]
    fn on_a_screen_that_is_smaller_it_begins_at_the_corner() {
        assert_eq!(place(rect(0, 0, 400, 300), 96), rect(0, 0, 520, 360));
    }
}
