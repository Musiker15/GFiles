//! The pages of the properties window after the first: checksums, shortcuts, details and icons.

use super::properties::{FakeHost, Folder, about, label, page, save, type_name, value};
use crate::properties::PropertiesWindow;
use crate::sidebar::id_of;
use crate::testing::{frame, greyed};
use fg_properties::{Signature, SignedIn};
use glint_core::thumbs::Pixels as Picture;
use glint_core::thumbs::folder_icon::{self, Drawn};
use glint_explorer::explorer;
use glint_explorer::platform::pickers::fake::{answer_with, asked};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use glint_win::shell::Shortcut;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

const MD5_OF_ABC: &str = "900150983cd24fb0d6963f7d28e17f72";
const SHA256_OF_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const SHA512_OF_ABC: &str = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
                             2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";

/// A file with "abc" in it.
fn abc(folder: &Folder, name: &str) -> PathBuf {
    let path = folder.file(name, 0);
    fs::write(&path, "abc").expect("written");
    path
}

pub(super) fn open(visual: &mut VisualTestContext, key: &str) {
    glint::click(visual, page(key));
    frame(visual);
}

fn sum(name: &str) -> ElementId {
    id_of("fg-properties-hash", name)
}

/// Waits until the row of `name` has its sum.
fn settle_sum(visual: &mut VisualTestContext, name: &str) -> String {
    glint::settle(visual, "the sum is made", |visual| {
        glint::has_id(visual, sum(name)) && !label(visual, sum(name)).contains('…')
    });
    label(visual, sum(name))
}

/// Pastes `text` in the box of the sum to compare with, and waits for what comes of it.
fn compare(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, text: &str) -> String {
    let input = visual.update(|_, cx| view.read(cx).hash_input(cx));
    glint_kit::testing::type_into(visual, &input, text);
    settle_result(visual)
}

fn settle_result(visual: &mut VisualTestContext) -> String {
    glint::settle(visual, "it is compared", |visual| {
        glint::has_id(visual, "fg-properties-hash-result") && !label(visual, "fg-properties-hash-result").contains('…')
    });
    label(visual, "fg-properties-hash-result")
}

#[gpui_kit::test]
fn nothing_is_read_before_the_hashes_are_opened(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = abc(&folder, "a.txt");
    let (mut visual, view) = about(cx, &Rc::default(), vec![path]);
    assert!(!visual.update(|_, cx| view.read(cx).makes_hashes(cx)));
    open(&mut visual, "hashes");
    assert_eq!(settle_sum(&mut visual, "SHA256"), format!("SHA256: {SHA256_OF_ABC}"));
    assert_eq!(settle_sum(&mut visual, "CRC32"), "CRC32: 352441c2");
    assert!(
        !glint::has_id(&mut visual, sum("SHA512")),
        "listed only when it is chosen"
    );
    assert!(greyed(&mut visual, "fg-properties-save"));
}

#[gpui_kit::test]
fn a_pasted_sum_is_found_whatever_is_listed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![abc(&folder, "a.txt")]);
    open(&mut visual, "hashes");
    let line = format!("{}  a.txt", MD5_OF_ABC.to_uppercase());
    assert_eq!(compare(&mut visual, &view, &line), "Matches MD5");
    assert_eq!(compare(&mut visual, &view, &"0".repeat(32)), "No matches found");
    // Not listed, and made for this alone.
    assert_eq!(compare(&mut visual, &view, SHA512_OF_ABC), "Matches SHA512");
    assert!(!glint::has_id(&mut visual, sum("SHA512")));
}

#[gpui_kit::test]
fn another_file_is_compared_by_its_sum(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (one, same) = (abc(&folder, "a.txt"), abc(&folder, "b.txt"));
    let other = folder.file("c.txt", 3);
    let (mut visual, _) = about(cx, &Rc::default(), vec![one]);
    open(&mut visual, "hashes");
    let chosen = |path: &PathBuf| Ok(vec![path.display().to_string()]);
    answer_with(vec![Ok(vec![]), chosen(&same), chosen(&other)]);
    glint::click(&mut visual, "fg-properties-hash-compare");
    assert!(
        !glint::has_id(&mut visual, "fg-properties-hash-result"),
        "none was chosen"
    );
    glint::click(&mut visual, "fg-properties-hash-compare");
    assert_eq!(settle_result(&mut visual), "Matches SHA256");
    glint::click(&mut visual, "fg-properties-hash-compare");
    glint::settle(&mut visual, "the other is compared", |visual| {
        glint::has_id(visual, "fg-properties-hash-result")
            && label(visual, "fg-properties-hash-result") == "No matches found"
    });
    assert_eq!(asked().len(), 3);
}

#[gpui_kit::test]
fn which_sums_are_listed_is_kept(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, _) = about(cx, &Rc::default(), vec![abc(&folder, "a.txt")]);
    open(&mut visual, "hashes");
    settle_sum(&mut visual, "MD5");
    let press = |visual: &mut VisualTestContext, times: usize| {
        glint::click(visual, "fg-properties-hash-choose");
        for _ in 0..times {
            glint::press(visual, "down");
        }
        glint::press(visual, "enter");
        frame(visual);
    };
    // The last of the six, and then the second.
    press(&mut visual, 6);
    assert_eq!(settle_sum(&mut visual, "SHA512"), format!("SHA512: {SHA512_OF_ABC}"));
    press(&mut visual, 2);
    assert!(!glint::has_id(&mut visual, sum("MD5")));
    let words = visual.update(|_, cx| state::settings(cx).sidebar_folded.clone());
    assert_eq!(words, ["files:hash:SHA512", "files:hash:MD5"]);
}

#[gpui_kit::test]
fn a_file_another_app_holds_says_so_and_can_be_tried_again(cx: &mut TestAppContext) {
    use std::os::windows::fs::OpenOptionsExt as _;
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = abc(&folder, "a.txt");
    let (mut visual, _) = about(cx, &Rc::default(), vec![path.clone()]);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .expect("held");
    open(&mut visual, "hashes");
    glint::settle(&mut visual, "it is told", |visual| {
        glint::has_id(visual, "fg-properties-hash-failed")
    });
    assert!(label(&mut visual, "fg-properties-hash-failed").starts_with("Another app has the file open"));
    drop(held);
    glint::click(&mut visual, "fg-properties-hash-again");
    settle_sum(&mut visual, "MD5");
}

