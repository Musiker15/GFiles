//! Win+E while GFiles doesn't run, beside what the page Advanced has of Glint's.

use super::rows::{self, Row};
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The helper that waits for Win+E. The shell says whether there can be one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinE {
    /// Windows may not read here whose the key is, and it is GFiles'.
    pub offered: bool,
    /// Windows starts the helper.
    pub on: bool,
}

impl Global for WinE {}

/// Has Windows start the helper, or no longer.
pub struct WinEChoice(pub fn(bool, &mut Window, &mut App));

impl Global for WinEChoice {}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let now = cx.try_global::<WinE>().copied().unwrap_or_default();
    if !now.offered {
        return Vec::new();
    }
    let row = rows::switch_in(
        "win-e",
        t!("Win+E opens GFiles even when it isn't running"),
        now.on,
        |on, window, cx| {
            if let Some(choose) = cx.try_global::<WinEChoice>().map(|choice| choice.0) {
                choose(on, window, cx);
            }
        },
    );
    vec![
        row.hint(t!("A small helper starts with Windows and waits for the key"))
            .sign(IconName::Keyboard),
    ]
}
