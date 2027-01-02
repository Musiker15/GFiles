//! Closing a window, which ends its process: with a copy, a move or a delete still running it is asked first (after
//! `copying` and `ask_before_quitting` in `glint-ui/src/startup.rs`).

use crate::database;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::copy_queue::CopyQueue;
use glint_views::components::preview::text::unsaved;
use glint_views::dialogs::{self, Question};
use std::rc::Rc;
use std::time::Duration;

/// The window's copy queue, whose jobs are work too.
struct Queue(WeakEntity<CopyQueue>);

impl Global for Queue {}

/// Counts the jobs of `queue` as work that closing would stop.
pub fn watch_queue(cx: &mut App, queue: &Entity<CopyQueue>) {
    cx.set_global(Queue(queue.downgrade()));
}

/// Says whether files are on their way to a server.
struct Sending(fn(&App) -> bool);

impl Global for Sending {}

/// Counts what `sending` says as work that closing would stop.
pub fn count_sending(cx: &mut App, sending: fn(&App) -> bool) {
    cx.set_global(Sending(sending));
}

/// Says whether programs have files of an open folder with a password open.
struct InUse(fn(&App) -> bool);

impl Global for InUse {}

/// Counts what `in_use` says as something that closing would harm: it locks the folder.
pub fn count_open(cx: &mut App, in_use: fn(&App) -> bool) {
    cx.set_global(InUse(in_use));
}

/// Whether programs have files of an open folder with a password open.
fn has_open(cx: &App) -> bool {
    cx.try_global::<InUse>().is_some_and(|in_use| in_use.0(cx))
}

/// Whether files are on their way to a server.
fn sends(cx: &App) -> bool {
    cx.try_global::<Sending>().is_some_and(|sending| sending.0(cx))
}

/// Whether something runs that closing would stop.
#[must_use]
pub fn working(cx: &App) -> bool {
    sends(cx) || copies(cx) || has_open(cx)
}

/// Whether a copy, a move or a delete runs.
fn copies(cx: &App) -> bool {
    explorer::explorer(cx).read(cx).busy_count() > 0
        || cx
            .try_global::<Queue>()
            .and_then(|queue| queue.0.upgrade())
            .is_some_and(|queue| queue.read(cx).running())
}

/// Whether all that runs are copies that can go on at the next start.
fn can_go_on(cx: &App) -> bool {
    explorer::explorer(cx).read(cx).busy_count() == 0
        && cx
            .try_global::<Queue>()
            .and_then(|queue| queue.0.upgrade())
            .is_some_and(|queue| queue.read(cx).can_go_on())
}

/// Does `then` as soon as nothing runs that it would stop. Nobody is asked: there may be nobody.
pub fn once_idle(cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    if !working(cx) {
        then(cx);
        return;
    }
    cx.spawn(async move |cx| {
        while cx.update(|cx| working(cx)) {
            cx.background_executor().timer(Duration::from_millis(500)).await;
        }
        cx.update(then);
    })
    .detach();
}

/// Whether `window` may close now. While something runs it may not, and the question whether to close it anyway is
/// shown, whose yes closes it.
pub fn may_close(window: &mut Window, cx: &mut App) -> bool {
    may_close_or(window, cx, |window, _| window.remove_window())
}

/// [`may_close`], where the question's yes does `yes`.
pub fn may_close_or(window: &mut Window, cx: &mut App, yes: impl Fn(&mut Window, &mut App) + 'static) -> bool {
    may_go(window, cx, &(Rc::new(yes) as Yes))
}

/// What a question's yes does.
type Yes = Rc<dyn Fn(&mut Window, &mut App)>;

/// [`may_close_or`]. A text that was changed in its preview and isn't saved is asked about first, then what else there is.
fn may_go(window: &mut Window, cx: &mut App, yes: &Yes) -> bool {
    if unsaved::is_any(cx) {
        let yes = yes.clone();
        let again: Yes = Rc::new(move |window, cx| {
            if may_go(window, cx, &yes) {
                yes(window, cx);
            }
        });
        unsaved::ask_before(window, cx, again);
        return false;
    }
    let yes = yes.clone();
    if !working(cx) && !database::has_unsaved(cx) {
        return true;
    }
    dialogs::confirm(
        window,
        cx,
        t!("Close the window?"),
        if !working(cx) {
            t!("Changes to a database aren't saved yet. Closing the window loses them.")
        } else if copies(cx) && can_go_on(cx) && !sends(cx) && !has_open(cx) {
            t!("Files are still being copied or moved. That stops now, and can go on when GFiles starts again.")
        } else if copies(cx) {
            t!("A copy, a move or a delete is still running, and closing the window stops it where it is.")
        } else if has_open(cx) {
            t!(
                "Programs still have files of a folder with a password open. Closing the window locks it, and what isn't saved there is lost."
            )
        } else {
            t!("Files are still on their way to a server. The rest goes there when GFiles starts again.")
        },
        t!("Close anyway"),
        Question::Danger,
        move |window, cx| yes(window, cx),
    );
    false
}

/// Says whether a window may close, and does what is to be done in place of it.
type Rule = fn(&mut Window, &mut App) -> bool;

struct Rules(Rule);

impl Global for Rules {}

/// Has [`close`] ask `rule` in place of [`may_close`]: where the app runs on, its window is hidden.
pub fn set_rule(cx: &mut App, rule: Rule) {
    cx.set_global(Rules(rule));
}

/// Closes `window`, if it may.
pub fn close(window: &mut Window, cx: &mut App) {
    let rule = cx.try_global::<Rules>().map_or(may_close as Rule, |rules| rules.0);
    if rule(window, cx) {
        window.remove_window();
    }
}