/// Makes a shortcut at `path` to `target`.
fn link(path: &Path, target: &Path) {
    glint_win::com::mta();
    let shortcut = Shortcut::new().expect("made");
    shortcut.set_target(target).expect("pointed");
    shortcut.save(path).expect("written");
}

/// Opens the page of the shortcut at `path`, once it is read.
fn shortcut(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    path: PathBuf,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = about(cx, host, vec![path]);
    open(&mut visual, "shortcut");
    glint::settle(&mut visual, "the shortcut is read", |visual| {
        glint::has_id(visual, id_of("fg-properties-value", "shortcut-kind"))
    });
    (visual, view)
}

fn type_target(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, text: &str) {
    let (target, _) = visual.update(|_, cx| view.read(cx).shortcut_inputs(cx));
    glint_kit::testing::type_into(visual, &target, text);
    frame(visual);
}

#[gpui_kit::test]
fn a_shortcut_is_shown_and_what_was_changed_is_written(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let program = folder.file("tool.exe", 1);
    let path = folder.path().join("Tool.lnk");
    link(&path, &program);
    let before = fg_properties::read_link(&path).expect("read");
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = shortcut(cx, &host, path.clone());
    assert_eq!(value(&mut visual, "shortcut-kind"), "Shortcut type: Application");
    glint::click(&mut visual, "fg-properties-open-location");
    assert_eq!(*host.revealed.borrow(), [program]);
    assert!(greyed(&mut visual, "fg-properties-save"));
    let (_, arguments) = visual.update(|_, cx| view.read(cx).shortcut_inputs(cx));
    glint_kit::testing::type_into(&mut visual, &arguments, "--new");
    glint::click(&mut visual, "fg-properties-as-admin");
    glint::click(&mut visual, ElementId::Integer(2));
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    let after = fg_properties::read_link(&path).expect("read");
    let wanted = fg_properties::Link {
        arguments: "--new".into(),
        as_admin: true,
        show: fg_properties::Show::Maximized,
        ..before
    };
    assert_eq!(after, wanted);
}

#[gpui_kit::test]
fn a_shortcut_without_a_target_is_not_written(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.path().join("Notes.lnk");
    link(&path, &folder.file("notes.txt", 1));
    let before = fs::read(&path).expect("read");
    let (mut visual, view) = shortcut(cx, &Rc::default(), path.clone());
    assert!(
        !glint::has_id(&mut visual, "fg-properties-as-admin"),
        "only for programs"
    );
    type_target(&mut visual, &view, " ");
    save(&mut visual);
    assert_eq!(
        label(&mut visual, ("fg-properties-failure", 0_usize)),
        "Target: A shortcut needs a target"
    );
    assert_eq!(fs::read(&path).expect("read"), before);
}

#[gpui_kit::test]
fn a_web_link_has_its_address_alone_and_takes_no_script(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("Site.url", 0);
    fs::write(&path, "[InternetShortcut]\r\nURL=https://example.com/\r\n").expect("written");
    let (mut visual, view) = shortcut(cx, &Rc::default(), path.clone());
    assert_eq!(value(&mut visual, "shortcut-kind"), "Shortcut type: Web link");
    assert!(!glint::has_id(&mut visual, "fg-properties-open-location"));
    type_target(&mut visual, &view, "javascript:alert(1)");
    save(&mut visual);
    assert!(label(&mut visual, ("fg-properties-failure", 0_usize)).starts_with("Address: "));
    let kept = fg_properties::read_web_link(&path).expect("read");
    assert_eq!(kept, "https://example.com/");
    type_target(&mut visual, &view, "https://example.org/new");
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    let now = fg_properties::read_web_link(&path).expect("read");
    assert_eq!(now, "https://example.org/new");
}

const TITLE: &str = "System.Title";

/// A picture without a title.
pub(super) fn picture(folder: &Folder, name: &str) -> PathBuf {
    let path = folder.path().join(name);
    image::RgbImage::new(8, 8).save(&path).expect("written");
    path
}

/// The title of the file at `path`.
pub(super) fn title(path: &Path) -> fg_properties::Value {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let found = fg_properties::details(&[path.to_path_buf()], &stop).expect("read");
    let one = found.into_iter().find(|detail| detail.key == TITLE);
    one.expect("it can have one").value
}

fn values(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> Vec<(&'static str, SharedString)> {
    visual.update(|_, cx| view.read(cx).detail_values(cx))
}

/// Opens the page of the details of `paths`, once they are read.
pub(super) fn details(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    paths: Vec<PathBuf>,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = about(cx, host, paths);
    assert_eq!(values(&mut visual, &view).len(), 0, "nothing is read before");
    open(&mut visual, "details");
    settle_details(&mut visual, &view);
    (visual, view)
}

fn settle_details(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) {
    glint::settle(visual, "the details are read", |visual| {
        !values(visual, view).is_empty()
    });
}

pub(super) fn type_title(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, text: &str) {
    let input = visual.update(|_, cx| view.read(cx).detail_input(TITLE, cx));
    glint_kit::testing::type_into(visual, &input, text);
    frame(visual);
}

pub(super) fn one(text: &str) -> fg_properties::Value {
    fg_properties::Value::One(text.into())
}

/// Folds what stands over the button that clears, presses it and confirms.
fn clear(visual: &mut VisualTestContext) {
    for part in ["details-general", "details-image"] {
        glint::click(visual, id_of("fg-properties-fold", part));
        frame(visual);
    }
    // Only once it is known that the file can be written to, which another thread finds out.
    glint::settle(visual, "they can be cleared", |visual| {
        glint::has_id(visual, "fg-properties-clear")
    });
    glint::click(visual, "fg-properties-clear");
    glint::click(visual, "confirm-ok");
}

/// The sums and the size are those of the file as it is, not of the one it was before GFiles wrote to it.
#[gpui_kit::test]
fn what_was_read_is_read_again_once_the_file_was_written(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let long = Some("long ".repeat(2000));
    assert_eq!(fg_properties::write_details(&path, &[(TITLE, long)]).len(), 0);
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![path]);
    let size = value(&mut visual, "size");
    open(&mut visual, "hashes");
    let before = settle_sum(&mut visual, "SHA256");
    open(&mut visual, "details");
    settle_details(&mut visual, &view);
    clear(&mut visual);
    glint::settle(&mut visual, "they are read again", |visual| {
        !host.changed.borrow().is_empty() && !values(visual, &view).is_empty()
    });
    open(&mut visual, "hashes");
    assert_ne!(settle_sum(&mut visual, "SHA256"), before);
    open(&mut visual, "general");
    assert_ne!(value(&mut visual, "size"), size);
}

