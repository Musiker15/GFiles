//! What quick search finds beside files.

use super::rows::{self, Row};
use crate::choices::{self, Choices, choices};
use crate::quick_keys;
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let mut rows = vec![
        quick_keys::row(cx),
        rows::expander("quick-finds", t!("Quick search also finds"), parts(cx))
            .hint(t!(
                "Before the files, up to three of each. What you start more often comes first"
            ))
            .sign(IconName::ListChecks),
    ];
    if glint_core::index::own::can_run() {
        rows.extend(own_index(cx));
    }
    rows
}

/// What a portable copy has in place of the service. The second switch is there once the first is on.
fn own_index(cx: &App) -> Vec<Row> {
    let drives = part("own-index", t!("Read the drives while GFiles runs"), |choices| &mut choices.own_index, cx)
        .hint(t!(
            "Search as you type and folder sizes on NTFS drives, without a service or administrator rights. If an installed GFiles runs its service on this PC, that is used"
        ))
        .sign(IconName::Zap);
    let mut rows = vec![drives];
    if choices(cx).own_index {
        rows.push(
            part("own-index-kept", t!("Keep it for the next start"), |choices| &mut choices.own_index_kept, cx)
                .hint(t!(
                    "In the folder of this copy, with the names of all files on the drives. Leave it off for a stick that you use on other PCs"
                ))
                .sign(IconName::Save),
        );
    }
    rows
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
