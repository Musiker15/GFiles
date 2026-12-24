use super::{Dir, TAGS};
use crate::{Error, Tagged, read_archive};
use std::io::Write as _;
use std::path::{Path, PathBuf};

fn zip(dir: &Dir, entries: &[(&str, &str)]) -> PathBuf {
    let path = dir.join("Files_Backup.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for (name, text) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
}

#[test]
fn an_export_file_of_files_reads_the_same() {
    let dir = Dir::new("export");
    let path = zip(
        &dir,
        &[
            ("user_settings.json", r#"{"ShowHiddenItems":true}"#),
            ("filetags.json", TAGS),
            (
                "filetags.db",
                r#"[{"Frn":77,"FilePath":"D:\\Bücher\\a.txt","Tags":["11111111-aaaa-4aaa-8aaa-111111111111"]},
                    {"Frn":null,"FilePath":"D:\\none.txt","Tags":[]}]"#,
            ),
            (
                "user_settings.db",
                r#"[{"Frn":8,"FilePath":"D:\\Bücher","LayoutPreferencesManager":{"LayoutMode":4}}]"#,
            ),
        ],
    );
    let read = read_archive(&path).unwrap();
    assert_eq!(read.tags.len(), 2);
    assert_eq!(
        read.tagged,
        Ok(vec![Tagged {
            path: r"D:\Bücher\a.txt".into(),
            id: Some(77),
            uids: vec!["11111111-aaaa-4aaa-8aaa-111111111111".into()],
        }])
    );
    let layouts = read.layouts.unwrap();
    assert_eq!(layouts.len(), 1);
    assert_eq!(
        (layouts[0].path.as_path(), layouts[0].id),
        (Path::new(r"D:\Bücher"), Some(8))
    );
    assert_eq!(read.settings.unwrap()["ShowHiddenItems"], true);
}

#[test]
fn an_export_without_layouts_or_with_broken_ones_still_reads() {
    let dir = Dir::new("layouts");
    let read = |entries: &[(&str, &str)]| read_archive(&zip(&dir, entries)).unwrap();
    let old = read(&[("filetags.json", TAGS)]);
    assert_eq!(old.layouts, Ok(Vec::new()), "an old Files had none");
    let broken = read(&[("filetags.json", TAGS), ("user_settings.db", "SQLite format 3")]);
    assert!(broken.layouts.is_err());
    assert_eq!(broken.tags.len(), 2);
}

#[test]
fn a_zip_that_is_something_else_is_refused() {
    let dir = Dir::new("other");
    let photos = zip(&dir, &[("photo.txt", "x")]);
    assert!(matches!(read_archive(&photos), Err(Error::NotAnExport)));
    let text = dir.file("text.zip", "not a zip");
    assert!(matches!(read_archive(&text), Err(Error::NotAnExport)));
    assert!(matches!(read_archive(&dir.join("gone.zip")), Err(Error::Unreadable(_))));
}