/// Whether they can be written is seen by opening the file for that, which fails while the sums are made.
#[gpui_kit::test]
fn the_details_wait_until_the_sums_let_go_of_the_file(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = about(cx, &Rc::default(), vec![picture(&folder, "a.jpg")]);
    let readers = visual.update(|_, cx| view.read(cx).clone_readers());
    let reading = readers.update(&mut visual, |readers, _| readers.begin()).expect("free");
    open(&mut visual, "details");
    visual.run_until_parked();
    assert!(reading.stop.load(Ordering::Relaxed), "it is asked to end");
    assert_eq!(values(&mut visual, &view).len(), 0, "it hasn't ended yet");
    open(&mut visual, "hashes");
    visual.run_until_parked();
    assert!(
        !visual.update(|_, cx| view.read(cx).makes_hashes(cx)),
        "nor is it read again"
    );
    drop(reading);
    settle_sum(&mut visual, "SHA256");
    open(&mut visual, "details");
    settle_details(&mut visual, &view);
    type_title(&mut visual, &view, "One");
}

#[gpui_kit::test]
fn closing_waits_until_the_properties_are_cleared(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let title_one = [(TITLE, Some("One".into()))];
    assert_eq!(fg_properties::write_details(&path, &title_one).len(), 0);
    let (mut visual, view) = details(cx, &Rc::default(), vec![path.clone()]);
    let readers = visual.update(|_, cx| view.read(cx).clone_readers());
    let reading = readers.update(&mut visual, |readers, _| readers.begin()).expect("free");
    clear(&mut visual);
    visual.update(|window, cx| view.update(cx, |view, cx| view.leave(window, cx)));
    assert_eq!(cx.windows().len(), 1);
    drop(reading);
    super::properties::settle_windows(cx, 0);
    assert_eq!(title(&path), fg_properties::Value::None);
}

#[gpui_kit::test]
fn a_file_is_protected_after_the_other_pages_wrote_to_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let (mut visual, view) = details(cx, &Rc::default(), vec![path.clone()]);
    type_title(&mut visual, &view, "Straße");
    open(&mut visual, "general");
    glint::click(&mut visual, id_of("fg-properties-flag", "read-only"));
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    let written = title(&path);
    let mut rights = fs::metadata(&path).expect("there").permissions();
    let protected = rights.readonly();
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "a file of the test's own on Windows"
    )]
    rights.set_readonly(false);
    fs::set_permissions(&path, rights).expect("changed");
    assert_eq!((written, protected), (one("Straße"), true));
}

/// A box of one line shows no line breaks. That alone is no change.
#[gpui_kit::test]
fn a_line_break_that_a_box_cannot_show_is_no_change(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.path().join("Tool.lnk");
    link(&path, &folder.file("tool.exe", 1));
    let before = fg_properties::read_link(&path).expect("read");
    let after = fg_properties::Link {
        arguments: "one\ntwo".into(),
        ..before.clone()
    };
    fg_properties::write_link(&path, &before, &after).expect("written");
    let (mut visual, _) = shortcut(cx, &Rc::default(), path);
    assert!(greyed(&mut visual, "fg-properties-save"));
}

/// Another program that lets a file be read, and not written.
fn hold(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt as _;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .expect("held")
}

#[gpui_kit::test]
fn a_title_is_typed_and_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = details(cx, &host, vec![path.clone()]);
    let shown = values(&mut visual, &view);
    assert!(shown.contains(&("System.ItemNameDisplay", "a.jpg".into())));
    assert!(greyed(&mut visual, "fg-properties-save"));
    assert!(greyed(&mut visual, "fg-properties-clear"), "there is nothing to clear");
    type_title(&mut visual, &view, "Straße");
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    assert_eq!(title(&path), one("Straße"));
    assert_eq!(*host.changed.borrow(), [path]);
}

#[gpui_kit::test]
fn what_differs_says_so_and_stays_unless_it_is_typed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let paths = [picture(&folder, "a.jpg"), picture(&folder, "b.jpg")];
    for (path, text) in paths.iter().zip(["One", "Two"]) {
        assert_eq!(
            fg_properties::write_details(path, &[(TITLE, Some(text.into()))]).len(),
            0
        );
    }
    let (mut visual, view) = details(cx, &Rc::default(), paths.to_vec());
    let hint = visual.update(|_, cx| {
        let input = view.read(cx).detail_input(TITLE, cx);
        input.read(cx).presentation().placeholder().clone()
    });
    assert_eq!(hint, "(multiple values)");
    assert!(values(&mut visual, &view).contains(&(TITLE, SharedString::default())));
    assert!(greyed(&mut visual, "fg-properties-save"));
    type_title(&mut visual, &view, "Both");
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    assert_eq!(paths.map(|path| title(&path)), [one("Both"), one("Both")]);
}

#[gpui_kit::test]
fn a_file_open_elsewhere_is_named_and_the_input_stays(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let (mut visual, view) = details(cx, &Rc::default(), vec![path.clone()]);
    type_title(&mut visual, &view, "Straße");
    let held = hold(&path);
    save(&mut visual);
    let settle_question = |visual: &mut VisualTestContext| {
        glint::settle(visual, "it is asked", |visual| {
            glint::has_id(visual, "fg-properties-retry")
        });
    };
    settle_question(&mut visual);
    assert!(label(&mut visual, ("fg-properties-failure", 0_usize)).starts_with("a.jpg: "));
    glint::click(&mut visual, "fg-properties-stay");
    glint::settle(&mut visual, "the question is gone", |visual| {
        !glint::has_id(visual, "fg-properties-retry")
    });
    assert!(values(&mut visual, &view).contains(&(TITLE, "Straße".into())));
    save(&mut visual);
    settle_question(&mut visual);
    drop(held);
    glint::click(&mut visual, "fg-properties-retry");
    super::properties::settle_windows(cx, 0);
    assert_eq!(title(&path), one("Straße"));
}

