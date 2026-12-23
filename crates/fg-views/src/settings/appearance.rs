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
    ]
}
