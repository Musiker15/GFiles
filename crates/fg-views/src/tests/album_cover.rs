//! The button over the picture of songs, and what becomes of their cover.

use super::properties::{FakeHost, Folder, about, label, save, settle_windows};
use super::property_pages::picture;
use crate::testing::{frame, greyed};
use glint_explorer::platform::pickers::fake::answer_with;
use glint_views::testing as glint;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const BUTTON: &str = "fg-properties-cover";
const SONG: &[u8] = include_bytes!("../../../fg-properties/src/tests/files/silence.mp3");

fn song(folder: &Folder, name: &str) -> PathBuf {
    let path = folder.file(name, 0);
    fs::write(&path, SONG).expect("written");
    path
}

/// Presses the `nth` item of the button's menu.
fn choose(visual: &mut VisualTestContext, nth: usize) {
    glint::click(visual, BUTTON);
    for _ in 0..nth {
        glint::press(visual, "down");
    }
    glint::press(visual, "enter");
    frame(visual);
}

/// Chooses `picture` as the cover, and waits until it is shown.
fn change(visual: &mut VisualTestContext, picture: &Path) {
    answer_with(vec![Ok(vec![picture.to_str().expect("text").to_owned()])]);
    choose(visual, 1);
    glint::settle(visual, "the picture is read", |visual| {
        !greyed(visual, "fg-properties-save")
    });
}

/// Whether the song at `path` has the picture at `picture`.
fn has(path: &Path, picture: &Path) -> bool {
    let (song, picture) = (fs::read(path).expect("read"), fs::read(picture).expect("read"));
    song.windows(picture.len()).any(|part| part == picture)
}

#[gpui_kit::test]
fn songs_offer_a_cover_and_texts_do_not(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let songs = [song(&folder, "a.mp3"), song(&folder, "b.MP3")];
    let text = folder.file("c.txt", 1);
    let named_so = folder.path().join("d.mp3");
    fs::create_dir(&named_so).expect("made");
    let mut offers = |paths: Vec<PathBuf>| {
        let (mut visual, _) = about(cx, &Rc::default(), paths);
        glint::has_id(&mut visual, BUTTON)
    };
    assert!(offers(songs.to_vec()));
    assert!(offers(vec![songs[0].clone()]));
    assert!(!offers(vec![text.clone()]));
    assert!(!offers(vec![songs[0].clone(), text]));
    assert!(!offers(vec![named_so]));
}

#[gpui_kit::test]
fn cancel_leaves_the_cover(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = song(&folder, "a.mp3");
    let (mut visual, view) = about(cx, &Rc::default(), vec![path.clone()]);
    drop(view);
    // Nothing is chosen in the first window.
    answer_with(vec![Ok(vec![])]);
    choose(&mut visual, 1);
    assert!(greyed(&mut visual, "fg-properties-save"));
    change(&mut visual, &picture(&folder, "a.png"));
    glint::press(&mut visual, "escape");
    settle_windows(cx, 0);
    assert_eq!(fs::read(&path).expect("read"), SONG);
}

#[gpui_kit::test]
fn a_cover_is_saved_to_every_song_by_its_old_name(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let cover = picture(&folder, "a.png");
    let songs = vec![song(&folder, "a.mp3"), song(&folder, "b.mp3")];
    let (mut visual, view) = about(cx, &Rc::default(), songs.clone());
    drop(view);
    change(&mut visual, &cover);
    save(&mut visual);
    settle_windows(cx, 0);
    assert!(songs.iter().all(|song| has(song, &cover)));

    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![songs[0].clone()]);
    super::properties::type_name(&mut visual, &view, "c.mp3");
    drop(view);
    choose(&mut visual, 2);
    save(&mut visual);
    settle_windows(cx, 0);
    assert!(!songs[0].exists() && !has(&folder.path().join("c.mp3"), &cover));
    assert!(has(&songs[1], &cover));
}

#[gpui_kit::test]
fn a_cover_that_is_not_taken_is_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = song(&folder, "a.mp3");
    let (mut visual, view) = about(cx, &Rc::default(), vec![path.clone()]);
    let large = folder.file("large.png", 10 * 1024 * 1024 + 1);
    let none = folder.file("none.png", 9);
    let text = |path: &Path| Ok(vec![path.to_str().expect("text").to_owned()]);
    answer_with(vec![text(&large), text(&none)]);
    let refused = "fg-properties-cover-refused";
    for why in ["The picture is larger than 10 MB", "The picture couldn't be read"] {
        choose(&mut visual, 1);
        glint::settle(&mut visual, "it is told", |visual| {
            glint::has_id(visual, refused) && label(visual, refused) == why
        });
        assert!(greyed(&mut visual, "fg-properties-save"));
    }
    // One that is taken, for a file that isn't what its name says.
    let cover = picture(&folder, "a.png");
    fs::write(&path, b"no song").expect("written");
    change(&mut visual, &cover);
    assert!(!glint::has_id(&mut visual, refused));
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    assert_eq!(
        label(&mut visual, failure),
        "a.mp3, Album cover: The tags of this file can't be changed"
    );
    assert!(!greyed(&mut visual, "fg-properties-save"), "the picture stays chosen");
    drop(view);
    fs::write(&path, SONG).expect("written");
    save(&mut visual);
    settle_windows(cx, 0);
    assert!(has(&path, &cover));
}

/// What protects the files would keep the cover from being written later.
#[gpui_kit::test]
fn a_cover_that_failed_leaves_the_file_writable(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = song(&folder, "a.mp3");
    let cover = picture(&folder, "a.png");
    let (mut visual, _view) = about(cx, &Rc::default(), vec![path.clone()]);
    fs::write(&path, b"no song").expect("written");
    change(&mut visual, &cover);
    glint::click(&mut visual, crate::sidebar::id_of("fg-properties-flag", "read-only"));
    save(&mut visual);
    glint::settle(&mut visual, "it is told", |visual| {
        glint::has_id(visual, ("fg-properties-failure", 0_usize))
    });
    let is_protected = || fs::metadata(&path).expect("there").permissions().readonly();
    assert!(!is_protected());
    fs::write(&path, SONG).expect("written");
    save(&mut visual);
    settle_windows(cx, 0);
    assert!(has(&path, &cover) && is_protected());
}
