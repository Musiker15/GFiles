//! The bars of the window. Colors, text and the picture behind it are Glint's.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let now = choices(cx);
    vec![
        rows::switch("toolbar", t!("Show toolbar"), now.toolbar, |on, cx| {
            choices::change(cx, |choices| choices.toolbar = on);
        })
        .sign(IconName::PanelTop),
        rows::switch("status-bar", t!("Show status bar"), now.status_bar, |on, cx| {
            choices::change(cx, |choices| choices.status_bar = on);
        })
        .sign(IconName::PanelBottom),
        rows::choice(
            "count",
            t!("Item count format"),
            &now.files_and_folders,
            vec![
                (false, t!("Total item count")),
                (true, t!("Separate file and folder counts")),
            ],
            |split, cx| choices::change(cx, |choices| choices.files_and_folders = split),
        )
        .hint(t!("What the status bar says of a folder"))
        .sign(IconName::Hash)
        .fixed(!now.status_bar),
        rows::switch(
            "tab-actions",
            t!("Show the button for tab actions"),
            now.tab_actions,
            |on, cx| {
                choices::change(cx, |choices| choices.tab_actions = on);
            },
        )
        .sign(IconName::PanelsTopLeft),
        rows::switch(
            "shelf-button",
            t!("Show the button for the Shelf"),
            now.shelf_button,
            |on, cx| choices::change(cx, |choices| choices.shelf_button = on),
        )
        .hint(t!(
            "The Shelf keeps files of any folder at hand, at the end of the window"
        ))
        .sign(IconName::Inbox),
        rows::choice(
            "status-center",
            t!("Button for running operations"),
            &now.status_center,
            vec![(true, t!("Always")), (false, t!("While something runs"))],
            |always, cx| choices::change(cx, |choices| choices.status_center = always),
        )
        .sign(IconName::Copy),
    ]
}
