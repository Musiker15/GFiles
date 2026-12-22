use super::Dir;
use crate::{COMPRESSED, Flags, about, set_flags, unblock};
use glint_model::entries::attr;
use glint_win::files::{attributes, set_attributes};
use std::io::ErrorKind;
use std::path::Path;

/// The bits of `path` that these tests are about.
fn bits(path: &Path) -> u32 {
    attributes(path).unwrap() & (attr::READONLY | attr::HIDDEN | attr::SYSTEM | COMPRESSED)
}

#[test]
fn only_the_wanted_attribute_changes() {
    let dir = Dir::new("flags");
    let file = dir.file("a.txt", "a");
    set_attributes(&file, attr::HIDDEN | attr::SYSTEM).unwrap();
    let read_only = |on| Flags {
        read_only: Some(on),
        ..Flags::default()
    };
    set_flags(&file, read_only(true)).unwrap();
    assert_eq!(bits(&file), attr::READONLY | attr::HIDDEN | attr::SYSTEM);
    set_flags(&file, Flags::default()).unwrap();
    assert_eq!(bits(&file), attr::READONLY | attr::HIDDEN | attr::SYSTEM);
    set_flags(&file, read_only(false)).unwrap();
    assert_eq!(bits(&file), attr::HIDDEN | attr::SYSTEM);
    // The last one goes too.
    set_attributes(&file, attr::HIDDEN).unwrap();
    let shown = Flags {
        hidden: Some(false),
        ..Flags::default()
    };
    set_flags(&file, shown).unwrap();
    assert_eq!(bits(&file), 0);
}

#[test]
fn a_read_only_file_is_compressed_and_stays_read_only() {
    let dir = Dir::new("compress");
    let file = dir.file("a.txt", "a".repeat(200_000));
    assert!(about(&file).unwrap().compressible, "the temporary folder is on NTFS");
    set_attributes(&file, attr::READONLY).unwrap();
    let compressed = |on| Flags {
        compressed: Some(on),
        ..Flags::default()
    };
    set_flags(&file, compressed(true)).unwrap();
    assert_eq!(bits(&file), attr::READONLY | COMPRESSED);
    let found = about(&file).unwrap();
    assert!(found.on_disk.unwrap() < found.size, "it takes less room");
    set_flags(&file, compressed(false)).unwrap();
    assert_eq!(bits(&file), attr::READONLY);
    set_attributes(&file, 0).unwrap();
}

/// A file someone else has open can't be compressed. It is protected again all the same.
#[test]
fn a_file_that_cannot_be_compressed_stays_read_only() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new("compress-in-use");
    let file = dir.file("a.txt", "a");
    set_attributes(&file, attr::READONLY).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    let compressed = Flags {
        compressed: Some(true),
        ..Flags::default()
    };
    assert!(set_flags(&file, compressed).is_err());
    drop(held);
    assert_eq!(bits(&file), attr::READONLY);
    set_attributes(&file, 0).unwrap();
}

#[test]
fn unblocking_leaves_the_other_streams() {
    let dir = Dir::new("unblock");
    let file = dir.file("a.txt", "contents");
    dir.file("a.txt:Zone.Identifier", "[ZoneTransfer]\r\nZoneId=3\r\n");
    dir.file("a.txt:files", "a tag");
    set_attributes(&file, attr::READONLY).unwrap();
    assert!(about(&file).unwrap().downloaded);
    unblock(&file).unwrap();
    assert!(!about(&file).unwrap().downloaded);
    assert_eq!(std::fs::read_to_string(dir.join("a.txt:files")).unwrap(), "a tag");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "contents");
    assert_eq!(bits(&file), attr::READONLY);
    // There is nothing left to take away.
    unblock(&file).unwrap();
    set_attributes(&file, 0).unwrap();
}

#[test]
fn a_file_that_is_gone_is_not_made_again() {
    let dir = Dir::new("gone");
    let gone = dir.join("gone.txt");
    let all = Flags {
        read_only: Some(true),
        hidden: Some(true),
        compressed: Some(true),
    };
    assert_eq!(set_flags(&gone, all).unwrap_err().kind(), ErrorKind::NotFound);
    assert_eq!(unblock(&gone).unwrap_err().kind(), ErrorKind::NotFound);
    assert!(!gone.exists());
}
