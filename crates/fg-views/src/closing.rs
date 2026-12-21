//! Closing a window, which ends its process: with a copy, a move or a delete still running it is asked first (after
//! `copying` and `ask_before_quitting` in `glint-ui/src/startup.rs`).

use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::copy_queue::CopyQueue;
use glint_views::dialogs::{self, Question};

/// The window's copy queue, whose jobs are work too.
struct Queue(WeakEntity<CopyQueue>);

impl Global for Queue {}

/// Counts the jobs of `queue` as work that closing would stop.
pub fn watch_queue(cx: &mut App, queue: &Entity<CopyQueue>) {
    cx.set_global(Queue(queue.downgrade()));
}

fn working(cx: &App) -> bool {
    explorer::explorer(cx).read(cx).busy_count() > 0
        || cx
            .try_global::<Queue>()
            .and_then(|queue| queue.0.upgrade())
            .is_some_and(|queue| queue.read(cx).running())
}

/// Whether `window` may close now. While something runs it may not, and the question whether to close it anyway is
/// shown, whose yes closes it.
pub fn may_close(window: &mut Window, cx: &mut App) -> bool {
    if !working(cx) {
        return true;
    }
    dialogs::confirm(
        window,
        cx,
        t!("Close the window?"),
        t!("A copy, a move or a delete is still running, and closing the window stops it where it is."),
        t!("Close anyway"),
        Question::Danger,
        |window, _| window.remove_window(),
    );
    false
}

/// Closes `window`, asked first if something runs in it.
pub fn close(window: &mut Window, cx: &mut App) {
    if may_close(window, cx) {
        window.remove_window();
    }
}
