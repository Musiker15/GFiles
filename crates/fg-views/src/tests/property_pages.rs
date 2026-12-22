//! The pages of the properties window after the first: checksums and shortcuts.

use super::properties::{FakeHost, Folder, about, label, page, save, value};
use crate::properties::PropertiesWindow;
use crate::sidebar::id_of;
use crate::testing::{frame, greyed};
use glint_explorer::platform::pickers::fake::{answer_with, asked};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use glint_win::shell::Shortcut;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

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

fn open(visual: &mut VisualTestContext, key: &str) {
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
