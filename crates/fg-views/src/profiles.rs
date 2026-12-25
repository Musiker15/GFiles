//! The profiles as the bar with the tabs shows them. The window says here which there are, and does what is asked.

use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::menus::{Entry, Node};

/// What someone wants of the profiles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The window of this one in the place of the one here. None is the first profile.
    Switch(Option<String>),
    /// Its window beside this one.
    Beside(Option<String>),
    /// Another profile.
    New,
    /// The dialog with all of them.
    Manage,
}

/// Does what is asked.
#[derive(Clone, Copy)]
pub struct Asked(pub fn(Ask, &mut Window, &mut App));

impl Global for Asked {}

/// All of them with their names, and the one of this window.
#[derive(Default, PartialEq)]
struct Shown {
    mine: Option<String>,
    all: Vec<(Option<String>, String)>,
}

impl Global for Shown {}

/// Shows `all`, with `mine` as the one of this window.
pub fn show(mine: Option<String>, all: Vec<(Option<String>, String)>, cx: &mut App) {
    let now = Shown { mine, all };
    if cx.try_global::<Shown>() != Some(&now) {
        cx.set_global(now);
        cx.refresh_windows();
    }
}

/// The name of this window's profile, once there are several.
#[must_use]
pub fn mine(cx: &App) -> Option<SharedString> {
    let shown = cx.try_global::<Shown>().filter(|shown| shown.all.len() > 1)?;
    let (_, name) = shown.all.iter().find(|(id, _)| *id == shown.mine)?;
    Some(name.clone().into())
}

/// Asks for `ask`.
pub(crate) fn ask(ask: &Ask, window: &mut Window, cx: &mut App) {
    if let Some(asked) = cx.try_global::<Asked>().copied() {
        (asked.0)(ask.clone(), window, cx);
    }
}

/// The rows of the menu with all of them.
pub(crate) fn rows(cx: &App) -> Vec<Node> {
    let Some(shown) = cx.try_global::<Shown>() else {
        return Vec::new();
    };
    let row = |label: SharedString, sign: IconName, ask: Ask| Entry::pick(label, sign, ask);
    let mut rows: Vec<Node> = shown
        .all
        .iter()
        .map(|(id, name)| {
            let here = *id == shown.mine;
            let sign = if here { IconName::Check } else { IconName::User };
            row(name.clone().into(), sign, Ask::Switch(id.clone()))
                .disabled(here)
                .node()
        })
        .collect();
    let others = shown.all.iter().filter(|(id, _)| *id != shown.mine);
    rows.push(Node::Menu {
        label: t!("Open beside this window"),
        icon: Some(IconName::AppWindow),
        disabled: shown.all.len() < 2,
        items: others
            .map(|(id, name)| row(name.clone().into(), IconName::User, Ask::Beside(id.clone())).node())
            .collect(),
    });
    rows.push(Node::Separator);
    rows.push(row(t!("New profile…"), IconName::Plus, Ask::New).node());
    rows.push(row(t!("Manage profiles…"), IconName::Settings2, Ask::Manage).node());
    rows
}
