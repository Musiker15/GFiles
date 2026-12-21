//! Once a folder's name has been read, the identifier can't change: folders made under one name would be lost under
//! the next. A file of its own, since the identifier is process-wide.

#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_core::host::{IDENTIFIER, PathResolver, identifier, set_identifier};

#[test]
fn an_identifier_set_after_first_use_is_refused() {
    let before = identifier();
    assert_eq!(before, IDENTIFIER, "unpackaged, without an identifier set, Glint's own");
    assert!(!set_identifier("dev.musiker15.files-glint"));
    assert_eq!(identifier(), before);
    assert!(PathResolver.app_data_dir().unwrap().ends_with(IDENTIFIER));
}
