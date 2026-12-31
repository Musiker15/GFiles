//! Win+E while GFiles doesn't run and the command for the terminal, beside what the page Advanced has of Glint's.

use super::rows::{self, Row};
use crate::choices::{self, choices};
use crate::quick_keys;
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

/// The command `gfiles` for the terminal, in the `PATH` of this account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InTerminal {
    /// This copy can put it there. Scoop and the Microsoft Store do it themselves, and a portable copy leaves the PC as it
    /// is.
    pub offered: bool,
    /// It is there.
    pub on: bool,
}

impl Global for InTerminal {}

/// What the shell does for that switch.
pub struct InTerminalChoice(pub fn(bool, &mut Window, &mut App));

impl Global for InTerminalChoice {}

/// Whose Win+E is may have changed.
pub(super) fn look(cx: &mut App) {
    if let Some(look) = cx.try_global::<WinEChoice>().map(|choice| choice.look) {
        look(cx);
    }
}

/// The page's own rows.
pub(super) fn rows(cx: &App) -> Vec<Row> {
    let same_desktop = rows::switch(
        "same-desktop",
        t!("Open folders on the desktop I am on"),
        choices(cx).same_desktop,
        |on, cx| choices::change(cx, |choices| choices.same_desktop = on),
    )
    .hint(t!(
        "With several virtual desktops, a folder that another program or Win+E opens comes to a window on the one in front, or gets a new one there"
    ))
    .sign(IconName::Monitor);
    win_e(cx)
        .into_iter()
        .chain([same_desktop, quick_keys::dialog_row(cx)])
        .chain(in_terminal(cx))
        .collect()
}

fn in_terminal(cx: &App) -> Option<Row> {
    let now = cx.try_global::<InTerminal>().copied().filter(|now| now.offered)?;
    let row = rows::switch_in(
        "in-terminal",
        t!("Use “gfiles” in the terminal"),
        now.on,
        |on, window, cx| {
            if let Some(choose) = cx.try_global::<InTerminalChoice>().map(|choice| choice.0) {
                choose(on, window, cx);
            }
        },
    );
    let hint = t!("Terminals that you open from then on know the command. “gfiles --help” says what it does");
    Some(row.hint(hint).sign(IconName::Terminal))
}

fn win_e(cx: &App) -> Option<Row> {
    let now = cx.try_global::<WinE>().copied().unwrap_or_default();
    if !now.offered {
        return None;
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
    let hint = t!("A small helper starts with Windows and waits for the key");
    Some(row.hint(hint).sign(IconName::Keyboard))
}