#[gpui_kit::test]
fn a_window_closed_anyway_writes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let (mut visual, view) = details(cx, &Rc::default(), vec![path.clone()]);
    type_title(&mut visual, &view, "Straße");
    let held = hold(&path);
    save(&mut visual);
    glint::settle(&mut visual, "it is asked", |visual| {
        glint::has_id(visual, "fg-properties-leave")
    });
    glint::click(&mut visual, "fg-properties-leave");
    super::properties::settle_windows(cx, 0);
    drop(held);
    assert_eq!(title(&path), fg_properties::Value::None);
}

#[gpui_kit::test]
fn all_properties_are_cleared_once_it_is_confirmed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    assert_eq!(
        fg_properties::write_details(&path, &[(TITLE, Some("One".into()))]).len(),
        0
    );
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = details(cx, &host, vec![path.clone()]);
    // Makes room for the button at the end.
    for part in ["details-general", "details-image"] {
        glint::click(&mut visual, id_of("fg-properties-fold", part));
        frame(&mut visual);
    }
    glint::click(&mut visual, "fg-properties-clear");
    glint::click(&mut visual, "confirm-cancel");
    assert_eq!(title(&path), one("One"));
    glint::settle(&mut visual, "the question is gone", |visual| {
        !glint::has_id(visual, "confirm-ok")
    });
    glint::click(&mut visual, "fg-properties-clear");
    glint::click(&mut visual, "confirm-ok");
    glint::settle(&mut visual, "they are read again", |visual| {
        !host.changed.borrow().is_empty() && !values(visual, &view).is_empty()
    });
    assert_eq!(title(&path), fg_properties::Value::None);
    assert!(greyed(&mut visual, "fg-properties-clear"));
}

#[gpui_kit::test]
fn a_file_without_fields_has_no_button_to_clear(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = details(cx, &Rc::default(), vec![folder.file("a.txt", 3)]);
    assert!(!glint::has_id(&mut visual, "fg-properties-clear"));
    glint::click(&mut visual, id_of("fg-properties-fold", "details-general"));
    assert_ne!(values(&mut visual, &view).len(), 0);
}

#[gpui_kit::test]
fn a_long_value_has_its_height_in_the_first_frame(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let name = format!("{}.txt", "a name of many words ".repeat(9).trim_end());
    let (mut visual, _view) = details(cx, &Rc::default(), vec![folder.file(&name, 3)]);
    let height = |visual: &mut VisualTestContext| {
        let line = id_of("fg-properties-line", "System.ItemNameDisplay");
        visual.update(|window, _| window.find(line).bounds().size.height)
    };
    frame(&mut visual);
    let wide = height(&mut visual);

    // It draws a frame by itself.
    visual.simulate_resize(size(px(520.), px(480.)));
    let first = height(&mut visual);
    frame(&mut visual);

    assert!(first > wide, "{first} is as high as in the wide window");
    assert_eq!(first, height(&mut visual), "it was cut off for a frame");
}

/// Opens the page of the icon of `path`, once Windows' icons are there.
fn customize(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    path: PathBuf,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = about(cx, host, vec![path]);
    open(&mut visual, "customization");
    settle_icons(&mut visual, &view, 100);
    (visual, view)
}

fn icon_of(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> (Option<i32>, usize) {
    visual.update(|_, cx| view.read(cx).chosen_icon(cx))
}

fn settle_icons(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>, count: usize) {
    glint::settle(visual, "the icons are there", |visual| icon_of(visual, view).1 >= count);
}

/// What is in the `desktop.ini` of `folder`, whose letters are all ones ASCII has.
fn folder_settings(folder: &Path) -> String {
    let bytes = fs::read(folder.join("desktop.ini")).unwrap_or_default();
    bytes
        .into_iter()
        .filter(u8::is_ascii_graphic)
        .map(char::from)
        .collect::<String>()
        .to_lowercase()
}

#[gpui_kit::test]
fn a_folder_is_given_an_icon(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.path().join("a");
    fs::create_dir(&path).expect("made");
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = customize(cx, &host, path.clone());
    assert!(greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, ("fg-properties-icon", 4_usize));
    frame(&mut visual);
    assert_eq!(icon_of(&mut visual, &view).0, Some(4));
    assert!(!path.join("desktop.ini").exists(), "nothing is written before");
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    assert!(folder_settings(&path).contains("shell32.dll,4"));
    assert_eq!(*host.changed.borrow(), [path]);
}

/// The main window takes it back, with what GFiles had drawn for the folder.
#[gpui_kit::test]
fn an_icon_from_a_file_can_be_taken_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.path().join("a");
    fs::create_dir(&path).expect("made");
    let drawn = Drawn {
        color: 0x00ff_0000,
        sign: None,
    };
    let picture = Picture {
        width: 16,
        height: 16,
        bgra: [0, 0, 255, 255].repeat(256),
    };
    folder_icon::draw(&path, &drawn, &[picture]).expect("it gets it");
    let of_our_own = path.join(drawn.file_name());
    assert!(of_our_own.exists());
    let (mut visual, _) = customize(cx, &Rc::default(), path.clone());
    let main = visual.update(|_, cx| explorer::explorer(cx));
    glint::click(&mut visual, ("fg-properties-icon", 4_usize));
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    assert!(folder_settings(&path).contains("shell32.dll,4"));
    assert!(!of_our_own.exists(), "nothing shows it any more");
    let task = main.update(cx, |main, cx| main.undo(None, cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(folder_icon::of(&path).and_then(|folder| folder.drawn()), Some(drawn));
    assert!(of_our_own.exists());
}

#[gpui_kit::test]
fn the_keyboard_walks_the_icons(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = customize(cx, &Rc::default(), folder.path());
    glint::click(&mut visual, ("fg-properties-icon", 0_usize));
    let mut after = |keys: &str| {
        visual.simulate_keystrokes(keys);
        frame(&mut visual);
        icon_of(&mut visual, &view)
    };
    assert_eq!(after("right right left").0, Some(1));
    let (Some(under), count) = after("down") else {
        panic!("one is chosen");
    };
    assert!(under > 2, "a row holds more than {under}");
    assert_eq!(after("up").0, Some(1));
    assert_eq!(after("up").0, Some(1), "there is none over it");
    let last = i32::try_from(count - 1).expect("not that many");
    assert_eq!(after("end").0, Some(last));
    assert_eq!(after("home").0, Some(0));
}

#[gpui_kit::test]
fn a_shortcut_gets_its_own_icon_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    glint_win::com::mta();
    let folder = Folder::new();
    let path = folder.path().join("a.lnk");
    let link = Shortcut::new().expect("made");
    let target = folder.file("a.exe", 1);
    link.set_target(&target).expect("set");
    link.save(&path).expect("saved");
    let icon = fg_properties::Picked {
        file: target.clone(),
        index: 3,
    };
    fg_properties::set_link_icon(&path, Some(&icon)).expect("set");
    let (mut visual, view) = customize(cx, &Rc::default(), path.clone());
    glint::click(&mut visual, ("fg-properties-icon", 1_usize));
    glint::click(&mut visual, "fg-properties-icon-default");
    frame(&mut visual);
    assert_eq!(icon_of(&mut visual, &view).0, None);
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    let link = Shortcut::new().expect("made");
    link.load(&path).expect("read");
    assert_eq!(link.icon().filter(|(file, _)| !file.is_empty()), None);
    assert_eq!(link.target(), Some(target.into_os_string()));
}

#[gpui_kit::test]
fn a_picture_is_made_into_an_icon_where_it_is_asked_for(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let from = picture(&folder, "a.jpg");
    let ico = folder.path().join("a.ico");
    let text = |path: &Path| path.to_str().expect("text").to_owned();
    let (mut visual, view) = customize(cx, &Rc::default(), folder.path());
    answer_with(vec![Ok(vec![text(&from)]), Ok(vec![]), Ok(vec![text(&ico)])]);
    glint::click(&mut visual, "fg-properties-icon-browse");
    let settle_picture = |visual: &mut VisualTestContext| {
        glint::settle(visual, "it is a picture", |visual| {
            glint::has_id(visual, "fg-properties-convert")
        });
    };
    settle_picture(&mut visual);
    assert_eq!(icon_of(&mut visual, &view), (None, 0));
    // Cancelled.
    glint::click(&mut visual, "fg-properties-convert");
    settle_picture(&mut visual);
    assert!(!ico.exists());
    glint::click(&mut visual, "fg-properties-convert");
    settle_icons(&mut visual, &view, 1);
    assert!(ico.exists());
    assert_eq!(icon_of(&mut visual, &view), (Some(0), 1));
    assert_eq!(asked().len(), 3);
    save(&mut visual);
    super::properties::settle_windows(cx, 0);
    assert!(folder_settings(&folder.path()).contains("a.ico"));
}

#[gpui_kit::test]
fn a_file_without_icons_is_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = customize(cx, &Rc::default(), folder.path());
    let input = visual.update(|_, cx| view.read(cx).icons_input(cx));
    for (path, said) in [
        (folder.file("a.txt", 3), "There are no icons in this file"),
        (folder.path().join("gone.dll"), "There is no such file"),
    ] {
        visual.update(|window, cx| input.update(cx, |input, cx| input.set_value("", window, cx)));
        glint_kit::testing::type_into(&mut visual, &input, path.to_str().expect("text"));
        glint::settle(&mut visual, "it is told", |visual| {
            glint::has_id(visual, "fg-properties-icons-failed") && label(visual, "fg-properties-icons-failed") == said
        });
        assert_eq!(icon_of(&mut visual, &view), (None, 0));
    }
}

