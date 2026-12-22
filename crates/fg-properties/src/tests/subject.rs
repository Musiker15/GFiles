use super::Dir;
use crate::{Page, Subject, about, pages, subject};
use std::path::PathBuf;

fn pages_of(paths: &[PathBuf]) -> Vec<Page> {
    let about: Vec<_> = paths.iter().map(|path| about(path).unwrap()).collect();
    pages(&subject(paths.to_vec()).unwrap(), &about)
}

#[test]
fn a_file_has_its_five_pages_and_a_folder_its_two() {
    use Page::{Customization, Details, General, Hashes, Shortcut};
    let dir = Dir::new("pages");
    let text = dir.file("words.txt", "words");
    let link = dir.file("words.lnk", "");
    let web = dir.file("site.URL", "");
    let folder = dir.folder("folder");
    assert_eq!(pages_of(std::slice::from_ref(&text)), [General, Hashes, Details]);
    assert_eq!(pages_of(std::slice::from_ref(&folder)), [General, Customization]);
    assert_eq!(
        pages_of(std::slice::from_ref(&link)),
        [General, Hashes, Shortcut, Details, Customization]
    );
    assert_eq!(pages_of(&[web]), [General, Hashes, Shortcut, Details]);
    assert_eq!(pages_of(&[text.clone(), link]), [General, Details]);
    assert_eq!(pages_of(&[text, folder]), [General]);
}

#[test]
fn pages_come_in_the_order_of_files() {
    use Page::{Details, General, Hashes, Signatures};
    let dir = Dir::new("pages-signed");
    for name in ["setup.exe", "SETUP.MSI"] {
        assert_eq!(
            pages_of(&[dir.file(name, "MZ")]),
            [General, Signatures, Hashes, Details],
            "{name}"
        );
    }
}

#[test]
fn a_text_file_has_no_signatures_page() {
    let dir = Dir::new("pages-unsigned");
    assert!(!pages_of(&[dir.file("words.txt", "words")]).contains(&Page::Signatures));
    assert!(!pages_of(&[dir.folder("folder.exe")]).contains(&Page::Signatures));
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
