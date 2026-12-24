//! An app that embeds Glint's crates says its name once, and every text has it. In a process of its own, as the name is
//! a process's for good.

#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_model::i18n::{Language, app_name, app_version, set_app_name, set_app_version, t, translate};

#[test]
fn every_text_has_the_name_the_app_gave() {
    assert!(set_app_name("GFiles"));
    assert!(!set_app_name("Other"), "the first one stays");
    assert_eq!(app_name(), "GFiles");
    assert_eq!(
        app_version(),
        env!("CARGO_PKG_VERSION"),
        "Glint's own until the app says one"
    );
    assert!(set_app_version("9.8.7"));
    assert!(!set_app_version("1.2.3"), "the first one stays");
    assert_eq!(app_version(), "9.8.7");
    // Twice, as the second time it is what was kept.
    for _ in 0..2 {
        assert_eq!(translate(Language::En, "Quit Glint"), "Quit GFiles");
        assert_eq!(translate(Language::De, "Quit Glint"), "GFiles beenden");
        assert_eq!(translate(Language::De, "Open"), "Öffnen");
    }
    // A value that is put in is what it is.
    assert_eq!(
        t(Language::En, "Open folder in Glint: {name}", &[("name", "Glint")]),
        "Open folder in GFiles: Glint"
    );
    // Glint's color is Glint's.
    let pink = "Glint's pink, or the color chosen in Windows";
    assert_eq!(translate(Language::En, pink), pink);
}
