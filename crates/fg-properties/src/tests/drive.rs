use crate::drive::number_of;
use crate::{DriveAbout, drive};
use std::path::{Path, PathBuf};

fn stick() -> DriveAbout {
    DriveAbout {
        root: r"E:\".into(),
        label: "Stick".into(),
        letter: 'E',
        file_system: "exFAT".into(),
        used: 1,
        free: 1,
        capacity: 2,
        network: false,
        disc: false,
        windows: false,
        keeps_rights: false,
    }
}

#[test]
fn the_windows_drive_cannot_be_formatted() {
    let root = PathBuf::from(format!(r"{}\", std::env::var("SystemDrive").unwrap()));
    let windows = drive(&root).unwrap();
    assert!(windows.windows);
    assert!(!windows.can_be_formatted());
    assert!(windows.can_be_named());
    assert!(stick().can_be_formatted());
    let network = DriveAbout {
        network: true,
        ..stick()
    };
    let disc = DriveAbout { disc: true, ..stick() };
    for other in [network, disc] {
        assert!(!other.can_be_formatted());
        assert!(!other.can_be_named());
    }
}

/// Only read, never written.
#[test]
fn the_letter_is_no_part_of_the_label() {
    let about = drive(Path::new(r"C:\")).unwrap();
    assert!(!about.label.contains("C:"), "{}", about.label);
    assert_eq!(about.letter, 'C');
}

#[test]
fn a_letter_has_the_number_windows_knows_it_by() {
    assert_eq!(number_of('A'), Some(0));
    assert_eq!(number_of('d'), Some(3));
    assert_eq!(number_of('1'), None);
}
