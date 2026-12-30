use super::Dir;
use crate::{Detail, Section, Value, clearable, details, write_details};
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
use windows::core::HSTRING;

const TITLE: &str = "System.Title";
const COMMENT: &str = "System.Comment";

/// A picture of a test's own.
fn picture(dir: &Dir, name: &str) -> PathBuf {
    let path = dir.join(name);
    let color = |x: u32, y: u32| image::Rgb([x, y, 30].map(|part| u8::try_from(part * 3).unwrap()));
    image::RgbImage::from_fn(64, 48, color).save(&path).unwrap();
    path
}

fn read(paths: &[PathBuf]) -> Vec<Detail> {
    details(paths, &AtomicBool::new(false)).unwrap()
}

fn value(found: &[Detail], key: &str) -> Option<Value> {
    found
        .iter()
        .find(|detail| detail.key == key)
        .map(|detail| detail.value.clone())
}

fn one(text: &str) -> Value {
    Value::One(text.into())
}

/// Writes `text` to `key` of the file at `path`.
fn write(path: &Path, key: &'static str, text: &str) {
    let failed = write_details(path, &[(key, Some(text.into()))]);
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn every_key_of_the_list_is_known_to_windows_or_left_out() {
    let dir = Dir::new("details");
    let found = read(&[picture(&dir, "a.jpg")]);
    let keys: HashSet<_> = found.iter().map(|detail| detail.key).collect();
    assert_eq!(keys.len(), found.len(), "none is there twice");
    assert_eq!(value(&found, "System.ItemNameDisplay"), Some(one("a.jpg")));
    assert_eq!(value(&found, "System.Image.BitDepth"), Some(one("24")));
    assert_eq!(value(&found, "System.Photo.PeopleNames"), None, "it has none");
    let sections: Vec<_> = found.iter().map(|detail| detail.section).collect();
    let mut once = sections.clone();
    once.dedup();
    assert_eq!(once, [Section::General, Section::Description, Section::Image]);
}

#[test]
fn a_title_is_written_and_read_back() {
    let dir = Dir::new("details-title");
    let path = picture(&dir, "a.jpg");
    let before = read(std::slice::from_ref(&path));
    assert_eq!(
        value(&before, TITLE),
        Some(Value::None),
        "it has none, and can have one"
    );
    write(&path, TITLE, " Straße nach Süden ");
    assert_eq!(
        value(&read(std::slice::from_ref(&path)), TITLE),
        Some(one("Straße nach Süden"))
    );
    assert_eq!(write_details(&path, &[(TITLE, None)]).len(), 0);
    assert_eq!(value(&read(&[path]), TITLE), Some(Value::None));
}

#[test]
fn writing_a_title_keeps_the_picture() {
    let dir = Dir::new("details-picture");
    let path = picture(&dir, "a.jpg");
    let before = image::open(&path).unwrap();
    write(&path, TITLE, "Straße");
    assert_eq!(image::open(&path).unwrap(), before);
    assert_eq!(
        std::fs::read_dir(&*dir).unwrap().count(),
        1,
        "nothing is left beside it"
    );
}

#[test]
fn a_text_file_has_no_field_to_edit() {
    let dir = Dir::new("details-text");
    let found = read(&[dir.file("a.txt", "abc")]);
    assert!(
        found
            .iter()
            .all(|detail| !detail.editable && detail.value != Value::None)
    );
    assert_eq!(value(&found, "System.ItemNameDisplay"), Some(one("a.txt")));
}

#[test]
fn a_file_that_cannot_be_written_has_no_field_to_edit() {
    let dir = Dir::new("details-read-only");
    let path = picture(&dir, "a.jpg");
    let set = |on| {
        let mut may = std::fs::metadata(&path).unwrap().permissions();
        may.set_readonly(on);
        std::fs::set_permissions(&path, may).unwrap();
    };
    set(true);
    let found = read(std::slice::from_ref(&path));
    set(false);
    assert!(found.iter().all(|detail| !detail.editable));
}

#[test]
fn two_titles_are_several_values_and_stay() {
    let dir = Dir::new("details-two");
    let paths = [picture(&dir, "a.jpg"), picture(&dir, "b.jpg")];
    write(&paths[0], TITLE, "One");
    write(&paths[1], TITLE, "Two");
    let found = read(&paths);
    assert_eq!(value(&found, TITLE), Some(Value::Several));
    assert_eq!(value(&found, "System.Image.BitDepth"), Some(one("24")));
    for path in &paths {
        write(path, COMMENT, "Both");
    }
    assert_eq!(value(&read(&paths), COMMENT), Some(one("Both")));
    assert_eq!(value(&read(&paths[..1]), TITLE), Some(one("One")));
    assert_eq!(value(&read(&paths[1..]), TITLE), Some(one("Two")));
}

#[test]
fn what_one_of_the_files_cannot_have_is_no_field() {
    let dir = Dir::new("details-mixed");
    let found = read(&[picture(&dir, "a.jpg"), dir.file("b.txt", "abc")]);
    assert!(found.iter().all(|detail| !detail.editable));
    assert_eq!(value(&found, TITLE), None);
}

#[test]
fn a_word_is_no_track_number() {
    let dir = Dir::new("details-track");
    let path = picture(&dir, "a.jpg");
    let before = std::fs::read(&path).unwrap();
    let changes = [
        (TITLE, Some("Song".into())),
        ("System.Music.TrackNumber", Some("abc".into())),
    ];
    let failed = write_details(&path, &changes);
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].0, "System.Music.TrackNumber");
    assert_eq!(failed[0].1.kind(), ErrorKind::InvalidInput);
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing is written");
}

