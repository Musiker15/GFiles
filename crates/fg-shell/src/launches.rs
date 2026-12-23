//! What a later start of the app asks of the one that runs (after `hear_later_launches` in `glint-ui/src/startup.rs`):
//! folders from File Explorer or another app, Win+E, and Settings for a secondary window. A second start ends at once.

use crate::actions::explorer;
use crate::window::FilesWindow;
use crate::{background, settings_tab};
use fg_views::settings;
use glint_explorer::core_bridge;
use glint_explorer::explorer::LaunchTarget;
use glint_explorer::platform::launch::{self, LaunchEvent};
use glint_kit::kit::prelude::*;
use glint_model::location::Location;
use std::path::PathBuf;

/// A launch names its folders and files as text.
pub(crate) fn target(target: &launch::Target) -> LaunchTarget {
    LaunchTarget {
        path: Location::parse(&target.path),
        select: target.select.as_ref().map(PathBuf::from),
    }
}

/// Answers later starts from now on, and first those that came since this one began. Once the first folders are open: the
/// tabs that come back with them would take the place of any that were there before.
pub(crate) fn hear(cx: &mut App) {
    let hub = launch::init(cx);
    cx.subscribe(&hub, |_, event: &LaunchEvent, cx| {
        answer(event, cx);
        // It came forward by now, but not as big as it was kept if it started in the tray.
        core_bridge::post_to_ui(background::reveal);
    })
    .detach();
    launch::hear_win_e();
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
        // GFiles has no window for it.
        LaunchEvent::QuickSearch => {}
    }
}
