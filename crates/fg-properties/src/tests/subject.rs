use super::Dir;
use crate::{Page, Subject, about, named_streams, pages, remove_stream, subject};
use std::path::PathBuf;

fn pages_of(paths: &[PathBuf]) -> Vec<Page> {
    let about: Vec<_> = paths.iter().map(|path| about(path).unwrap()).collect();
    pages(&subject(paths.to_vec()).unwrap(), &about)
}

#[test]
fn a_file_has_its_six_pages_and_a_folder_its_three() {
    use Page::{Customization, Details, General, Hashes, Security, Shortcut};
    let dir = Dir::new("pages");
    let text = dir.file("words.txt", "words");
    let link = dir.file("words.lnk", "");
    let web = dir.file("site.URL", "");
    let folder = dir.folder("folder");
    assert_eq!(
        pages_of(std::slice::from_ref(&text)),
        [General, Security, Hashes, Details]
    );
    assert_eq!(
        pages_of(std::slice::from_ref(&folder)),
        [General, Security, Customization]
    );
    assert_eq!(
        pages_of(std::slice::from_ref(&link)),
        [General, Security, Hashes, Shortcut, Details, Customization]
    );
    assert_eq!(pages_of(&[web]), [General, Security, Hashes, Shortcut, Details]);
    assert_eq!(pages_of(&[text.clone(), link]), [General, Details]);
    assert_eq!(pages_of(&[text, folder]), [General]);
}

#[test]
fn pages_come_in_the_order_of_files() {
    use Page::{Compatibility, Details, General, Hashes, Security, Signatures};
    let dir = Dir::new("pages-signed");
    assert_eq!(
        pages_of(&[dir.file("SETUP.MSI", "MZ")]),
        [General, Signatures, Security, Hashes, Details]
    );
    assert_eq!(
        pages_of(&[dir.file("setup.exe", "MZ")]),
        [General, Signatures, Security, Hashes, Details, Compatibility]
    );
}

#[test]
fn a_text_file_has_no_signatures_page() {
    let dir = Dir::new("pages-unsigned");
    assert!(!pages_of(&[dir.file("words.txt", "words")]).contains(&Page::Signatures));
    assert!(!pages_of(&[dir.folder("folder.exe")]).contains(&Page::Signatures));
}

/// FAT has no list of who may do what.
#[test]
fn a_stick_with_fat_has_no_security_page() {
    let dir = Dir::new("pages-fat");
    let path = dir.file("words.txt", "words");
    let mut item = about(&path).unwrap();
    let subject = subject(vec![path]).unwrap();
    assert!(pages(&subject, std::slice::from_ref(&item)).contains(&Page::Security));
    item.keeps_rights = false;
    assert!(!pages(&subject, &[item]).contains(&Page::Security));
}

#[test]
fn a_link_to_a_folder_has_no_security_page() {
    let dir = Dir::new("pages-link");
    let (folder, link) = (dir.folder("folder"), dir.join("link"));
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&folder)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    assert!(!pages_of(&[link]).contains(&Page::Security));
}

#[test]
fn the_root_of_a_drive_is_the_drive() {
    let drive = Subject::Drive(PathBuf::from(r"C:\"));
    assert_eq!(subject(vec![r"C:\".into()]), Some(drive.clone()));
    assert_eq!(subject(vec!["c:".into()]), Some(drive.clone()));
    assert_eq!(pages(&drive, &[]), [Page::General]);
    let folder = PathBuf::from(r"C:\Windows");
    assert_eq!(subject(vec![folder.clone()]), Some(Subject::Items(vec![folder])));
    let share = PathBuf::from(r"\\server\share\");
    assert_eq!(subject(vec![share.clone()]), Some(Subject::Items(vec![share])));
    let two = vec![PathBuf::from(r"C:\"), PathBuf::from(r"D:\")];
    assert_eq!(subject(two.clone()), Some(Subject::Items(two)));
    assert_eq!(subject(Vec::new()), None);
}

#[test]
fn a_file_with_a_stream_has_a_page_for_it() {
    let dir = Dir::new("pages-streams");
    let file = dir.file("words.txt", "words");
    assert!(!pages_of(std::slice::from_ref(&file)).contains(&Page::Streams));
    let stream = |name: &str| format!("{}:{name}", file.display());
    std::fs::write(stream("Zone.Identifier"), "[ZoneTransfer]").unwrap();
    std::fs::write(stream("Größe"), "xyz").unwrap();
    assert_eq!(pages_of(std::slice::from_ref(&file)).last(), Some(&Page::Streams));
    let found = |file: &std::path::Path| -> Vec<(String, u64)> {
        let mut found: Vec<_> = named_streams(file)
            .into_iter()
            .map(|stream| (stream.name.into_string().unwrap(), stream.size))
            .collect();
        found.sort();
        found
    };
    assert_eq!(found(&file), [("Größe".into(), 3), ("Zone.Identifier".into(), 14)]);
    // The file itself is never what is removed.
    for name in ["$DATA", "", ":$DATA", "none"] {
        remove_stream(&file, name.as_ref()).unwrap();
    }
    remove_stream(&file, "größe".as_ref()).unwrap();
    assert_eq!(found(&file), [("Zone.Identifier".into(), 14)]);
    assert_eq!(std::fs::read(&file).unwrap(), b"words");
}
