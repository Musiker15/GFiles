//! What GFiles shows and opens beyond Glint's settings: the parts of the home page, the sections of the sidebar, the
//! status bar and the pages of a start. The shell reads it before the first window and writes what changes.

use glint_kit::kit::prelude::*;
use std::sync::LazyLock;

pub use fg_import::Choices;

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

/// Chooses something else. Who observes [`Chosen`] hears of it if it is.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Choices)) {
    let mut wanted = choices(cx).clone();
    change(&mut wanted);
    if wanted != *choices(cx) {
        cx.set_global(Chosen(wanted));
    }
}
