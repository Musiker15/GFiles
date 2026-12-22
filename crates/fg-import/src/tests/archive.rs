use super::{Dir, TAGS};
use crate::{Error, Tagged, read_archive};
use std::io::Write as _;
use std::path::PathBuf;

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
            ("user_settings.db", "[]"),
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
    assert_eq!(read.settings.unwrap()["ShowHiddenItems"], true);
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
