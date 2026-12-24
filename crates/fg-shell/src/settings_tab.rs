//! The settings in a tab of the window. The first window keeps them, so a window in a process of its own asks that one to
//! open them.

use crate::again;
use fg_views::settings;
use glint_explorer::platform::secondary;
use glint_kit::kit::prelude::*;
use glint_views::components::settings::use_own;

/// From now on Glint's views open them here too.
pub(crate) fn init(cx: &mut App) {
    use_own(cx, open);
    cx.set_global(settings::StartAgain(again::start_again));
}

/// Opens them, at `section` if there is one.
pub(crate) fn open(section: Option<&str>, window: &mut Window, cx: &mut App) {
    crate::git::ask_version(cx);
    if secondary::is_secondary() {
        secondary::open_main_settings(window, cx, section);
    } else {
        settings::open(section, cx);
    }
}
