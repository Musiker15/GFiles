//! Win+E while GFiles doesn't run, beside what the page Advanced has of Glint's.

use super::rows::{self, Row};
use glint_kit::kit::prelude::*;
use glint_kit::t;

/// The helper that waits for Win+E. The shell says whether there can be one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WinE {
    /// There can be one: Windows may not read here whose the key is, and it is GFiles', or it is the only way.
    pub offered: bool,
    /// Windows starts the helper.
    pub on: bool,
    /// Only the helper gives GFiles the key, as in the Microsoft Store's copy.
    pub only_way: bool,
}

impl Global for WinE {}

/// What the shell does for the switch.
pub struct WinEChoice {
    /// Has Windows start the helper, or no longer.
    pub choose: fn(bool, &mut Window, &mut App),
    /// Reads [`WinE`] again: whose the key is may have changed.
    pub look: fn(&mut App),
}

impl Global for WinEChoice {}

/// Whose Win+E is may have changed.
pub(super) fn look(cx: &mut App) {
    if let Some(look) = cx.try_global::<WinEChoice>().map(|choice| choice.look) {
        look(cx);
    }
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let now = cx.try_global::<WinE>().copied().unwrap_or_default();
    if !now.offered {
        return Vec::new();
    }
    let label = if now.only_way {
        t!("Win+E opens Glint")
    } else {
        t!("Win+E opens GFiles even when it isn't running")
    };
    let row = rows::switch_in("win-e", label, now.on, |on, window, cx| {
        if let Some(choose) = cx.try_global::<WinEChoice>().map(|choice| choice.choose) {
            choose(on, window, cx);
        }
    });
    vec![
        row.hint(t!("A small helper starts with Windows and waits for the key"))
            .sign(IconName::Keyboard),
    ]
}