/// A signature, broken where `why` says so by one of Windows' codes.
fn signature(signer: &str, place: SignedIn, why: Option<i32>) -> Signature {
    let day = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_hours(24 * days);
    Signature {
        signer: signer.into(),
        issuer: "Some Authority".into(),
        version: 3,
        valid_from: day(19_000),
        valid_to: day(21_000),
        signed_at: None,
        holds: why.map_or(Ok(()), |code| Err(std::io::Error::from_raw_os_error(code))),
        place,
    }
}

/// Opens the page of the signatures of a file that has these.
fn signed(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    path: PathBuf,
    signatures: Vec<Signature>,
) -> VisualTestContext {
    let (mut visual, view) = about(cx, host, vec![path]);
    visual.update(|_, cx| view.update(cx, |view, cx| view.show_signatures(signatures, cx)));
    open(&mut visual, "signatures");
    visual
}

#[gpui_kit::test]
fn a_broken_signature_says_why(cx: &mut TestAppContext) {
    /// `TRUST_E_BAD_DIGEST`
    const CHANGED: i32 = 0x8009_6010_u32.cast_signed();
    let _guard = glint::lock();
    let folder = Folder::new();
    let two = vec![
        signature("Good Inc.", SignedIn::Catalog, None),
        signature("Bad Inc.", SignedIn::File(0), Some(CHANGED)),
    ];
    let mut visual = signed(cx, &Rc::default(), folder.file("a.exe", 1), two);
    assert_eq!(value(&mut visual, "signature-signer-1"), "Issued to: Bad Inc.");
    let why = label(&mut visual, ("fg-properties-signature-why", 1_usize));
    assert_eq!(why, std::io::Error::from_raw_os_error(CHANGED).to_string());
    assert!(!glint::has_id(&mut visual, ("fg-properties-signature-why", 0_usize)));
    assert!(glint::has_id(&mut visual, ("fg-properties-signature-catalog", 0_usize)));
    assert!(!glint::has_id(
        &mut visual,
        ("fg-properties-signature-catalog", 1_usize)
    ));
    let said = label(&mut visual, ("fg-properties-signature", 1_usize));
    assert_eq!(said, "Bad Inc., Not valid");
}

#[gpui_kit::test]
fn details_asks_for_the_certificate_that_was_pressed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.exe", 1);
    let host = Rc::new(FakeHost::default());
    let two = vec![
        signature("One", SignedIn::File(0), None),
        signature("Two", SignedIn::File(1), None),
    ];
    let mut visual = signed(cx, &host, path.clone(), two);
    glint::click(&mut visual, ("fg-properties-certificate", 1_usize));
    assert_eq!(*host.certificates.borrow(), [(path, SignedIn::File(1))]);
}

#[gpui_kit::test]
fn a_file_without_a_signature_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, _) = about(cx, &Rc::default(), vec![folder.file("a.exe", 1)]);
    open(&mut visual, "signatures");
    glint::settle(&mut visual, "it is checked", |visual| {
        label(visual, "fg-properties-signatures-message") == "No signature found"
    });
}

