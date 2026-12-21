//! An app that embeds Glint names its own data folders: the identifier it sets before anything reads one is the
//! one every folder is named after. A file of its own, since the identifier is process-wide.

#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_core::host::{PathResolver, identifier, instance_prefix, set_identifier, temp_dir};

#[test]
fn an_identifier_set_before_first_use_names_the_data_folders() {
    let _ = set_identifier("dev.musiker15.files-glint");
    assert_eq!(identifier(), "dev.musiker15.files-glint");
    let roaming = PathResolver.app_data_dir().unwrap();
    let local = PathResolver.app_local_data_dir().unwrap();
    assert!(roaming.ends_with("dev.musiker15.files-glint"), "{}", roaming.display());
    assert!(local.ends_with("dev.musiker15.files-glint"), "{}", local.display());
    assert!(!set_identifier("another.app"), "a second identifier is refused");
    assert_eq!(identifier(), "dev.musiker15.files-glint");
}

/// The temp folder Glint sweeps at every start (what it extracted from archives, among others) is never this app's:
/// each sweeps only its own, so neither deletes a copy the other just handed to a program.
#[test]
fn an_app_with_its_own_identifier_has_its_own_temp_folder_and_name() {
    // The identifier is process-wide: whichever test runs first sets it, the other's set is refused.
    let _ = set_identifier("dev.musiker15.files-glint");
    assert_eq!(identifier(), "dev.musiker15.files-glint");
    assert_eq!(instance_prefix(), "dev.musiker15.files-glint");
    assert_eq!(temp_dir(), std::env::temp_dir().join("dev.musiker15.files-glint"));
    assert_ne!(temp_dir(), std::env::temp_dir().join("Glint"));
}
