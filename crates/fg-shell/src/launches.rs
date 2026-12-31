//! What a later start of the app asks of the one that runs (after `hear_later_launches` in `glint-ui/src/startup.rs`):
//! folders from File Explorer or another app, Win+E, and Settings for a secondary window. A second start ends at once.

use crate::actions::explorer;
use crate::window::FilesWindow;
use crate::{background, look, profiles, settings_tab};
use fg_views::settings;
use glint_explorer::core_bridge;
use glint_explorer::explorer::LaunchTarget;
use glint_explorer::platform::launch::{self, LaunchEvent};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use glint_views::components::quick_search;
use std::path::PathBuf;

/// A launch names its folders and files as text.
pub(crate) fn target(target: &launch::Target) -> LaunchTarget {
    LaunchTarget {
        path: Location::parse(&target.path),
        select: target.select.as_ref().map(PathBuf::from),
    }
}

/// What later starts asked while the first folders weren't there yet: the tabs that come back with them would take the
/// place of any that were there before. None once they are.
struct Waiting(Option<Vec<LaunchEvent>>);

impl Global for Waiting {}

/// Hears later starts from now on, and those that came since this one began. The window comes forward at once; what they
/// ask for is done when the first folders are there ([`answer_waiting`]), which can take a while on a slow drive.
pub(crate) fn hear(cx: &mut App) {
    let hub = launch::init(cx);
    cx.subscribe(&hub, |_, event: &LaunchEvent, cx| {
        if matches!(event, LaunchEvent::QuickSearch | LaunchEvent::Change(_)) {
            // They need no folder, and the window stays where it is.
            return answer(event, cx);
        }
        heard(event.clone(), cx);
        // It came forward by now, but not as big as it was kept if it started in the tray.
        core_bridge::post_to_ui(background::reveal);
    })
    .detach();
    launch::hear_win_e_unless(profiles::opens_elsewhere);
}

/// Hears what the first window has this further one open, which is on the desktop in front (`desktops`).
pub(crate) fn hear_here(cx: &mut App) {
    let hub = launch::init(cx);
    cx.subscribe(&hub, |_, event: &LaunchEvent, cx| heard(event.clone(), cx))
        .detach();
}

pub(crate) fn heard(event: LaunchEvent, cx: &mut App) {
    match cx.try_global::<Waiting>() {
        Some(Waiting(Some(_))) => {
            if let Some(waiting) = &mut cx.global_mut::<Waiting>().0 {
                waiting.push(event);
            }
        }
        _ => answer(&event, cx),
    }
}

/// The first folders are there: does what was asked meanwhile, and from now on everything at once.
pub(crate) fn answer_waiting(cx: &mut App) {
    if !cx.has_global::<Waiting>() {
        return;
    }
    for event in cx.global_mut::<Waiting>().0.take().into_iter().flatten() {
        answer(&event, cx);
    }
}

/// From now on what later starts ask for waits for [`answer_waiting`].
pub(crate) fn wait(cx: &mut App) {
    cx.set_global(Waiting(Some(Vec::new())));
}

/// Does what a later start asks. The window has come forward by now.
pub(crate) fn answer(event: &LaunchEvent, cx: &mut App) {
    match event {
        LaunchEvent::Open(targets) => {
            let targets: Vec<_> = targets.iter().map(target).collect();
            // Win+E again, on the home page: it is what was asked for.
            let home = |target: &LaunchTarget| target.path.is_this_pc();
            if targets.iter().all(home) && FilesWindow::shows_home(cx) && settings::in_front(cx).is_none() {
                return;
            }
            explorer(cx, |e, cx| {
                e.open_requested(&targets, cx);
            });
        }
        LaunchEvent::Reveal(targets) => {
            let targets = targets.iter().map(target).collect();
            explorer(cx, |e, cx| {
                e.reveal_requested(targets, cx);
            });
        }
        LaunchEvent::Settings { section } => {
            if let Some(window) = cx.windows().first() {
                window
                    .update(cx, |_, window, cx| settings_tab::open(section.as_deref(), window, cx))
                    .ok();
            }
        }
        LaunchEvent::QuickSearch => quick_search::toggle(cx),
        LaunchEvent::Change(change) => look::keep_for_another(change, cx),
    }
}