/// Opens the menu of the setting `key` and takes the choice `at` of it.
fn choose(visual: &mut VisualTestContext, key: &str, at: usize) {
    glint::click(visual, id_of("fg-properties-compatibility", key));
    for _ in 0..=at {
        glint::press(visual, "down");
    }
    glint::press(visual, "enter");
    frame(visual);
}

#[gpui_kit::test]
fn the_page_saves_what_was_chosen(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    *host.layers.borrow_mut() = ("~ WINXPSP3 RUNASADMIN IGNOREFREELIBRARY".into(), String::new());
    let program = folder.file("Old game.exe", 1);
    let (mut visual, view) = about(cx, &host, vec![program.clone()]);
    drop(view);
    // High enough for all of them at once.
    visual.simulate_resize(size(px(800.), px(1000.)));
    open(&mut visual, "compatibility");
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    assert_eq!(label(&mut visual, setting("mode")), "Compatibility mode: WINXPSP3");
    assert!(!glint::has_id(&mut visual, "fg-properties-compatibility-everyone"));
    assert!(greyed(&mut visual, "fg-properties-save"));
    // There and back is no change.
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    assert!(!greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    assert!(greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, setting("admin"));
    glint::click(&mut visual, setting("restart"));
    choose(&mut visual, "mode", 4);
    choose(&mut visual, "colors", 1);
    choose(&mut visual, "dpi-from", 2);
    choose(&mut visual, "dpi-by", 4);
    assert_eq!(label(&mut visual, setting("mode")), "Compatibility mode: Windows 7");
    assert_eq!(
        label(&mut visual, setting("dpi-by")),
        "Override high DPI scaling behavior: System (Enhanced)"
    );
    glint::click(&mut visual, "fg-properties-troubleshoot");
    assert_eq!(*host.troubled.borrow(), [program]);
    save(&mut visual);
    let text = "~ IGNOREFREELIBRARY WIN7RTM 256COLOR PERPROCESSSYSTEMDPIFORCEON GDIDPISCALING DPIUNAWARE \
                REGISTERAPPRESTART";
    assert_eq!(*host.layers.borrow(), (text.to_owned(), String::new()));
}

#[gpui_kit::test]
fn settings_for_all_users_are_told_of(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    host.layers.borrow_mut().1 = "~ WIN8RTM".into();
    let (mut visual, _view) = about(cx, &host, vec![folder.file("a.exe", 1)]);
    open(&mut visual, "compatibility");
    let said = label(&mut visual, "fg-properties-compatibility-everyone");
    assert_eq!(said, "There are settings for all users as well, which also apply.");
    // What is shown is the user's own all the same.
    let mode = id_of("fg-properties-compatibility", "mode");
    assert_eq!(label(&mut visual, mode), "Compatibility mode: None");
}

/// A program with something set for the user and for all, with the page that shows the latter.
fn for_all(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    folder: &Folder,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    *host.layers.borrow_mut() = ("~ WIN7RTM".into(), "~ WIN8RTM IGNOREFREELIBRARY".into());
    let (mut visual, view) = about(cx, host, vec![folder.file("a.exe", 1)]);
    open(&mut visual, "compatibility");
    choose(&mut visual, "whose", 1);
    (visual, view)
}

#[gpui_kit::test]
fn settings_for_all_users_are_changed_on_their_own(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, _view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    assert_eq!(
        label(&mut visual, setting("whose")),
        "Settings for: All users of this PC"
    );
    assert_eq!(label(&mut visual, setting("mode")), "Compatibility mode: Windows 8");
    assert!(label(&mut visual, "fg-properties-compatibility-everyone").contains("administrator"));
    // Looking at them is no change.
    assert!(greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    choose(&mut visual, "whose", 0);
    assert_eq!(label(&mut visual, setting("mode")), "Compatibility mode: Windows 7");
    assert_eq!(glint::by_id(&mut visual, setting("admin")).checked(), Some(false));
    assert!(!greyed(&mut visual, "fg-properties-save"));
    save(&mut visual);
    let all = "~ WIN8RTM IGNOREFREELIBRARY RUNASADMIN";
    assert_eq!(*host.layers.borrow(), ("~ WIN7RTM".to_owned(), all.to_owned()));
}

#[gpui_kit::test]
fn without_an_administrator_only_the_users_own_settings_are_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    // `ERROR_CANCELLED`: the user said no.
    *host.no_administrator.borrow_mut() = Some(1223);
    let (mut visual, _view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    choose(&mut visual, "whose", 0);
    glint::click(&mut visual, setting("restart"));
    frame(&mut visual);
    save(&mut visual);
    frame(&mut visual);
    let kept = (
        "~ WIN7RTM REGISTERAPPRESTART".to_owned(),
        "~ WIN8RTM IGNOREFREELIBRARY".to_owned(),
    );
    assert_eq!(*host.layers.borrow(), kept);
    let failed = label(&mut visual, ("fg-properties-failure", 0_usize));
    assert!(failed.contains("Compatibility for all users"), "{failed}");
    // The user's own are saved, and the others still to be.
    *host.no_administrator.borrow_mut() = None;
    host.layers.borrow_mut().0 = "nothing writes here again".into();
    assert!(!greyed(&mut visual, "fg-properties-save"));
    save(&mut visual);
    let all = "~ WIN8RTM IGNOREFREELIBRARY RUNASADMIN";
    let kept = ("nothing writes here again".to_owned(), all.to_owned());
    assert_eq!(*host.layers.borrow(), kept);
}

#[gpui_kit::test]
fn settings_for_all_users_that_cannot_be_read_are_not_offered(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    host.layers.borrow_mut().1 = "?".into();
    let (mut visual, _view) = about(cx, &host, vec![folder.file("a.exe", 1)]);
    open(&mut visual, "compatibility");
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    assert!(glint::has_id(&mut visual, setting("mode")));
    assert!(!glint::has_id(&mut visual, setting("whose")));
}

/// What protects the file is written last, and not at all where something else of it wasn't. This isn't of the file.
#[gpui_kit::test]
fn a_declined_prompt_holds_nothing_else_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    *host.no_administrator.borrow_mut() = Some(1223);
    let (mut visual, _view) = for_all(cx, &host, &folder);
    glint::click(&mut visual, id_of("fg-properties-compatibility", "admin"));
    frame(&mut visual);
    open(&mut visual, "general");
    glint::click(&mut visual, id_of("fg-properties-flag", "read-only"));
    frame(&mut visual);
    save(&mut visual);
    glint::settle(&mut visual, "the file is read-only", |_| {
        let about = fs::metadata(folder.path().join("a.exe")).expect("there");
        about.permissions().readonly()
    });
}

#[gpui_kit::test]
fn settings_for_all_users_that_others_changed_are_kept_and_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, _view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    host.layers.borrow_mut().1 = "~ 256COLOR".into();
    save(&mut visual);
    frame(&mut visual);
    assert_eq!(host.layers.borrow().1, "~ 256COLOR");
    let failed = label(&mut visual, ("fg-properties-failure", 0_usize));
    assert!(failed.contains("changed in the meantime"), "{failed}");
    // They are shown as they are now.
    glint::settle(&mut visual, "they are read again", |visual| {
        label(visual, setting("mode")) == "Compatibility mode: None"
    });
    assert_eq!(
        label(&mut visual, setting("colors")),
        "Reduced color mode: 8-bit (256) color"
    );
}

