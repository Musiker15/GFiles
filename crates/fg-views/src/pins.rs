//! What is pinned to the sidebar. As in Files that is what Windows has in Quick access, so File Explorer shows the same.
//! Glint's own list, which the menus go by, follows it.

use crate::sources::Sources;
use glint_explorer::persistence;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::components::sidebar::pins::Elsewhere;
use std::rc::Rc;

/// Where pins are kept, and how often they were changed here. Who shows them observes it, and reads them again.
pub struct Pins {
    sources: Rc<dyn Sources>,
    changed: usize,
}

impl Global for Pins {}

/// Pins through `sources` from now on.
pub fn init(sources: Rc<dyn Sources>, cx: &mut App) {
    cx.set_global(Pins { sources, changed: 0 });
    cx.set_global(Elsewhere(|place, on, window, cx| {
        set(vec![place.clone()], on, window, cx);
    }));
}

/// Pins `places`, or unpins them, one after the other. `window` says when one couldn't be.
pub fn set(places: Vec<Location>, on: bool, window: &mut Window, cx: &mut App) {
    let Some(sources) = cx.try_global::<Pins>().map(|pins| pins.sources.clone()) else {
        return;
    };
    window
        .spawn(cx, async move |cx| {
            let mut failed = None;
            for place in places {
                if let Err(reason) = sources.pin(&place, on).await {
                    failed = Some((place, reason));
                }
            }
            cx.update(|window, cx| {
                cx.update_global::<Pins, _>(|pins, _| pins.changed += 1);
                if let Some((place, reason)) = failed {
                    let name = place.base_name().into_owned();
                    let title = if on {
                        t!("Couldn't pin “{name}”", name = name)
                    } else {
                        t!("Couldn't unpin “{name}”", name = name)
                    };
                    window.push_notification(Notification::error(reason).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

/// These are the pins there are, as they were just read.
pub(crate) fn seen(pins: &[Location], cx: &mut App) {
    if persistence::app(cx).is_some_and(|app| app.pinned != pins) {
        persistence::update_app(cx, |app| app.pinned = pins.to_vec());
    }
}

/// What the pinned place `place` is called in the sidebar, if it was given a name of its own there.
pub(crate) fn name(place: &Location, cx: &App) -> Option<String> {
    persistence::app(cx)?.pin_name(place).map(String::from)
}
