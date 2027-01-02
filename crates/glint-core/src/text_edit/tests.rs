use super::*;
use crate::testing::{Scratch, icacls};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

/// A file named `name` in `folder` with `content`, opened.
fn opened(folder: &Scratch, name: &str, content: &[u8]) -> (PathBuf, String, Edited) {
    let path = folder.path().join(name);
    fs::write(&path, content).unwrap();
    let (text, edited) = open_now(&path, None).unwrap();
    (path, text, edited)
}

/// Saves `text` as it is saved when nobody was asked anything.
///
/// # Errors
///
/// As [`save_now`].
fn save(edited: &Edited, text: &str) -> Result<Edited, NotSaved> {
    save_now(edited, text, Saving::default())
}

#[test]
fn what_is_saved_keeps_all_that_the_file_had_besides_its_text() {
    const HIDDEN: u32 = 2;
    let folder = Scratch::new("text-edit-keeps");
    let (path, text, edited) = opened(&folder, "notes.txt", b"one\r\ntwo\r\n");
    let stream = format!("{}:Zone.Identifier", path.display());
    fs::write(&stream, "[ZoneTransfer]").unwrap();
    icacls(&path, &["/grant", "*S-1-1-0:(R)"]);
    glint_win::files::set_attributes(&path, HIDDEN).unwrap();
    let made = fs::metadata(&path).unwrap().creation_time();
    let rights = || {
        let told = std::process::Command::new("icacls").arg(&path).output().unwrap();
        String::from_utf8_lossy(&told.stdout).into_owned()
    };
    let before = rights();

    let edited = save(&edited, &text.replace("two", "2")).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"one\r\n2\r\n");
    assert_eq!(fs::read_to_string(&stream).unwrap(), "[ZoneTransfer]");
    let found = fs::metadata(&path).unwrap();
    assert_eq!(found.creation_time(), made);
    assert_eq!(found.file_attributes() & HIDDEN, HIDDEN);
    assert_eq!(rights(), before);
    // It goes on from there.
    save(&edited, "three\n").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"three\r\n");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1, "no other file is left");
}

#[test]
fn what_another_program_did_meanwhile_is_not_lost_unasked() {
    let folder = Scratch::new("text-edit-meanwhile");
    let (path, _, edited) = opened(&folder, "a.txt", b"mine");
    let over = Saving {
        over_others: true,
        ..Saving::default()
    };
    fs::write(&path, "theirs").unwrap();
    let refused = save(&edited, "mine too").unwrap_err();
    assert!(matches!(refused, NotSaved::Changed) && refused.is_overcome());
    assert_eq!(fs::read(&path).unwrap(), b"theirs");
    let edited = save_now(&edited, "mine too", over).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine too");

    fs::remove_file(&path).unwrap();
    let refused = save(&edited, "again").unwrap_err();
    assert!(matches!(refused, NotSaved::Gone) && refused.is_overcome());
    assert!(!path.exists());
    save_now(&edited, "again", over).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"again");
}

#[test]
fn a_file_that_cannot_be_replaced_stays_as_it_was() {
    let folder = Scratch::new("text-edit-held");
    let (path, _, edited) = opened(&folder, "a.txt", b"as it was");
    let held = File::options().read(true).share_mode(1).open(&path).unwrap();
    let refused = save(&edited, "new").unwrap_err();
    assert!(
        matches!(refused, NotSaved::InUse | NotSaved::NoPermission),
        "{refused:?}"
    );
    drop(held);
    assert_eq!(fs::read(&path).unwrap(), b"as it was");

    icacls(folder.path(), &["/deny", "*S-1-1-0:(WD)"]);
    let refused = save(&edited, "new").unwrap_err();
    icacls(folder.path(), &["/remove:d", "*S-1-1-0"]);
    assert!(matches!(refused, NotSaved::FolderClosed), "{refused:?}");
    assert_eq!(fs::read(&path).unwrap(), b"as it was");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1, "no other file is left");
}

#[test]
fn a_file_with_another_name_since_is_not_saved() {
    let folder = Scratch::new("text-edit-linked");
    let (path, _, edited) = opened(&folder, "a.txt", b"as it was");
    let other = folder.path().join("b.txt");
    fs::hard_link(&path, &other).unwrap();
    let over = Saving {
        over_others: true,
        ..Saving::default()
    };
    for how in [Saving::default(), over] {
        let refused = save_now(&edited, "new", how).unwrap_err();
        assert!(matches!(refused, NotSaved::SeveralNames), "{refused:?}");
    }
    assert_eq!(fs::read(&path).unwrap(), b"as it was");
    fs::remove_file(&other).unwrap();
    save(&edited, "new").unwrap();
}

