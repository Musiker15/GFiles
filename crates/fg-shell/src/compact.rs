//! The small window that stays in front of all others (Files' compact overlay,
//! `Actions/Global/EnterCompactOverlayAction.cs`), for dropping files into while working in another program. Only the tabs,
//! the address and the files are in it. Where the big window was is kept for as long as the app runs, and saved before,
//! so that a start never begins with the small one. Closed while the app runs on, it comes back big as well.

use crate::window::FilesWindow;
use glint_explorer::core_bridge;
use glint_explorer::platform::{file_dialog, window_state};
use glint_kit::interface_size;
use glint_kit::kit::prelude::*;
use glint_model::num::saturating_i32;
use glint_win::window::{Hwnd, Placement, Rect, Show};
use std::sync::{Mutex, PoisonError};

/// As small as the window gets, in pixels at 100 %. Files has 400 by 350.
const SIZE: (f32, f32) = (520., 360.);
/// The air to the edges of the screen.
const AIR: f32 = 16.;

/// Where the big window was, while the small one is there.
static BEFORE: Mutex<Option<Placement>> = Mutex::new(None);

/// Whether the window is the small one.
pub(crate) fn is_on() -> bool {
    BEFORE.lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// The place of a small window of `width` and `height` on a screen with the work area `area`: at its top end, as Windows
/// puts such windows, with `air` to the edges.
fn place(area: Rect, (width, height): (i32, i32), air: i32) -> Rect {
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
    // The window of a program's dialog keeps its size for the next one.
    if on == is_on() || window.is_fullscreen() || file_dialog::is_one(cx) {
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
    // Drawn at another size, it is that much bigger.
    let scale = interface_size::scale_at(hwnd.dpi());
    let scaled = |length: f32| saturating_i32((length * scale).round());
    let (size, air) = ((scaled(SIZE.0), scaled(SIZE.1)), scaled(AIR));
    hwnd.move_to(place(area, size, air)).ok();
    // Windows doesn't let it get smaller than its least size, which has the border in it.
    if let Ok(now) = hwnd.rect() {
        let real = (now.right - now.left, now.bottom - now.top);
        if real != size {
            hwnd.move_to(place(area, real, air)).ok();
        }
    }
}

/// Hides the window, and has it come back as the big one.
pub(crate) fn hide(hwnd: Hwnd, cx: &App) {
    let small = BEFORE.lock().unwrap_or_else(PoisonError::into_inner).take().is_some();
    let data = window_state::data_dir(&cx.global::<core_bridge::Core>().app).filter(|_| small);
    // Hiding sends the window messages: not in the middle of one.
    core_bridge::post_to_ui(move || {
        hwnd.show(Show::Hidden);
        if let Some(data) = data {
            hwnd.set_topmost(false);
            window_state::restore_hwnd(hwnd, &data);
        }
    });
}

fn grow(hwnd: Hwnd, before: Placement) {
    hwnd.set_topmost(false);
    let show = if before.maximized {
        Show::Maximized
    } else {
        Show::Normal
    };
    hwnd.set_normal_place(before.normal, show).ok();
    // On a screen with another scale Windows changes the size once it is there.
    if !before.maximized && hwnd.placement().is_ok_and(|now| now.normal != before.normal) {
        hwnd.set_normal_place(before.normal, show).ok();
    }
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
        assert_eq!(place(rect(0, 0, 1920, 1040), (520, 360), 16), rect(1384, 16, 1904, 376));
        assert_eq!(
            place(rect(0, 0, 3840, 2080), (1040, 720), 32),
            rect(2768, 32, 3808, 752)
        );
        // An interface of 150 % on a second screen to the left.
        assert_eq!(
            place(rect(-1920, 100, 0, 1140), (780, 540), 24),
            rect(-804, 124, -24, 664)
        );
    }

    #[test]
    fn on_a_screen_that_is_smaller_it_begins_at_the_corner() {
        assert_eq!(place(rect(0, 0, 400, 300), (520, 360), 16), rect(0, 0, 520, 360));
    }
}
