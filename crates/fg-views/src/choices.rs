//! What GFiles shows and opens beyond Glint's settings: the parts of the home page, the sections of the sidebar, the
//! status bar and the pages of a start. The shell reads it before the first window and writes what changes.

use crate::keys;
use glint_explorer::state::{self, UiState};
use glint_kit::kit::prelude::*;
use glint_model::habits::{habits, set_habits};
use glint_views::components::menus::{self, Optional};
use std::sync::LazyLock;

pub use fg_import::{Choices, Coloring, Material, NewTab, PinGroup, Theme};

/// What is chosen, for the views to observe.
pub struct Chosen(Choices);

impl Global for Chosen {}

/// Until anything was read.
static OWN: LazyLock<Choices> = LazyLock::new(Choices::default);

/// What is chosen now.
#[must_use]
pub fn choices(cx: &App) -> &Choices {
    cx.try_global::<Chosen>().map_or(&OWN, |chosen| &chosen.0)
}

/// Puts `other` in place of what is chosen now, which it gives back, and nothing follows it: for asking what something
/// would be with others. Whoever does gives the first ones back before anything else runs.
pub(crate) fn replace(cx: &mut App, other: Choices) -> Choices {
    let now = choices(cx).clone();
    cx.set_global(Chosen(other));
    now
}

/// Chooses something else. Who observes [`Chosen`] hears of it if it is. Where lists are to behave otherwise, every tab
/// makes its rows again.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Choices)) {
    let mut wanted = choices(cx).clone();
    change(&mut wanted);
    // GFiles has every layout and every column, whatever the kept switches are read into.
    wanted.habits.all_layouts = true;
    wanted.habits.all_columns = true;
    let behaves = wanted.habits;
    let otherwise = behaves != habits();
    set_habits(behaves);
    let menus = &wanted.menu_left_out;
    if *menus != choices(cx).menu_left_out {
        // A word this version doesn't know stays in the settings and leaves out nothing.
        menus::leave_out(cx, menus.iter().filter_map(|key| Optional::of(key)).collect());
    }
    let theme = wanted.coloring.theme(&wanted.themes);
    fg_theme::set_colors(cx, theme.light, theme.dark);
    fg_theme::set_material(cx, wanted.material);
    if wanted.keys != choices(cx).keys {
        keys::apply(&wanted.keys, cx);
    }
    if wanted != *choices(cx) {
        cx.set_global(Chosen(wanted));
    }
    if otherwise && cx.has_global::<UiState>() {
        // The tabs, the sidebar and the columns all follow the settings.
        state::update(cx, |_| {});
    }
}
