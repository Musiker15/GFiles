//! Settings' Info page.

use super::*;
use glint_explorer::state;
use glint_model::store::{Accent, StartFolder};
use glint_views::components::settings::{ABOUT, open_at};

#[gpui_kit::test]
fn the_info_page_says_what_this_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| {
        open_at(window, cx, Some(ABOUT));
    });
    frame(&mut visual);
    for button in ["about-github", "about-shortcuts", "about-reset"] {
        let id = format!("settings-button-{button}");
        assert!(testing::has_id(&mut visual, SharedString::from(id)), "{button}");
    }
}

/// Wherever a text has Glint's name the app puts its own, but not here.
#[test]
fn the_thanks_go_to_glint() {
    crate::name_the_app();
    let thanks = crate::about::thanks();
    assert!(thanks.contains("Glint by Shadi Saadi"), "{thanks}");
}

/// Not Glint's first settings: the app would stop running on, and turn pink.
#[gpui_kit::test]
fn a_reset_gives_the_settings_of_the_first_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| {
        state::update(cx, |s| {
            s.show_hidden = true;
            s.startup.keep_in_tray = false;
        });
        crate::about::reset(cx);
        let now = state::settings(cx);
        assert!(!now.show_hidden && now.startup.keep_in_tray);
        assert_eq!((now.accent, now.start_folder), (Accent::Windows, StartFolder::ThisPc));
    });
}
