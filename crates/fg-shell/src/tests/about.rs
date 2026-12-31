//! Settings' Info page.

use super::*;
use crate::look;
use fg_views::choices::PinGroup;
use fg_views::settings::SettingsPage;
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
    for button in ["about-github", "about-shortcuts"] {
        assert!(has_button(&mut visual, button), "{button}");
    }
}

fn has_button(visual: &mut VisualTestContext, button: &str) -> bool {
    testing::has_id(visual, SharedString::from(format!("settings-button-{button}")))
}

/// What acts on the settings themselves, as in Files.
#[gpui_kit::test]
fn export_and_import_are_under_advanced_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for page in SettingsPage::ALL {
        visual.update(|window, cx| open_at(window, cx, Some("settings-kept")));
        frame(&mut visual);
        testing::click(
            &mut visual,
            SharedString::from(format!("fg-settings-page-{}", page.key())),
        );
        frame(&mut visual);
        for button in [
            "transfer-export",
            "transfer-import",
            "kept-folder",
            "kept-from-files",
            "kept-reset",
        ] {
            let there = has_button(&mut visual, button);
            assert_eq!(there, page == SettingsPage::Advanced, "{button} on {page:?}");
        }
    }
}

#[gpui_kit::test]
fn the_apps_own_commands_are_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.simulate_resize(size(px(1100.), px(12000.)));
    visual.update(|window, cx| open_at(window, cx, Some("settings-context-menu")));
    frame(&mut visual);
    let line = |what: &str| fg_views::sidebar::id_of("fg-command", what);
    let label = |visual: &mut VisualTestContext, what: &str| {
        testing::by_id(visual, line(what))
            .label()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        label(&mut visual, "Show or hide the toolbar"),
        "Show or hide the toolbar: Ctrl+Shift+B"
    );
    assert_eq!(
        label(&mut visual, "Clean up the drive"),
        "Clean up the drive",
        "it has no key"
    );
}

/// The folder of the settings opens in a tab of its own, and Settings stays in its.
#[gpui_kit::test]
fn the_settings_folder_opens_in_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let folder = glint_core::host::PathResolver.app_data_dir().expect("the folder");
    let disk = disk();
    disk.folder(&glint_model::paths::into_text(folder.clone()), vec![]);
    let mut visual = open(cx, &disk, "C:\\x");
    visual.update(|window, cx| {
        open_at(window, cx, Some("settings-kept"));
    });
    frame(&mut visual);
    let button = "settings-button-kept-folder";
    testing::click(&mut visual, button);
    frame(&mut visual);
    assert_eq!(
        read(&mut visual, |e| e.current_location().clone()),
        Location::from_path(folder)
    );
    assert!(!testing::has_id(&mut visual, button), "it is in front");
}

/// It keeps no settings, so there is nothing to take over into.
#[gpui_kit::test]
fn another_windows_process_offers_no_import(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    // Asked for, they would open in the first window.
    visual.update(|_, cx| fg_views::settings::open(Some("settings-kept"), cx));
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "settings-button-kept-from-files"));
    assert!(testing::has_id(&mut visual, "settings-button-kept-reset"));
}

/// Wherever a text has Glint's name the app puts its own, but not here.
#[test]
fn the_thanks_go_to_glint() {
    crate::name_the_app();
    let thanks = crate::about::thanks();
    assert!(thanks.contains("Glint by Shadi Saadi"), "{thanks}");
}

/// Glint's crates have a version of their own, and a file from here said that one.
#[test]
fn an_exported_file_says_the_version_of_gfiles() {
    crate::name_the_app();
    let parts = [persistence::Part::Settings];
    let text = persistence::export_settings(&AppState::default(), &parts, 0).expect("a file");
    let file: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(file["app"], env!("CARGO_PKG_VERSION"));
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
        let mut odd = look::Look {
            sidebar_width: 400.,
            row_size: 5,
            ..look::now(cx)
        };
        odd.choices.toolbar = false;
        odd.choices.hidden_parts = ["recent".to_string()].into();
        odd.choices.start_pages = vec!["C:\\x".to_string()];
        (odd.choices.same_desktop, odd.choices.dialog_keys) = (false, None);
        odd.choices.pin_groups = vec![PinGroup {
            name: "Work".into(),
            folders: vec!["C:\\x".into()],
            folded: true,
        }];
        look::change(&odd, cx);
        crate::kept::reset(cx);
        let now = state::settings(cx);
        assert!(!now.show_hidden && now.startup.keep_in_tray);
        assert_eq!((now.accent, now.start_folder), (Accent::Windows, StartFolder::ThisPc));
        assert_eq!(look::now(cx), look::Look::default(), "what GFiles keeps itself, too");
    });
}
