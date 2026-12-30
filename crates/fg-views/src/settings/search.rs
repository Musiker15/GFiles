//! What quick search finds beside files.

use super::rows::{self, Row};
use crate::choices::{self, Choices, choices};
use crate::quick_keys;
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    vec![
        quick_keys::row(cx),
        rows::expander("quick-finds", t!("Quick search also finds"), parts(cx))
            .hint(t!(
                "Before the files, up to three of each. What you start more often comes first"
            ))
            .sign(IconName::ListChecks),
    ]
}

fn parts(cx: &App) -> Vec<Row> {
    vec![
        part("quick-programs", t!("Programs"), |choices| &mut choices.quick_programs, cx).hint(t!(
            "Those of the Start menu. Ctrl+Shift+Enter starts one as administrator"
        )),
        part("quick-settings", t!("Windows settings"), |choices| &mut choices.quick_settings, cx)
            .hint(t!("Pages of Settings and tasks of the Control Panel")),
        part("quick-bookmarks", t!("Bookmarks"), |choices| &mut choices.quick_bookmarks, cx).hint(t!(
            "Of Edge, Chrome, Brave, Vivaldi and Firefox. GFiles reads nothing else of a browser and keeps nothing of it"
        )),
        part("quick-sums", t!("Sums"), |choices| &mut choices.quick_sums, cx).hint(t!(
            "Works out what you type, such as 12*4, 15% of 80 or 3 GB in MB. Enter copies the result"
        )),
    ]
}

/// A switch for one of them.
fn part(key: &'static str, name: SharedString, field: fn(&mut Choices) -> &mut bool, cx: &App) -> Row {
    let on = *field(&mut choices(cx).clone());
    rows::switch(key, name, on, move |on, cx| {
        choices::change(cx, |choices| *field(choices) = on);
    })
}