/// Windows keeps what is for all users by the path, and a rename leaves it there.
#[gpui_kit::test]
fn a_renamed_program_gets_what_was_changed_for_all_users(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = for_all(cx, &host, &folder);
    glint::click(&mut visual, id_of("fg-properties-compatibility", "admin"));
    frame(&mut visual);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.exe");
    save(&mut visual);
    // Without the word nobody knows, which the start as an administrator wouldn't take.
    assert_eq!(host.layers.borrow().1, "~ WIN8RTM RUNASADMIN");
    assert_eq!(*host.for_all.borrow(), Some(folder.path().join("b.exe")));
}

/// That is the same name to the registry.
#[gpui_kit::test]
fn a_program_with_other_capitals_keeps_what_all_users_have(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = for_all(cx, &host, &folder);
    glint::click(&mut visual, id_of("fg-properties-compatibility", "admin"));
    frame(&mut visual);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "A.exe");
    save(&mut visual);
    assert_eq!(host.layers.borrow().1, "~ WIN8RTM IGNOREFREELIBRARY RUNASADMIN");
}

#[gpui_kit::test]
fn what_was_replaced_for_all_users_is_gone_at_the_next_save(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, _view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    choose(&mut visual, "mode", 4);
    // The user's own can't be saved, so the window stays and the page isn't read again.
    host.no_registry.set(true);
    choose(&mut visual, "whose", 0);
    glint::click(&mut visual, setting("restart"));
    frame(&mut visual);
    save(&mut visual);
    frame(&mut visual);
    assert_eq!(host.layers.borrow().1, "~ IGNOREFREELIBRARY WIN7RTM");
    choose(&mut visual, "whose", 1);
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    save(&mut visual);
    assert_eq!(host.layers.borrow().1, "~ IGNOREFREELIBRARY WIN7RTM RUNASADMIN");
}

#[gpui_kit::test]
fn a_window_that_stays_reads_the_settings_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    choose(&mut visual, "whose", 0);
    glint::click(&mut visual, setting("restart"));
    frame(&mut visual);
    *host.refuses.borrow_mut() = Some("no".into());
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.exe");
    // Nobody changed those for all users here, so that others did is nothing to tell.
    host.layers.borrow_mut().1 = "~ 256COLOR".into();
    save(&mut visual);
    frame(&mut visual);
    open(&mut visual, "compatibility");
    choose(&mut visual, "whose", 1);
    assert_eq!(
        label(&mut visual, setting("colors")),
        "Reduced color mode: 8-bit (256) color"
    );
}

#[gpui_kit::test]
fn after_a_rename_nothing_is_shown_for_all_users(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    // `ERROR_ACCESS_DENIED`, for the window to stay.
    *host.no_administrator.borrow_mut() = Some(5);
    let (mut visual, view) = for_all(cx, &host, &folder);
    let setting = |key: &str| id_of("fg-properties-compatibility", key);
    glint::click(&mut visual, setting("admin"));
    frame(&mut visual);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.exe");
    save(&mut visual);
    frame(&mut visual);
    open(&mut visual, "compatibility");
    // What couldn't be saved stays to be saved.
    assert_eq!(glint::by_id(&mut visual, setting("admin")).checked(), Some(true));
    assert!(!greyed(&mut visual, "fg-properties-save"));
    glint::click(&mut visual, setting("admin"));
    choose(&mut visual, "mode", 0);
    assert!(
        greyed(&mut visual, "fg-properties-save"),
        "nothing is set for the new name"
    );
}

/// A library in `folder` that shows `folders`.
fn library_of(folder: &Folder, folders: &[&Path]) -> PathBuf {
    let path = folder.path().join("Work.library-ms");
    let [first, others @ ..] = folders else {
        panic!("a library with a folder");
    };
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <libraryDescription xmlns=\"http://schemas.microsoft.com/windows/2009/library\">\
         <searchConnectorDescriptionList><searchConnectorDescription>\
         <isDefaultSaveLocation>true</isDefaultSaveLocation><isSupported>true</isSupported>\
         <simpleLocation><url>{}</url></simpleLocation>\
         </searchConnectorDescription></searchConnectorDescriptionList></libraryDescription>",
        first.display()
    );
    fs::write(&path, text).expect("written");
    // The others as Windows notes them, which finds a folder's name even when it is gone.
    let before = fg_properties::library(&path).expect("read");
    let mut after = before.clone();
    after.folders.extend(others.iter().map(|one| one.to_path_buf()));
    fg_properties::write_library(&path, &before, &after).expect("written");
    path
}