/// Windows' own way to show a text makes one line of it.
#[test]
fn a_comment_keeps_its_lines() {
    let dir = Dir::new("details-lines");
    let path = picture(&dir, "a.jpg");
    let text = "First\r\nSecond\r\n\r\nFourth\tend";
    write(&path, COMMENT, text);
    assert_eq!(value(&read(&[path]), COMMENT), Some(one(text)));
}

#[test]
fn clearing_takes_only_what_can_be_edited() {
    let dir = Dir::new("details-clear");
    let path = picture(&dir, "a.jpg");
    write(&path, TITLE, "One");
    write(&path, COMMENT, "First\r\nSecond");
    let found = read(std::slice::from_ref(&path));
    let keys = clearable(&found);
    // Windows has a picture's title for its subject too.
    assert_eq!(keys, [TITLE, "System.Subject", COMMENT]);
    let changes: Vec<_> = keys.into_iter().map(|key| (key, None)).collect();
    assert_eq!(write_details(&path, &changes).len(), 0);
    let after = read(&[path]);
    assert_eq!(clearable(&after).len(), 0);
    assert_eq!(value(&after, "System.Image.BitDepth"), Some(one("24")));
}

#[test]
fn a_file_open_elsewhere_is_named_by_windows_reason() {
    use std::os::windows::fs::OpenOptionsExt as _;
    const SHARING_VIOLATION: i32 = 32;
    let dir = Dir::new("details-held");
    let path = picture(&dir, "a.jpg");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let failed = write_details(&path, &[(TITLE, Some("One".into())), (COMMENT, None)]);
    drop(held);
    assert_eq!(failed.len(), 2);
    assert_eq!(failed[0].1.raw_os_error(), Some(SHARING_VIOLATION), "{failed:?}");
}

#[test]
fn a_file_that_is_open_elsewhere_for_a_moment_can_be_written() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = Dir::new("details-moment");
    let path = picture(&dir, "a.jpg");
    let hold = || {
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(held);
        })
    };
    let holds = hold();
    let found = read(std::slice::from_ref(&path));
    holds.join().unwrap();
    let title = found.iter().find(|detail| detail.key == TITLE);
    assert!(title.is_some_and(|title| title.editable), "{title:?}");
    let holds = hold();
    assert_eq!(write_details(&path, &[(TITLE, Some("One".into()))]).len(), 0);
    holds.join().unwrap();
}

#[test]
fn a_file_that_is_gone_is_not_made() {
    let dir = Dir::new("details-gone");
    let path = dir.join("a.jpg");
    let failed = write_details(&path, &[(TITLE, Some("One".into()))]);
    assert_eq!(failed[0].1.kind(), ErrorKind::NotFound);
    assert!(!path.exists());
    let read = details(&[path], &AtomicBool::new(false));
    assert_eq!(read.unwrap_err().kind(), ErrorKind::NotFound);
}

#[test]
fn online_files_show_no_details() {
    let dir = Dir::new("details-online");
    let path = picture(&dir, "a.jpg");
    // SAFETY: a path that ends in a zero.
    unsafe { SetFileAttributesW(&HSTRING::from(path.as_path()), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
    assert_eq!(read(std::slice::from_ref(&path)).len(), 0);
    let failed = write_details(&path, &[(TITLE, Some("One".into()))]);
    assert_eq!(failed[0].1.kind(), ErrorKind::Unsupported);
}