#[test]
fn a_letter_that_the_file_cannot_hold_leaves_it_alone() {
    let folder = Scratch::new("text-edit-letter");
    let path = folder.path().join("old.txt");
    fs::write(&path, b"d\xE9j\xE0 vu").unwrap();
    let (text, edited) = open_now(&path, Some("windows-1252")).unwrap();
    let now = format!("{text} 漢");
    assert!(matches!(
        save(&edited, &now),
        Err(NotSaved::NoSuchLetter { letter: '漢', .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), b"d\xE9j\xE0 vu");
    let in_utf8 = Saving {
        as_utf8: true,
        ..Saving::default()
    };
    save_now(&edited, &now, in_utf8).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "\u{FEFF}déjà vu 漢");
}

#[test]
fn files_that_cannot_be_saved_whole_are_not_opened() {
    let folder = Scratch::new("text-edit-refused");
    let at = |name: &str| folder.path().join(name);
    let refused = |name: &str| open_now(&at(name), None).unwrap_err();

    fs::write(at("a.txt"), "text").unwrap();
    fs::hard_link(at("a.txt"), at("b.txt")).unwrap();
    assert!(matches!(refused("b.txt"), NotEdited::SeveralNames));
    let held = File::options().read(true).share_mode(1).open(at("a.txt")).unwrap();
    assert!(matches!(refused("b.txt"), NotEdited::SeveralNames), "while it is held");
    drop(held);

    fs::write(at("fixed.txt"), "text").unwrap();
    icacls(&at("fixed.txt"), &["/deny", "*S-1-1-0:(WD)"]);
    assert!(matches!(refused("fixed.txt"), NotEdited::NoPermission));
    icacls(&at("fixed.txt"), &["/remove:d", "*S-1-1-0"]);

    glint_win::files::set_attributes(&at("fixed.txt"), 1).unwrap();
    assert!(matches!(refused("fixed.txt"), NotEdited::ReadOnly));
    glint_win::files::set_attributes(&at("fixed.txt"), 0x80).unwrap();

    fs::write(at("large.txt"), vec![b'a'; MOST_TEXT + 1]).unwrap();
    assert!(matches!(refused("large.txt"), NotEdited::TooLarge));
    fs::write(at("long.txt"), vec![b'a'; 100 << 10]).unwrap();
    assert!(matches!(refused("long.txt"), NotEdited::TooLarge));

    let server = open_now(Path::new(r"\\nowhere.invalid\share\a.txt"), None);
    assert!(matches!(server, Err(NotEdited::OnServer)), "nothing is asked of it");
}

/// It may grow past what is opened here.
#[test]
fn a_text_that_became_large_is_saved_again_and_again() {
    let folder = Scratch::new("text-edit-grows");
    let (path, _, edited) = opened(&folder, "a.txt", b"small");
    let large = "a\n".repeat(MOST_TEXT / 2 + 10);
    let edited = save(&edited, &large).unwrap();
    assert!(holds(&edited.path, &edited.bytes).unwrap());
    save(&edited, &format!("{large}more")).unwrap();
    assert!(fs::read_to_string(&path).unwrap().ends_with("\nmore"));
    fs::write(&path, format!("{large}theirs")).unwrap();
    assert!(!holds(&edited.path, &edited.bytes).unwrap());
}

#[test]
fn a_file_is_told_by_its_number_after_it_was_saved_too() {
    let folder = Scratch::new("text-edit-number");
    let (path, _, edited) = opened(&folder, "a.txt", b"one");
    let number = |path: &Path| {
        let file = glint_win::files::stamp(&File::open(path).unwrap()).unwrap().identity;
        Some((file.volume_serial, file.file_index))
    };
    assert_eq!(edited.number(), number(&path));
    let edited = save(&edited, "two").unwrap();
    assert_eq!(edited.number(), number(&path));
    let other = folder.path().join("b.txt");
    fs::rename(&path, &other).unwrap();
    save(&edited.moved_to(other.clone()), "three").unwrap();
    assert_eq!(fs::read(&other).unwrap(), b"three");
    assert!(!path.exists());
}

#[test]
fn mixed_line_ends_stay_through_several_saves() {
    let folder = Scratch::new("text-edit-mixed");
    let (path, text, edited) = opened(&folder, "a.txt", b"one\r\ntwo\nthree\r\nfour");
    assert_eq!(text, "one\ntwo\nthree\nfour");
    let edited = save(&edited, "zero\none\ntwo\nthree\nfour").unwrap();
    let first = fs::read_to_string(&path).unwrap();
    assert!(first.ends_with("one\r\ntwo\nthree\r\nfour"), "{first:?}");
    save(&edited, "zero\none\ntwo\nthree\nfour and five").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), format!("{first} and five"));
}

/// Only who may make symbolic links can see this.
#[test]
fn a_link_stays_and_the_file_it_leads_to_is_saved() {
    let folder = Scratch::new("text-edit-link");
    let (real, link) = (folder.path().join("real.txt"), folder.path().join("link.txt"));
    fs::write(&real, "one").unwrap();
    if std::os::windows::fs::symlink_file(&real, &link).is_err() {
        return;
    }
    let (_, edited) = open_now(&link, None).unwrap();
    save(&edited, "two").unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&real).unwrap(), b"two");
}

#[test]
fn a_path_that_was_followed_is_an_ordinary_one() {
    let after = |path: &str| plain(PathBuf::from(path));
    assert_eq!(after(r"\\?\C:\x\a.txt"), PathBuf::from(r"C:\x\a.txt"));
    for path in [r"C:\x\a.txt", r"\\?\UNC\nas\a.txt", r"\\nas\x\a.txt"] {
        assert_eq!(after(path), PathBuf::from(path));
    }
}
