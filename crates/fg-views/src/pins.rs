//! What is pinned to the sidebar. As in Files that is what Windows has in Quick access, so File Explorer shows the same.
//! Glint's own list, which the menus go by, follows it. A profile beside the first one has pins of its own, and there
//! that list is all there is.

use crate::choices::choices;
use crate::pin_groups;
use crate::sources::Sources;
use glint_explorer::explorer::Fut;
use glint_explorer::persistence::{self, FollowsToo};
use glint_explorer::platform::secondary;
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
    cx.set_global(FollowsToo(pin_groups::follow));
    cx.set_global(Elsewhere(|place, on, window, cx| {
        set(vec![place.clone()], on, window, cx);
    }));
}

/// Whether the pins are this app's own, and not Windows'.
fn are_own() -> bool {
    glint_core::profile::id().is_some()
}

/// What is pinned, from `sources` or from the app's own list. None when Windows can't say.
pub(crate) fn read(sources: &Rc<dyn Sources>, cx: &App) -> Fut<Option<Vec<Location>>> {
    if are_own() {
        let own = persistence::app(cx).map(|app| app.pinned.clone()).unwrap_or_default();
        return Box::pin(std::future::ready(Some(own)));
    }
    sources.pinned()
}

/// Pins `places` in the app's own list, or takes them out.
fn set_own(places: Vec<Location>, on: bool, window: &mut Window, cx: &mut App) {
    let set = persistence::try_update_app(cx, |app| {
        for place in places {
            app.pinned.retain(|pin| !pin.same(&place));
            if on {
                app.pinned.push(place);
            }
        }
    });
    if set.is_err() {
        let title = if on {
            t!("Couldn't pin the folder")
        } else {
            t!("Couldn't unpin the folder")
        };
        let note = Notification::error(t!("Only the profile's first window can change what is pinned.")).title(title);
        return window.push_notification(note, cx);
    }
    if cx.has_global::<Pins>() {
        cx.update_global::<Pins, _>(|pins, _| pins.changed += 1);
    }
}

/// Pins `places`, or unpins them, one after the other. `window` says when one couldn't be.
pub fn set(places: Vec<Location>, on: bool, window: &mut Window, cx: &mut App) {
    if !on
        && places
            .iter()
            .any(|place| pin_groups::of(&choices(cx).pin_groups, place).is_some())
    {
        pin_groups::change(cx, |groups| pin_groups::take_out(groups, &places));
    }
    if are_own() {
        return set_own(places, on, window, cx);
    }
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

/// The pins as a later window has read them.
struct Seen(Vec<Location>);

impl Global for Seen {}

/// What is pinned, as this window shows it.
pub(crate) fn known(cx: &App) -> &[Location] {
    match cx.try_global::<Seen>() {
        Some(seen) if secondary::is_secondary() => &seen.0,
        _ => persistence::app(cx).map_or(&[], |app| &app.pinned),
    }
}

/// These are the pins there are, as they were just read.
pub(crate) fn seen(pins: &[Location], cx: &mut App) {
    if secondary::is_secondary() {
        // It keeps nothing itself, and what the first window keeps can be older.
        cx.set_global(Seen(pins.to_vec()));
        return;
    }
    if persistence::app(cx).is_some_and(|app| app.pinned != pins) {
        persistence::update_app(cx, |app| app.pinned = pins.to_vec());
    }
}

/// What the pinned place `place` is called in the sidebar, if it was given a name of its own there.
pub(crate) fn name(place: &Location, cx: &App) -> Option<String> {
    persistence::app(cx)?.pin_name(place).map(String::from)
}
