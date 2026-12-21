//! An app that embeds Glint names its own data folders: the identifier it sets before anything reads one is the
//! one every folder is named after. A file of its own, since the identifier is process-wide.

#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_core::host::{PathResolver, identifier, set_identifier};

#[test]
fn an_identifier_set_before_first_use_names_the_data_folders() {
    assert!(set_identifier("dev.musiker15.files-glint"));
    assert_eq!(identifier(), "dev.musiker15.files-glint");
    let roaming = PathResolver.app_data_dir().unwrap();
    let local = PathResolver.app_local_data_dir().unwrap();
    assert!(roaming.ends_with("dev.musiker15.files-glint"), "{}", roaming.display());
    assert!(local.ends_with("dev.musiker15.files-glint"), "{}", local.display());
    assert!(!set_identifier("another.app"), "a second identifier is refused");
    assert_eq!(identifier(), "dev.musiker15.files-glint");
}
