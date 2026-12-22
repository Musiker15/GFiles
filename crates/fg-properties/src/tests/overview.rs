use super::Dir;
use crate::{LinkKind, about, drive};
use glint_model::entries::attr;
use std::path::Path;
use std::time::{Duration, SystemTime};

#[test]
fn a_file_tells_size_dates_and_attributes() {
    let dir = Dir::new("about");
    let path = dir.file("words.txt", vec![b'a'; 10_000]);
    glint_win::files::set_attributes(&path, attr::HIDDEN | attr::READONLY).unwrap();
    let about = about(&path).unwrap();
    glint_win::files::set_attributes(&path, 0).unwrap();
    assert_eq!(
        (about.name.as_str(), about.folder, about.link),
        ("words.txt", false, None)
    );
    assert_eq!(about.size, 10_000);
    let on_disk = about.on_disk.unwrap();
    assert!(on_disk >= 10_000 && on_disk.is_multiple_of(512), "{on_disk}");
    assert_eq!(
        about.attributes & (attr::HIDDEN | attr::READONLY),
        attr::HIDDEN | attr::READONLY
    );
    assert!(!about.kind.is_empty() && !about.online_only && !about.downloaded);
    for time in [about.created, about.modified, about.accessed] {
        let age = SystemTime::now().duration_since(time).unwrap_or_default();
        assert!(age < Duration::from_mins(5), "{age:?}");
    }
}

#[test]
fn a_folder_and_what_leads_away_say_so() {
    let dir = Dir::new("kinds");
    let folder = about(&dir.folder("folder")).unwrap();
    assert!(folder.folder && folder.on_disk.is_none() && folder.size == 0);
    assert_eq!(about(&dir.file("a.LNK", "")).unwrap().link, Some(LinkKind::Shell));
    assert_eq!(about(&dir.file("a.url", "")).unwrap().link, Some(LinkKind::Web));
    let junction = dir.join("junction");
    glint_win::files::make_junction(&junction, &dir.join("folder")).unwrap();
    let found = about(&junction).unwrap();
    assert_eq!(found.link, Some(LinkKind::Symbolic));
    assert!(found.leads_to.is_some());
    assert!(about(&dir.join("gone")).is_err());
}

#[test]
fn a_downloaded_file_says_so() {
    let dir = Dir::new("downloaded");
    let path = dir.file("setup.exe", "MZ");
    let mut stream = path.clone().into_os_string();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    assert!(about(&path).unwrap().downloaded);
}

#[test]
fn the_windows_drive_tells_its_space() {
    let about = drive(Path::new(r"C:\")).unwrap();
    assert_eq!((about.letter, about.network, about.disc), ('C', false, false));
    assert_eq!(about.used + about.free, about.capacity);
    assert!(about.capacity > 0 && !about.file_system.is_empty());
}