#[gpui_kit::test]
fn the_default_folder_cannot_be_removed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (one, two) = (folder.path().join("one"), folder.path().join("two"));
    for place in [&one, &two] {
        fs::create_dir_all(place).expect("made");
    }
    let path = library_of(&folder, &[&one]);
    let host = Rc::new(FakeHost::default());
    let (mut visual, _view) = about(cx, &host, vec![path.clone()]);
    open(&mut visual, "library");
    let row = |at: usize| ElementId::from(("fg-properties-library-folder", at));
    let (default, remove) = ("fg-properties-library-default", "fg-properties-library-remove");
    assert!(label(&mut visual, row(0)).ends_with(", Default"));
    assert!(greyed(&mut visual, default) && greyed(&mut visual, remove));
    glint::click(&mut visual, row(0));
    frame(&mut visual);
    assert!(greyed(&mut visual, default) && greyed(&mut visual, remove));
    // One that is there already is only chosen.
    *host.folder.borrow_mut() = Some(one);
    glint::click(&mut visual, "fg-properties-library-add");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, row(1)));
    assert!(greyed(&mut visual, "fg-properties-save"));
    // Another one is added, becomes the default, and then the first may go.
    *host.folder.borrow_mut() = Some(two.clone());
    glint::click(&mut visual, "fg-properties-library-add");
    frame(&mut visual);
    assert!(!greyed(&mut visual, default) && !greyed(&mut visual, remove));
    glint::click(&mut visual, default);
    frame(&mut visual);
    assert!(label(&mut visual, row(1)).ends_with(", Default"));
    assert!(greyed(&mut visual, remove));
    glint::click(&mut visual, row(0));
    frame(&mut visual);
    glint::press(&mut visual, "delete");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, row(1)));
    assert!(is_focused(&mut visual, row(0)));
    save(&mut visual);
    let shows = fg_properties::library(&path).expect("read");
    assert_eq!((shows.folders, shows.default), (vec![two.clone()], Some(two)));
}

#[gpui_kit::test]
fn the_general_page_counts_all_folders(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (one, two) = (folder.path().join("one"), folder.path().join("two"));
    for place in [&one, &two] {
        fs::create_dir_all(place).expect("made");
    }
    fs::write(one.join("a.txt"), [0; 1000]).expect("written");
    fs::write(two.join("b.txt"), [0; 24]).expect("written");
    let gone = folder.path().join("gone");
    fs::create_dir_all(&gone).expect("made");
    let path = library_of(&folder, &[&one, &two, &gone]);
    fs::remove_dir(&gone).expect("removed");
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = about(cx, &host, vec![path]);
    glint::settle(&mut visual, "it is counted", |visual| {
        !glint::has_id(visual, "fg-properties-counting")
    });
    assert_eq!(value(&mut visual, "locations"), "Locations: 3 locations");
    assert_eq!(value(&mut visual, "contents"), "Contents: 2 files, 2 folders");
    assert_eq!(label(&mut visual, "fg-properties-unread"), "1 folder couldn't be read");
    assert!(value(&mut visual, "size").starts_with("Size: 1.0 KB"));
    // What makes it a library isn't shown, and stays when it is renamed.
    let name = view.read_with(&visual, PropertiesWindow::name_input);
    assert_eq!(name.read_with(&visual, |name, _| name.value()), "Work");
    visual.update(|window, cx| name.update(cx, |name, cx| name.set_value("Play", window, cx)));
    frame(&mut visual);
    save(&mut visual);
    assert_eq!(
        host.renames.borrow().last().map(|(_, to)| to.clone()),
        Some("Play.library-ms".into())
    );
}

fn is_focused(visual: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    frame(visual);
    glint::by_id(visual, id).focused() == Some(true)
}

#[gpui_kit::test]
fn the_folder_with_the_keyboard_is_the_chosen_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let places = ["one", "two", "three"].map(|name| folder.path().join(name));
    for place in &places {
        fs::create_dir_all(place).expect("made");
    }
    let path = library_of(&folder, &places.each_ref().map(PathBuf::as_path));
    let (mut visual, _view) = about(cx, &Rc::default(), vec![path]);
    open(&mut visual, "library");
    let row = |at: usize| ElementId::from(("fg-properties-library-folder", at));
    visual.update(Window::focus_next);
    let reached = (0..60).any(|_| {
        glint::press(&mut visual, "tab");
        assert!(!is_focused(&mut visual, row(1)) && !is_focused(&mut visual, row(2)));
        is_focused(&mut visual, row(0))
    });
    assert!(reached, "Tab never comes to it");
    // The first is the default one, which stays.
    glint::press(&mut visual, "delete");
    assert!(glint::has_id(&mut visual, row(2)));
    glint::press(&mut visual, "down");
    glint::press(&mut visual, "down");
    assert!(is_focused(&mut visual, row(2)));
    let last = label(&mut visual, row(2));
    glint::press(&mut visual, "up");
    glint::press(&mut visual, "delete");
    frame(&mut visual);
    assert_eq!(label(&mut visual, row(1)), last);
    assert!(!glint::has_id(&mut visual, row(2)));
}

/// Nothing is chosen yet when Tab comes to the list.
#[gpui_kit::test]
fn delete_takes_the_folder_that_tab_came_to(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let places = ["one", "two"].map(|name| folder.path().join(name));
    for place in &places {
        fs::create_dir_all(place).expect("made");
    }
    let path = library_of(&folder, &places.each_ref().map(PathBuf::as_path));
    let before = fg_properties::library(&path).expect("read");
    let mut after = before.clone();
    after.default = Some(places[1].clone());
    fg_properties::write_library(&path, &before, &after).expect("written");
    let (mut visual, _view) = about(cx, &Rc::default(), vec![path]);
    open(&mut visual, "library");
    let row = |at: usize| ElementId::from(("fg-properties-library-folder", at));
    visual.update(Window::focus_next);
    assert!((0..60).any(|_| {
        glint::press(&mut visual, "tab");
        is_focused(&mut visual, row(0))
    }));
    glint::press(&mut visual, "delete");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, row(1)));
}

#[gpui_kit::test]
fn a_stream_is_opened_and_deleted_only_when_that_is_meant(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost::default());
    let file = folder.file("a.txt", 1);
    let stream = format!("{}:notes", file.display());
    fs::write(&stream, "xyz").unwrap();
    let (mut visual, _) = about(cx, &host, vec![file.clone()]);
    open(&mut visual, "streams");
    assert_eq!(label(&mut visual, ("fg-properties-stream", 0_usize)), "notes, 3 bytes");
    glint::click(&mut visual, ("fg-properties-stream-open", 0_usize));
    assert_eq!(host.streams.take(), [(file.clone(), "notes".into())]);
    glint::click(&mut visual, ("fg-properties-stream-delete", 0_usize));
    frame(&mut visual);
    assert!(fs::exists(&stream).unwrap(), "it asks first");
    glint::click(&mut visual, "confirm-ok");
    glint::settle(&mut visual, "it is gone", |visual| {
        glint::has_id(visual, "fg-properties-streams-none")
    });
    assert!(!fs::exists(&stream).unwrap() && file.exists());
    assert_eq!(host.changed.take(), [file]);
}
