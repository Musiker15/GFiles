//! The button in the taskbar: Back, Forward and Up under its preview, and its list of places (after
//! `glint-ui/src/startup/jump_list.rs`). How far a copy is, the copy queue draws there itself.

use crate::{NAME, profiles};
use glint_explorer::persistence::{self, Persistence};
use glint_explorer::platform::window_state::{self, LinkSpec, ThumbButton};
use glint_explorer::{core_bridge, explorer};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::rank::frecency;
use glint_model::store::AppState;
use glint_win::window::Hwnd;
use std::path::Path;
use std::time::Duration;

/// How many folders come after the pinned ones.
const MOST_USED: usize = 8;
/// Folders are visited in quick succession, and each new list is a file that Windows writes.
const QUIET: Duration = Duration::from_secs(5);

/// The list as it was last handed over, and when the next one is.
#[derive(Default)]
struct Listed {
    last: Option<(Vec<String>, Vec<String>)>,
    soon: Option<Task<()>>,
}

impl Global for Listed {}

/// Keeps both up to date for the first window, whose button is `hwnd`'s.
pub(crate) fn keep(hwnd: Hwnd, cx: &mut App) {
    keep_buttons(hwnd, cx);
    window_state::set_tasks(tasks());
    cx.set_global(Listed::default());
    list(cx);
    cx.observe_global::<Persistence>(|cx| {
        if cx.global::<Listed>().soon.is_some() {
            return;
        }
        let soon = cx.spawn(async move |cx| {
            cx.background_executor().timer(QUIET).await;
            cx.update(list);
        });
        cx.global_mut::<Listed>().soon = Some(soon);
    })
    .detach();
}

fn keep_buttons(hwnd: Hwnd, cx: &mut App) {
    let mut shown = None;
    let explorer = explorer::explorer(cx);
    let mut follow = move |explorer: &Entity<explorer::Explorer>, cx: &App| {
        let Some(tab) = explorer.read(cx).active_tab() else {
            return;
        };
        let now = (!tab.back.is_empty(), !tab.forward.is_empty(), !tab.is_this_pc());
        if shown.replace(now) != Some(now) {
            core_bridge::post_to_ui(move || window_state::set_thumb_buttons_hwnd(hwnd, now.0, now.1, now.2));
        }
    };
    // The first folder may be there already.
    follow(&explorer, cx);
    cx.observe(&explorer, move |explorer, cx| follow(&explorer, cx))
        .detach();
    let clicks = window_state::thumb_button_events();
    cx.spawn(async move |cx| {
        while let Ok(button) = clicks.recv().await {
            cx.update(|cx| {
                explorer::explorer(cx).update(cx, |explorer, cx| match button {
                    ThumbButton::Back => explorer.go_back(cx).detach(),
                    ThumbButton::Forward => explorer.go_forward(cx).detach(),
                    ThumbButton::Up => explorer.go_up(cx).detach(),
                });
            });
        }
    })
    .detach();
}

/// The places that are always in the list.
fn tasks() -> Vec<LinkSpec> {
    let own = std::env::current_exe().unwrap_or_default();
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let link = |args: &str, title: SharedString, icon: &Path, index| LinkSpec {
        args: args.to_owned(),
        description: t!("Open {name} in {app}", name = title, app = NAME).into(),
        title: title.into(),
        icon_path: icon.to_path_buf(),
        icon_index: index,
    };
    let images = Path::new(&windows).join(r"System32\imageres.dll");
    vec![
        link("\"this-pc:\"", t!("Home page"), &own, 0),
        link("\"shell:RecycleBinFolder\"", t!("Recycle Bin"), &images, -55),
    ]
}

/// The pinned folders, and those used the most that aren't pinned, the most used first.
fn places(app: &AppState, now: i64) -> (Vec<String>, Vec<String>) {
    let text = |place: &Location| place.text().into_owned();
    let mut used: Vec<(Location, f64)> = app
        .visits
        .iter()
        .map(|(key, visit)| (Location::from_map_key(key), frecency(visit, now)))
        .filter(|(folder, _)| !app.pinned.contains(folder))
        .collect();
    used.sort_by(|one, other| other.1.total_cmp(&one.1));
    let used = used.iter().take(MOST_USED).map(|(folder, _)| text(folder));
    (app.pinned.iter().map(text).collect(), used.collect())
}

/// Hands the list over, if it is another one than last time. All profiles have one button in the taskbar, so with several
/// there are no folders in it: those of one would show up in the others'.
pub(crate) fn list(cx: &mut App) {
    if !cx.has_global::<Listed>() {
        return;
    }
    let Some(now) = persistence::app(cx).map(|app| {
        if profiles::are_several() {
            Default::default()
        } else {
            places(app, now_ms())
        }
    }) else {
        return;
    };
    let listed = cx.global_mut::<Listed>();
    listed.soon = None;
    if listed.last.as_ref() != Some(&now) {
        listed.last = Some(now.clone());
        window_state::sync_jump_list_in_background(now.0, now.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::rank::Visit;

    #[test]
    fn the_folders_used_most_come_after_the_pinned_ones() {
        const NOW: i64 = 1_000_000_000_000;
        let mut app = AppState {
            pinned: vec![Location::parse("C:\\pinned")],
            ..AppState::default()
        };
        for (folder, count) in [("C:\\seldom", 1), ("C:\\often", 50), ("C:\\pinned", 90)] {
            let key = Location::parse(folder).map_key().into_owned();
            app.visits.insert(
                key,
                Visit {
                    count,
                    last: NOW - 1000,
                },
            );
        }
        for n in 0..20 {
            let key = Location::parse(&format!("C:\\once\\{n}")).map_key().into_owned();
            app.visits.insert(
                key,
                Visit {
                    count: 2,
                    last: NOW - 1000,
                },
            );
        }
        let (pinned, used) = places(&app, NOW);
        assert_eq!(pinned, ["C:\\pinned"]);
        assert_eq!((used[0].as_str(), used.len()), ("C:\\often", MOST_USED));
        assert!(!used.contains(&"C:\\seldom".to_string()) && !used.contains(&"C:\\pinned".to_string()));
    }

    #[test]
    fn the_fixed_places_are_ones_a_start_knows() {
        for task in tasks() {
            assert!(!task.args.contains("quick-search") && !task.description.contains("Glint"));
            assert!(["\"this-pc:\"", "\"shell:RecycleBinFolder\""].contains(&task.args.as_str()));
        }
    }
}
