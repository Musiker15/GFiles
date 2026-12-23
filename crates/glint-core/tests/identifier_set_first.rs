//! An app that embeds Glint names its own data folders: the identifier it sets before anything reads one is the
//! one every folder is named after. A file of its own, since the identifier is process-wide.

#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_core::host::{PathResolver, identifier, instance_prefix, set_identifier};
use glint_core::portable::looked_after;

#[test]
fn an_identifier_set_before_first_use_names_the_data_folders() {
    let _ = set_identifier("dev.musiker15.gfiles");
    assert_eq!(identifier(), "dev.musiker15.gfiles");
    let roaming = PathResolver.app_data_dir().unwrap();
    let local = PathResolver.app_local_data_dir().unwrap();
    assert!(roaming.ends_with("dev.musiker15.gfiles"), "{}", roaming.display());
    assert!(local.ends_with("dev.musiker15.gfiles"), "{}", local.display());
    assert!(!set_identifier("another.app"), "a second identifier is refused");
    assert_eq!(identifier(), "dev.musiker15.gfiles");
}

/// The temp folder Glint sweeps at every start (what it extracted from archives, among others) is never this app's:
/// each sweeps only its own, so neither deletes a copy the other just handed to a program.
#[test]
fn an_app_with_its_own_identifier_has_its_own_temp_folder_and_name() {
    // The identifier is process-wide: whichever test runs first sets it, the other's set is refused.
    let _ = set_identifier("dev.musiker15.gfiles");
    assert_eq!(identifier(), "dev.musiker15.gfiles");
    assert_eq!(instance_prefix(), "dev.musiker15.gfiles");
    assert_eq!(
        PathResolver.temp_dir(),
        std::env::temp_dir().join("dev.musiker15.gfiles")
    );
    assert_ne!(PathResolver.temp_dir(), std::env::temp_dir().join("Glint"));
}

/// The mark of the app's own installer says that a copy is looked after, as Glint's uninstaller does: such a copy isn't
/// portable, whatever is beside it.
#[test]
fn an_app_with_its_own_install_mark_has_its_copies_looked_after() {
    let _ = glint_core::set_install_mark("GFiles.install.json");
    let folder = std::env::temp_dir().join(format!("gfiles-mark-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let exe = folder.join("GFiles.exe");
    let before = looked_after(&exe);
    std::fs::write(folder.join("GFiles.install.json"), "{}").unwrap();
    let after = looked_after(&exe);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!((before, after), (false, true));
}
