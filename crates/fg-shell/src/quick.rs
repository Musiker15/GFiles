//! Quick search: Glint's small window over any program, by a key that Windows hands to GFiles wherever it is pressed
//! (after `start_quick_search` in `glint-ui/src/startup.rs` and `startup/tray_settings.rs`). The key is off until someone
//! chooses one; the icon in the notification area opens the window either way.

pub(crate) mod finds;
mod pages;

use crate::{background, notices};
use fg_views::quick_keys::Taken;
use glint_explorer::explorer::{self, LaunchTarget};
use glint_explorer::platform::tray::HotkeyError;
use glint_explorer::{core_bridge, state};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::components::quick_search::{self, QuickSearchEvent};
use std::path::Path;
use std::sync::Arc;

/// Where something that was found is shown: a folder in a tab of its own, a file selected in its folder.
pub(crate) fn target_of(path: &Path, dir: bool) -> LaunchTarget {
    let place = Location::from_path(path);
    if dir {
        return LaunchTarget {
            path: place,
            select: None,
        };
    }
    LaunchTarget {
        path: place.parent(),
        select: Some(path.to_path_buf()),
    }
}

/// Hears what the window asks for.
pub(crate) fn init(cx: &mut App) {
    let hub = quick_search::init(cx);
    finds::init(cx);
    cx.subscribe(&hub, |_, event: &QuickSearchEvent, cx| {
        if let QuickSearchEvent::Reveal { path, dir } = event {
            let target = target_of(path, *dir);
            explorer::explorer(cx).update(cx, |e, cx| {
                e.open_requested(&[target], cx);
            });
            core_bridge::post_to_ui(background::reveal);
        }
    })
    .detach();
}

/// The app was started for quick search.
struct First;

impl Global for First {}

/// Has quick search open as soon as the app can be reached: it was started for that.
pub fn starts_with_search(cx: &mut App) {
    cx.set_global(First);
}

/// The app can be reached now.
pub(crate) fn open_first(cx: &mut App) {
    if cx.has_global::<First>() {
        cx.remove_global::<First>();
        quick_search::toggle(cx);
    }
}

/// The key as it was last asked for, and where a change is asked for.
struct Asked {
    last: Option<String>,
    asks: async_channel::Sender<Option<String>>,
}

impl Global for Asked {}

/// Has Windows hand the key of the settings to the app, now and whenever it changes, through `set`. That is called off
/// the UI thread, once at a time, and of several changes waiting only the last is made. A key that another program has is
/// said, but not at the start of a portable copy: the installed one has it, as a rule.
pub(crate) fn follow_key(
    cx: &mut App,
    portable: bool,
    set: impl Fn(Option<&str>) -> Result<(), HotkeyError> + Send + Sync + 'static,
) {
    let (asks, heard) = async_channel::unbounded::<Option<String>>();
    let set = Arc::new(set);
    cx.spawn(async move |cx| {
        let mut at_start = true;
        let mut warm = false;
        while let Ok(mut wanted) = heard.recv().await {
            while let Ok(later) = heard.try_recv() {
                wanted = later;
            }
            let (set, key) = (set.clone(), wanted.clone());
            let done = cx.background_spawn(async move { set(key.as_deref()) }).await;
            let silent = std::mem::take(&mut at_start) && portable;
            cx.update(|cx| {
                cx.set_global(Taken(wanted.clone().filter(|_| done.is_err())));
                cx.refresh_windows();
                match done {
                    // The first press then shows a window that is there.
                    Ok(()) if wanted.is_some() && !std::mem::replace(&mut warm, true) => {
                        quick_search::warm(cx);
                        finds::warm(cx);
                    }
                    Err(error) if !silent => notices::say(
                        Notification::error(error.to_string()).title(t!("Couldn't set the quick search shortcut")),
                        cx,
                    ),
                    _ => {}
                }
            });
        }
    })
    .detach();
    // Windows has none of this run yet.
    cx.set_global(Asked { last: None, asks });
    ask(cx);
    cx.observe_global::<state::UiState>(ask).detach();
}

/// Asks for the key once more, if another program had it: it may be free by now.
pub(crate) fn ask_again(cx: &mut App) {
    let taken = cx.try_global::<Taken>().is_some_and(|taken| taken.0.is_some());
    if taken && let Some(asked) = cx.try_global::<Asked>() {
        asked.asks.try_send(asked.last.clone()).ok();
    }
}

fn ask(cx: &mut App) {
    let wanted = state::settings(cx).quick_shortcut.clone();
    let asked = cx.global_mut::<Asked>();
    if asked.last != wanted {
        asked.last.clone_from(&wanted);
        // The loop that takes it ends with the app.
        asked.asks.try_send(wanted).ok();
    }
}

/// A window was closed. The hidden one of quick search doesn't keep the app running alone.
pub(crate) fn window_closed(cx: &mut App) {
    let windows = cx.windows();
    if windows.is_empty() {
        crate::end(cx);
    } else if windows.into_iter().all(|one| quick_search::is_quick_window(cx, one)) {
        // Its end comes by here again.
        quick_search::close(cx);
    }
}
