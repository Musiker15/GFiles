//! The page of the rights: who has which, how they are changed, and when they are written.

use super::properties::{FakeHost, Folder, about, label, save, settle_windows, type_name};
use super::property_pages::{details, one, open, picture, title, type_title};
use crate::properties::{Basic, Doubts, Edited, PropertiesWindow, access_name, doubts};
use crate::sidebar::id_of;
use crate::testing::{frame, greyed};
use fg_properties::{Entry, Reach, Rights, Sid, Verdict, holds, mask, rights, write_entries, write_rights};
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Built-in groups that no file in a temporary folder has an entry for.
const GUESTS: &str = "S-1-5-32-546";
const USERS: &str = "S-1-5-32-545";

fn sid(text: &str) -> Sid {
    Sid::parse(text).expect("it is one")
}

fn me() -> Sid {
    sid(&glint_win::security::user_sid().expect("known"))
}

fn box_of(right: &str, column: &str) -> ElementId {
    id_of("fg-properties-right", &format!("{right}-{column}"))
}

fn is_on(visual: &mut VisualTestContext, right: &str, column: &str) -> bool {
    glint::by_id(visual, box_of(right, column)).checked() == Some(true)
}

fn edited(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> Option<Edited> {
    visual.update(|_, cx| view.read(cx).rights(cx))
}

fn settle_rights(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) {
    glint::settle(visual, "the rights are read", |visual| edited(visual, view).is_some());
    frame(visual);
}

/// The page of the rights of the item at `path`, once they are read. An account that is picked is the group of guests.
fn security(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    path: PathBuf,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    *host.picks.borrow_mut() = Some(sid(GUESTS));
    let (mut visual, view) = about(cx, host, vec![path]);
    open(&mut visual, "security");
    settle_rights(&mut visual, &view);
    (visual, view)
}

fn add(visual: &mut VisualTestContext) {
    glint::click(visual, "fg-properties-security-add");
    visual.run_until_parked();
    frame(visual);
}

/// The entries `path` has for `who`.
fn entries_of(path: &Path, who: &Sid) -> Vec<Entry> {
    let all = rights(path).expect("read").entries.expect("there is a list");
    all.into_iter().filter(|entry| entry.who == *who).collect()
}

/// An entry that is the item's own and for nothing below it.
fn entry(who: Sid, verdict: Verdict, mask: u32) -> Entry {
    Entry {
        who,
        verdict,
        mask,
        reach: Reach::default(),
        inherited: false,
        raw: None,
    }
}

/// Denies this user to write.
fn deny_writing(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) {
    visual.update(|_, cx| {
        let denied = entry(me(), Verdict::Deny, mask::WRITE);
        view.update(cx, |view, cx| {
            view.edit_rights(cx, |edited| edited.entries.insert(0, denied));
        });
    });
    frame(visual);
}

#[gpui_kit::test]
fn the_page_lists_who_has_rights(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, view) = security(cx, &Rc::default(), path.clone());
    let known = rights(&path).expect("read").entries.expect("there is a list");
    let at = known.iter().position(|entry| entry.who == me()).expect("it is listed");
    let last = known.len() - 1;
    assert!(glint::has_id(&mut visual, ("fg-properties-security-entry", last)));
    assert!(!glint::has_id(&mut visual, ("fg-properties-security-entry", last + 1)));
    let name = std::env::var("USERNAME").expect("set");
    glint::settle(&mut visual, "the names are known", |visual| {
        edited(visual, &view).is_some_and(|edited| edited.accounts.contains_key(&me()))
    });
    frame(&mut visual);
    let said = label(&mut visual, ("fg-properties-security-entry", at));
    assert!(said.starts_with(&name) && said.ends_with("Inherited"), "{said}");
    glint::click(&mut visual, ("fg-properties-security-entry", at));
    frame(&mut visual);
    let title = label(&mut visual, "fg-properties-security-title");
    assert_eq!(title, format!("Permissions for {name}"));
    assert!(is_on(&mut visual, "full", "allow") && is_on(&mut visual, "write", "allow"));
    assert!(!is_on(&mut visual, "full", "deny"));
    assert!(!glint::has_id(&mut visual, box_of("list", "allow")), "a file has none");
}

#[gpui_kit::test]
fn inherited_entries_cannot_be_changed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = security(cx, &Rc::default(), folder.file("a.txt", 1));
    let before = edited(&mut visual, &view).expect("read").entries;
    assert!(before.iter().all(|entry| entry.inherited), "{before:?}");
    assert!(greyed(&mut visual, box_of("full", "allow")));
    assert!(greyed(&mut visual, "fg-properties-security-remove"));
    assert!(!greyed(&mut visual, "fg-properties-security-add"));
    // Neither by the keyboard, nor by what the page calls itself.
    glint::click(&mut visual, ("fg-properties-security-entry", 0_usize));
    glint::press(&mut visual, "delete");
    visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.edit_rights(cx, |edited| edited.press(0, Basic::Read, false));
        });
    });
    assert_eq!(edited(&mut visual, &view).expect("read").entries, before);
}

#[gpui_kit::test]
fn a_box_of_the_other_column_is_off(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = security(cx, &Rc::default(), folder.file("a.txt", 1));
    add(&mut visual);
    for right in ["full", "modify", "read-execute", "read", "write"] {
        assert!(!greyed(&mut visual, box_of(right, "allow")), "{right}");
        assert!(greyed(&mut visual, box_of(right, "deny")), "{right}");
    }
    deny_writing(&mut visual, &view);
    glint::click(&mut visual, ("fg-properties-security-entry", 0_usize));
    frame(&mut visual);
    assert!(is_on(&mut visual, "write", "deny") && !is_on(&mut visual, "write", "allow"));
    assert!(greyed(&mut visual, box_of("write", "allow")));
    assert!(!greyed(&mut visual, box_of("write", "deny")));
}

#[gpui_kit::test]
fn a_picked_account_may_read_and_run(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, view) = security(cx, &Rc::default(), path.clone());
    assert!(greyed(&mut visual, "fg-properties-save"));
    add(&mut visual);
    assert_eq!(edited(&mut visual, &view).expect("read").chosen, Some(0));
    let on = |visual: &mut VisualTestContext, right| is_on(visual, right, "allow");
    assert!(on(&mut visual, "read-execute") && on(&mut visual, "read"));
    assert!(!on(&mut visual, "write") && !on(&mut visual, "modify"));
    glint::click(&mut visual, box_of("write", "allow"));
    frame(&mut visual);
    save(&mut visual);
    settle_windows(cx, 0);
    let wanted = mask::READ_EXECUTE | mask::WRITE;
    assert_eq!(
        entries_of(&path, &sid(GUESTS)),
        [entry(sid(GUESTS), Verdict::Allow, wanted)]
    );
}

#[gpui_kit::test]
fn the_same_account_twice_chooses_its_entry(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = security(cx, &Rc::default(), folder.file("a.txt", 1));
    add(&mut visual);
    let count = edited(&mut visual, &view).expect("read").entries.len();
    glint::click(&mut visual, ("fg-properties-security-entry", 1_usize));
    assert_eq!(edited(&mut visual, &view).expect("read").chosen, Some(1));
    add(&mut visual);
    let now = edited(&mut visual, &view).expect("read");
    assert_eq!((now.chosen, now.entries.len()), (Some(0), count));
    glint::click(&mut visual, "fg-properties-security-remove");
    frame(&mut visual);
    assert_eq!(edited(&mut visual, &view).expect("read").entries.len(), count - 1);
    assert!(greyed(&mut visual, "fg-properties-save"), "all is as it was");
}

#[gpui_kit::test]
fn leaving_without_saving_writes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let (mut visual, view) = security(cx, &Rc::default(), path.clone());
    add(&mut visual);
    deny_writing(&mut visual, &view);
    drop(view);
    glint::click(&mut visual, "fg-properties-cancel");
    settle_windows(cx, 0);
    assert_eq!(rights(&path).expect("read"), before);
}

/// Waits until all is saved and the window is gone, and tries again where the window offers to: another program, such as
/// a virus scanner, may hold a picture for a moment that has just got a new name.
fn settle_saved(cx: &TestAppContext, visual: &mut VisualTestContext, view: &WeakEntity<PropertiesWindow>) {
    let from = std::time::Instant::now();
    let mut again = 0;
    while !cx.windows().is_empty() {
        if from.elapsed().as_secs() >= 20 {
            let state = visual.update(|_, cx| view.read_with(cx, PropertiesWindow::how_it_goes));
            panic!("it isn't saved, tried again {again} times: {state:?}");
        }
        if glint::has_id(visual, "fg-properties-retry") {
            glint::click(visual, "fg-properties-retry");
            again += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        cx.run_until_parked();
    }
}

/// Who takes the right to write from themselves can't write the rest any more.
#[gpui_kit::test]
fn rights_are_saved_after_everything_else(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let (mut visual, view) = details(cx, &Rc::default(), vec![path]);
    type_title(&mut visual, &view, "New");
    open(&mut visual, "security");
    settle_rights(&mut visual, &view);
    deny_writing(&mut visual, &view);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.jpg");
    let weak = view.downgrade();
    drop(view);
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-sure");
    settle_saved(cx, &mut visual, &weak);
    let path = folder.path().join("b.jpg");
    assert_eq!(title(&path), one("New"));
    let denied = entries_of(&path, &me());
    assert!(denied.iter().any(|entry| entry.verdict == Verdict::Deny), "{denied:?}");
    assert!(std::fs::write(&path, "x").is_err());
}

/// Windows may write the list anew while another page is saved. That is this window's own doing, and nobody else's.
#[gpui_kit::test]
fn rights_are_saved_though_the_other_pages_touched_them(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let host = Rc::new(FakeHost {
        renamed: Some(|path| {
            let before = rights(path).expect("read");
            let same = before.entries.clone().expect("there is a list");
            write_entries(path, &before, &same).expect("written");
        }),
        ..FakeHost::default()
    });
    let (mut visual, view) = security(cx, &host, path);
    deny_writing(&mut visual, &view);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.txt");
    let weak = view.downgrade();
    drop(view);
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-sure");
    settle_saved(cx, &mut visual, &weak);
    let path = folder.path().join("b.txt");
    assert!(
        entries_of(&path, &me())
            .iter()
            .any(|entry| entry.verdict == Verdict::Deny)
    );
}

/// Another program gave someone rights while the name was being saved. They are neither lost nor passed over.
#[gpui_kit::test]
fn rights_that_others_change_during_the_save_are_kept_and_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let host = Rc::new(FakeHost {
        renamed: Some(|path| {
            let before = rights(path).expect("read");
            let mut other = before.entries.clone().expect("there is a list");
            other.insert(0, entry(sid(USERS), Verdict::Allow, mask::READ));
            write_entries(path, &before, &other).expect("written");
        }),
        ..FakeHost::default()
    });
    let (mut visual, view) = security(cx, &host, folder.file("a.txt", 1));
    deny_writing(&mut visual, &view);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.txt");
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-sure");
    let from = std::time::Instant::now();
    while !glint::has_id(&mut visual, ("fg-properties-failure", 0_usize)) {
        assert!(from.elapsed().as_secs() < 20, "it says so");
        std::thread::sleep(std::time::Duration::from_millis(5));
        frame(&mut visual);
    }
    let said = label(&mut visual, ("fg-properties-failure", 0_usize));
    assert!(said.starts_with("Permissions: The permissions have changed"), "{said}");
    assert_eq!(entries_of(&folder.path().join("b.txt"), &sid(USERS)).len(), 1);
    drop(view);
}

#[gpui_kit::test]
fn a_denial_is_asked_about_first(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let host = Rc::new(FakeHost::default());
    let (mut visual, view) = security(cx, &host, path.clone());
    deny_writing(&mut visual, &view);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.txt");
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-not-yet");
    visual.run_until_parked();
    assert_eq!(*host.renames.borrow(), [], "no page is saved");
    assert_eq!(rights(&path).expect("read"), before);
    assert!(!greyed(&mut visual, "fg-properties-save"));
}

/// Another program changed them while the window was open.
#[gpui_kit::test]
fn rights_changed_meanwhile_are_shown_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, view) = security(cx, &Rc::default(), path.clone());
    add(&mut visual);
    let before = rights(&path).expect("read");
    let users = entry(sid(USERS), Verdict::Allow, mask::READ);
    let mut other = before.entries.clone().expect("there is a list");
    other.insert(0, users.clone());
    write_entries(&path, &before, &other).expect("written");
    save(&mut visual);
    let failure = ("fg-properties-failure", 0_usize);
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, failure));
    let said = label(&mut visual, failure);
    assert!(said.contains("have changed in the meantime"), "{said}");
    settle_rights(&mut visual, &view);
    let shown = edited(&mut visual, &view).expect("read").entries;
    assert_eq!(shown[0], users);
    assert!(shown.iter().all(|entry| entry.who != sid(GUESTS)));
    assert_eq!(entries_of(&path, &sid(GUESTS)), []);
}

/// The first entry of a list that isn't there would take everything from everyone else.
#[test]
fn an_item_without_a_list_gets_none() {
    let mut rights = Rights::default();
    rights.may_change = true;
    let mut edited = Edited::new(rights);
    edited.add(sid(GUESTS), false);
    assert_eq!(edited.entries, []);
    assert!(!edited.is_changed());
}

#[test]
fn the_contents_of_a_folder_are_listed_without_running_its_files() {
    let mut rights = Rights::default();
    rights.may_change = true;
    rights.entries = Some(Vec::new());
    let mut edited = Edited::new(rights);
    edited.add(sid(GUESTS), true);
    let on = |edited: &Edited| -> Vec<Basic> {
        let all = [Basic::ReadExecute, Basic::List, Basic::Read];
        all.into_iter()
            .filter(|basic| basic.is_in(&edited.entries[0]))
            .collect()
    };
    assert_eq!(on(&edited), [Basic::ReadExecute, Basic::List, Basic::Read]);
    // One goes with the other, and what is needed for both.
    edited.press(0, Basic::List, false);
    assert_eq!(on(&edited), [Basic::Read]);
    edited.press(0, Basic::Read, false);
    edited.press(0, Basic::List, true);
    assert_eq!(on(&edited), [Basic::List, Basic::Read]);
    assert_eq!(
        (edited.entries[0].reach.folders, edited.entries[0].reach.files),
        (true, false)
    );
    edited.press(0, Basic::ReadExecute, true);
    assert_eq!(on(&edited), [Basic::ReadExecute, Basic::List, Basic::Read]);
    assert!(holds(edited.entries[0].mask, mask::READ_EXECUTE));
}

#[test]
fn only_more_denied_is_a_reason_to_ask() {
    let mut rights = Rights::default();
    rights.may_change = true;
    rights.entries = Some(vec![entry(sid(GUESTS), Verdict::Deny, mask::READ_EXECUTE)]);
    let mut edited = Edited::new(rights);
    assert!(!edited.denies_more());
    edited.press(0, Basic::ReadExecute, false);
    assert!(edited.is_changed() && !edited.denies_more(), "less is denied");
    edited.press(0, Basic::Write, true);
    assert!(edited.denies_more());
    edited.press(0, Basic::Write, false);
    edited.entries[0].reach.files = true;
    assert!(edited.denies_more(), "for more than before");
}

#[test]
fn every_doubt_is_in_one_question() {
    let _guard = glint::lock();
    assert_eq!(doubts(Doubts::default()), None);
    let all = doubts(Doubts {
        denied: true,
        emptied: true,
        relies: true,
        let_in: true,
        hardened: true,
        drive: true,
        windows: true,
        sorted: true,
    });
    let all = all.expect("asked").to_string();
    for word in [
        "deny",
        "Nobody",
        "alone",
        "added",
        "denied in a folder",
        "drive",
        "Windows",
        "order",
    ] {
        assert!(all.contains(word), "{all}");
        assert_eq!(all.matches("Do you want").count(), 1);
    }
    let one = Doubts {
        denied: true,
        ..Doubts::default()
    };
    assert!(!doubts(one).expect("asked").contains("drive"));
}

fn down(visual: &mut VisualTestContext) {
    glint::click(visual, "fg-properties-advanced");
    frame(visual);
}

fn is_down(visual: &mut VisualTestContext) -> bool {
    glint::has_id(visual, "fg-properties-owner")
}

/// The page below that of the rights of the item at `path`, with an own entry that is chosen.
fn advanced(
    cx: &mut TestAppContext,
    host: &Rc<FakeHost>,
    path: PathBuf,
) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = security(cx, host, path);
    add(&mut visual);
    down(&mut visual);
    (visual, view)
}

fn first(visual: &mut VisualTestContext, view: &Entity<PropertiesWindow>) -> Entry {
    edited(visual, view).expect("read").entries.remove(0)
}

/// Opens the menu of `id` and takes the item `at` of it.
fn take(visual: &mut VisualTestContext, id: &'static str, at: usize) {
    glint::click(visual, (id, 0_usize));
    for _ in 0..=at {
        glint::press(visual, "down");
    }
    glint::press(visual, "enter");
    frame(visual);
}

#[gpui_kit::test]
fn back_returns_to_the_page_above_and_keeps_changes(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = advanced(cx, &Rc::default(), folder.file("a.txt", 1));
    assert!(is_down(&mut visual));
    let changed = edited(&mut visual, &view).expect("read").entries;
    glint::click(&mut visual, "fg-properties-back");
    frame(&mut visual);
    assert!(!is_down(&mut visual) && !glint::has_id(&mut visual, "fg-properties-back"));
    assert_eq!(edited(&mut visual, &view).expect("read").entries, changed);
    assert!(!greyed(&mut visual, "fg-properties-save"));
    // The page stays as it was left while others are looked at.
    down(&mut visual);
    open(&mut visual, "general");
    assert!(!glint::has_id(&mut visual, "fg-properties-back"));
    open(&mut visual, "security");
    assert!(is_down(&mut visual) && glint::has_id(&mut visual, "fg-properties-back"));
}

#[gpui_kit::test]
fn alt_left_goes_back_and_does_nothing_on_a_page_of_its_own(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, _view) = advanced(cx, &Rc::default(), folder.file("a.txt", 1));
    glint::press(&mut visual, "alt-left");
    frame(&mut visual);
    assert!(!is_down(&mut visual));
    glint::press(&mut visual, "alt-left");
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, "fg-properties-security-entries"));
    down(&mut visual);
    glint::press(&mut visual, "backspace");
    frame(&mut visual);
    assert!(!is_down(&mut visual));
    down(&mut visual);
    visual.update(|window, cx| {
        let middle = window.viewport_size().center();
        window.pointer_up(middle, MouseButton::Navigate(NavigationDirection::Back), cx);
    });
    frame(&mut visual);
    assert!(!is_down(&mut visual));
    assert_eq!(cx.windows().len(), 1, "none of them closes the window");
}

#[gpui_kit::test]
fn an_entry_turns_into_a_denial(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (mut visual, view) = advanced(cx, &Rc::default(), path.clone());
    take(&mut visual, "fg-properties-type", 1);
    assert_eq!(first(&mut visual, &view).verdict, Verdict::Deny);
    let said = label(&mut visual, ("fg-properties-type", 0_usize));
    assert_eq!(said, "Type: Deny");
    drop(view);
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-sure");
    settle_windows(cx, 0);
    let written = entries_of(&path, &sid(GUESTS));
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].verdict, Verdict::Deny);
    assert!(holds(written[0].mask, mask::READ_EXECUTE));
}

#[gpui_kit::test]
fn applies_to_has_seven_choices_on_a_folder_and_none_on_a_file(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let below = folder.path().join("below");
    std::fs::create_dir(&below).expect("made");
    let (mut visual, view) = advanced(cx, &Rc::default(), below);
    let wanted = [
        ((false, false, false), "Only this folder"),
        ((true, true, false), "This folder, subfolders and files"),
        ((true, false, false), "This folder and subfolders"),
        ((false, true, false), "This folder and files"),
        ((true, true, true), "Only subfolders and files"),
        ((true, false, true), "Only subfolders"),
        ((false, true, true), "Only files"),
    ];
    for (at, (bits, name)) in wanted.into_iter().enumerate() {
        take(&mut visual, "fg-properties-reach", at);
        let reach = first(&mut visual, &view).reach;
        assert_eq!((reach.folders, reach.files, reach.only_below), bits, "{name}");
        let said = label(&mut visual, ("fg-properties-reach", 0_usize));
        assert_eq!(said, format!("Applies to: {name}"));
    }
    let (mut visual, _view) = advanced(cx, &Rc::default(), folder.file("a.txt", 1));
    assert!(!glint::has_id(&mut visual, ("fg-properties-reach", 0_usize)));
}

/// What ends at the first folder below goes on doing so.
#[test]
fn a_new_reach_keeps_that_it_ends_after_one_level() {
    let mut rights = Rights::default();
    rights.may_change = true;
    let mut own = entry(sid(GUESTS), Verdict::Allow, mask::READ);
    own.reach.one_level = true;
    rights.entries = Some(vec![own]);
    let mut edited = Edited::new(rights);
    edited.reach(
        0,
        Reach {
            files: true,
            ..Reach::default()
        },
    );
    let reach = edited.entries[0].reach;
    assert!(reach.files && reach.one_level);
}

#[gpui_kit::test]
fn single_rights_are_shown_when_asked_for(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = advanced(cx, &Rc::default(), folder.file("a.txt", 1));
    let single = |key: &str| id_of("fg-properties-single", key);
    glint::click(&mut visual, ("fg-properties-access", 0_usize));
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, id_of("fg-properties-basic", "read")));
    assert!(!glint::has_id(&mut visual, single("read-data")));
    glint::click(&mut visual, "fg-properties-single-rights");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, id_of("fg-properties-basic", "read")));
    assert!(glint::has_id(&mut visual, single("read-data")));
    assert!(!glint::has_id(&mut visual, single("traverse")), "that is for folders");
    glint::click(&mut visual, single("delete"));
    glint::click(&mut visual, single("execute"));
    frame(&mut visual);
    let mask = first(&mut visual, &view).mask;
    assert_eq!(mask, mask::READ | 0x1_0000);
    // Escape closes the boxes, not the window.
    glint::press(&mut visual, "escape");
    frame(&mut visual);
    assert!(!glint::has_id(&mut visual, single("delete")));
    assert!(is_down(&mut visual));
}

#[test]
fn the_highest_right_names_the_entry() {
    let _guard = glint::lock();
    let named = |mask, folder| access_name(&entry(sid(GUESTS), Verdict::Allow, mask), folder).to_string();
    assert_eq!(named(mask::FULL, false), "Full control");
    assert_eq!(named(mask::MODIFY, false), "Modify");
    assert_eq!(named(mask::READ_EXECUTE | mask::WRITE, false), "Read and execute");
    assert_eq!(named(mask::WRITE | 0x1_0000, false), "Write");
    assert_eq!(named(0x1_0000, false), "Special");
    let mut below = entry(sid(GUESTS), Verdict::Allow, mask::READ_EXECUTE);
    below.reach.folders = true;
    assert_eq!(access_name(&below, true), "List folder contents");
}

#[gpui_kit::test]
fn a_new_owner_is_read_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let (told, waits) = async_channel::bounded(1);
    let host = Rc::new(FakeHost::default());
    *host.owning.borrow_mut() = Some(waits);
    let (mut visual, view) = advanced(cx, &host, path.clone());
    let changed = edited(&mut visual, &view).expect("read").entries;
    glint::click(&mut visual, "fg-properties-owner-change");
    frame(&mut visual);
    assert_eq!(*host.owners.borrow(), [sid(GUESTS)]);
    let owner = |visual: &mut VisualTestContext| label(visual, "fg-properties-owner");
    assert_eq!(owner(&mut visual), "Owner: Changing the owner…");
    assert!(greyed(&mut visual, "fg-properties-owner-change"));
    // Nobody else has changed the list: what was changed here stays.
    told.try_send(0).expect("sent");
    glint::settle(&mut visual, "it is read", |visual| {
        !label(visual, "fg-properties-owner").contains('…')
    });
    visual.run_until_parked();
    assert_eq!(edited(&mut visual, &view).expect("read").entries, changed);
    // Now somebody has.
    let before = rights(&path).expect("read");
    let users = entry(sid(USERS), Verdict::Allow, mask::READ);
    let mut other = before.entries.clone().expect("there is a list");
    other.insert(0, users.clone());
    write_entries(&path, &before, &other).expect("written");
    told.try_send(0).expect("sent");
    glint::click(&mut visual, "fg-properties-owner-change");
    let trouble = "fg-properties-security-trouble";
    glint::settle(&mut visual, "it is told", |visual| glint::has_id(visual, trouble));
    assert!(label(&mut visual, trouble).contains("is gone"));
    assert_eq!(first(&mut visual, &view), users);
}

#[gpui_kit::test]
fn a_declined_prompt_says_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (told, waits) = async_channel::bounded(1);
    let host = Rc::new(FakeHost::default());
    *host.owning.borrow_mut() = Some(waits);
    let (mut visual, _view) = advanced(cx, &host, folder.file("a.txt", 1));
    let trouble = "fg-properties-security-trouble";
    for (code, says) in [(1223, false), (5, true)] {
        told.try_send(code).expect("sent");
        glint::click(&mut visual, "fg-properties-owner-change");
        visual.run_until_parked();
        frame(&mut visual);
        assert!(!greyed(&mut visual, "fg-properties-owner-change"));
        assert_eq!(glint::has_id(&mut visual, trouble), says, "{code}");
    }
}

/// Who closes the window while Windows asks for an administrator has it closed after the answer.
#[gpui_kit::test]
fn the_window_waits_for_the_new_owner(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (told, waits) = async_channel::bounded(1);
    let host = Rc::new(FakeHost::default());
    *host.owning.borrow_mut() = Some(waits);
    let (mut visual, view) = advanced(cx, &host, folder.file("a.txt", 1));
    drop(view);
    glint::click(&mut visual, "fg-properties-owner-change");
    glint::click(&mut visual, "fg-properties-cancel");
    assert_eq!(cx.windows().len(), 1);
    told.try_send(0).expect("sent");
    settle_windows(cx, 0);
}

/// With the main window gone nobody is there to be told, and the app is to end.
#[gpui_kit::test]
fn a_window_left_alone_goes_after_the_answer(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for code in [0, 5] {
        let folder = Folder::new();
        let (told, waits) = async_channel::bounded(1);
        let host = Rc::new(FakeHost::default());
        *host.owning.borrow_mut() = Some(waits);
        let (mut visual, view) = advanced(cx, &host, folder.file("a.txt", 1));
        glint::click(&mut visual, "fg-properties-owner-change");
        visual.update(|window, cx| view.update(cx, |view, cx| view.go(window, cx)));
        drop(view);
        assert_eq!(cx.windows().len(), 1);
        told.try_send(code).expect("sent");
        settle_windows(cx, 0);
    }
}

/// Closed before Windows answered, the window stays if the answer is no good: nobody would hear of it.
#[gpui_kit::test]
fn a_window_closed_too_soon_still_says_what_failed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (told, waits) = async_channel::bounded(1);
    let host = Rc::new(FakeHost::default());
    *host.owning.borrow_mut() = Some(waits);
    let (mut visual, view) = advanced(cx, &host, folder.file("a.txt", 1));
    drop(view);
    glint::click(&mut visual, "fg-properties-owner-change");
    glint::click(&mut visual, "fg-properties-cancel");
    told.try_send(5).expect("sent");
    visual.run_until_parked();
    assert_eq!(cx.windows().len(), 1, "access was denied");
    glint::click(&mut visual, "fg-properties-cancel");
    settle_windows(cx, 0);
}

/// Whether the element `id` has the keyboard, or something in it.
fn is_focused(visual: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    frame(visual);
    glint::by_id(visual, id).focused() == Some(true)
}

/// Presses Tab until the row `at` of `list` has the keyboard, and gives the rows on the way there.
fn tab_to(visual: &mut VisualTestContext, list: &'static str, at: usize, rows: usize) -> Vec<usize> {
    visual.update(Window::focus_next);
    let mut stops = Vec::new();
    for _ in 0..60 {
        glint::press(visual, "tab");
        if let Some(here) = (0..rows).find(|row| is_focused(visual, (list, *row))) {
            if here == at {
                return stops;
            }
            stops.push(here);
        }
    }
    panic!("Tab never comes to it");
}

/// Delete takes the entry that shows the keyboard, on both pages.
#[gpui_kit::test]
fn the_row_with_the_keyboard_is_the_chosen_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = security(cx, &Rc::default(), folder.file("a.txt", 1));
    for list in ["fg-properties-security-entry", "fg-properties-permission"] {
        add(&mut visual);
        deny_writing(&mut visual, &view);
        let count = edited(&mut visual, &view).expect("read").entries.len();
        visual.update(|_, cx| {
            view.update(cx, |view, cx| view.edit_rights(cx, |edited| edited.chosen = Some(1)));
        });
        let stops = tab_to(&mut visual, list, 1, count);
        // In the table there are the controls in the cells.
        assert!(stops.is_empty() || list == "fg-properties-permission", "{stops:?}");
        glint::press(&mut visual, "up");
        assert!(is_focused(&mut visual, (list, 0_usize)));
        assert_eq!(edited(&mut visual, &view).expect("read").chosen, Some(0));
        glint::press(&mut visual, "down");
        assert!(is_focused(&mut visual, (list, 1_usize)));
        glint::press(&mut visual, "delete");
        let now = edited(&mut visual, &view).expect("read");
        assert_eq!(now.entries.len(), count - 1);
        assert!(now.entries.iter().all(|entry| entry.who != sid(GUESTS)));
        assert!(
            is_focused(&mut visual, (list, 1_usize)),
            "the next one has the keyboard"
        );
        glint::press(&mut visual, "up");
        glint::press(&mut visual, "delete");
        assert_eq!(edited(&mut visual, &view).expect("read").entries.len(), count - 2);
        if list == "fg-properties-security-entry" {
            down(&mut visual);
        }
    }
}

#[gpui_kit::test]
fn a_key_in_a_cell_is_none_for_its_row(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = advanced(cx, &Rc::default(), folder.file("a.txt", 1));
    let before = edited(&mut visual, &view).expect("read");
    for within in ["the boxes", "the button"] {
        if within == "the boxes" {
            glint::click(&mut visual, ("fg-properties-access", 0_usize));
            frame(&mut visual);
            glint::click(&mut visual, "fg-properties-single-rights");
        } else {
            glint::press(&mut visual, "escape");
        }
        for key in ["delete", "down"] {
            glint::press(&mut visual, key);
        }
        let now = edited(&mut visual, &view).expect("read");
        assert_eq!(
            (now.entries, now.chosen),
            (before.entries.clone(), before.chosen),
            "{within}"
        );
    }
}

#[test]
fn entries_in_an_unusual_order_are_a_reason_to_ask() {
    let inherited = Entry {
        inherited: true,
        ..entry(sid(USERS), Verdict::Deny, mask::READ)
    };
    let (allowed, denied) = (
        entry(sid(GUESTS), Verdict::Allow, mask::READ),
        entry(sid(USERS), Verdict::Deny, mask::READ),
    );
    let sorts = |entries: Vec<&Entry>| {
        let mut rights = Rights::default();
        rights.may_change = true;
        rights.entries = Some(entries.into_iter().cloned().collect());
        Edited::new(rights).sorts()
    };
    assert!(!sorts(vec![]));
    assert!(!sorts(vec![&denied, &allowed, &inherited]));
    assert!(sorts(vec![&allowed, &denied]));
    assert!(sorts(vec![&inherited, &allowed]));
}

#[gpui_kit::test]
fn what_two_pages_ask_is_asked_at_once(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (mut visual, view) = security(cx, &Rc::default(), folder.file("a.txt", 1));
    visual.update(|_, cx| crate::choices::change(cx, |choices| choices.habits.warn_extension = true));
    deny_writing(&mut visual, &view);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.md");
    save(&mut visual);
    let asked = visual.update(|_, cx| view.read(cx).questions(cx).len());
    assert_eq!(asked, 2);
    assert!(glint::has_id(&mut visual, "fg-properties-sure"));
    glint::click(&mut visual, "fg-properties-not-yet");
    drop(view);
}

/// Rights with these `entries`, which may be changed.
fn editable(entries: &[&Entry], protected: bool) -> Edited {
    let mut rights = Rights::default();
    rights.may_change = true;
    rights.protected = protected;
    rights.entries = Some(entries.iter().copied().cloned().collect());
    Edited::new(rights)
}

fn from_above(who: &str, verdict: Verdict, mask: u32) -> Entry {
    Entry {
        inherited: true,
        ..entry(sid(who), verdict, mask)
    }
}

#[test]
fn inheritance_off_and_on_again_is_no_change() {
    let own = entry(sid(GUESTS), Verdict::Allow, mask::READ);
    let (one, two) = (
        from_above(USERS, Verdict::Allow, mask::READ),
        from_above(GUESTS, Verdict::Allow, mask::READ),
    );
    let mut edited = editable(&[&own, &one, &two], false);
    edited.chosen = Some(2);
    edited.inherit(false);
    assert!(edited.is_changed() && edited.entries.iter().all(|entry| !entry.inherited));
    assert!(edited.may_edit(1) && edited.may_remove(1));
    assert!(!edited.denies_more() && !edited.hardens() && !edited.empties() && !edited.lets_in());
    edited.inherit(true);
    assert!(!edited.is_changed());
    assert_eq!(edited.chosen, Some(2));
    // Twice the same is once.
    edited.inherit(true);
    assert!(!edited.is_changed());
}

#[test]
fn what_was_changed_without_inheritance_stays_beside_what_comes_again() {
    let (one, two) = (
        from_above(USERS, Verdict::Allow, mask::READ),
        from_above(GUESTS, Verdict::Allow, mask::READ),
    );
    let mut edited = editable(&[&one, &two], false);
    edited.inherit(false);
    edited.press(0, Basic::Write, true);
    edited.chosen = Some(1);
    edited.remove();
    edited.inherit(true);
    let changed = entry(sid(USERS), Verdict::Allow, mask::READ | mask::WRITE);
    assert_eq!(edited.entries, [changed, one, two]);
    assert!(edited.chosen.is_some_and(|at| at < edited.entries.len()));
}

#[test]
fn inheritance_is_fixed_where_nothing_may_be_changed() {
    let above = from_above(USERS, Verdict::Allow, mask::READ);
    let mut edited = editable(&[&above], false);
    edited.before.may_change = false;
    edited.inherit(false);
    assert!(!edited.is_changed());
    let mut without = Edited::new(Rights::default());
    without.before.may_change = true;
    without.inherit(false);
    assert!(!without.is_changed(), "without a list everyone may do everything");
}

#[test]
fn inheritance_has_its_own_reasons_to_ask() {
    let allowed = entry(sid(GUESTS), Verdict::Allow, mask::READ);
    let (gives, denies) = (
        from_above(USERS, Verdict::Allow, mask::READ),
        from_above(USERS, Verdict::Deny, mask::WRITE),
    );
    let off = |entries: &[&Entry]| {
        let mut edited = editable(entries, false);
        edited.inherit(false);
        edited
    };
    assert!(off(&[&allowed, &denies, &gives]).hardens());
    assert!(!off(&[&denies, &gives]).hardens(), "nothing is allowed before it");
    assert!(
        !editable(&[&allowed, &denies], false).hardens(),
        "it goes on coming from above"
    );
    // One further up may allow what one still further up denies.
    assert!(off(&[&gives, &denies]).hardens());

    let mut edited = off(&[&gives]);
    edited.remove();
    assert!(edited.empties());
    edited.inherit(true);
    assert!(!edited.empties() && !edited.is_changed());

    let mut edited = editable(&[&allowed], true);
    edited.inherit(true);
    assert!(edited.lets_in() && edited.is_changed());
    edited.remove();
    assert!(edited.empties() && edited.lets_in(), "only what is given above is left");

    // What is only for what is below gives nobody the folder.
    let below = Entry {
        reach: Reach {
            folders: true,
            files: true,
            only_below: true,
            one_level: false,
        },
        ..allowed.clone()
    };
    let mut edited = editable(&[&allowed, &below], true);
    edited.remove();
    assert!(edited.empties());
}

const INHERIT: &str = "fg-properties-inherit";

/// The page below that of the rights of the item at `path`.
fn below(cx: &mut TestAppContext, path: PathBuf) -> (VisualTestContext, Entity<PropertiesWindow>) {
    let (mut visual, view) = security(cx, &Rc::default(), path);
    // High enough for the way down below a long list.
    visual.simulate_resize(size(px(800.), px(1000.)));
    frame(&mut visual);
    down(&mut visual);
    (visual, view)
}

#[gpui_kit::test]
fn inheritance_is_switched_off_without_a_question(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let (mut visual, view) = below(cx, path.clone());
    assert_eq!(glint::by_id(&mut visual, INHERIT).checked(), Some(true));
    glint::click(&mut visual, INHERIT);
    frame(&mut visual);
    assert!(label(&mut visual, "fg-properties-inherit-note").contains("Nobody's access to the item changes"));
    assert!(!rights(&path).expect("read").protected, "nothing is written yet");
    save(&mut visual);
    let weak = view.downgrade();
    drop(view);
    settle_saved(cx, &mut visual, &weak);
    let after = rights(&path).expect("read");
    assert!(after.protected);
    let own = before.entries.expect("a list").into_iter().map(Entry::into_own);
    assert_eq!(after.entries, Some(own.collect()));
}

#[gpui_kit::test]
fn inheritance_is_switched_on_after_a_question(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let own = [entry(me(), Verdict::Allow, mask::FULL)];
    write_rights(&path, &before, &own, true).expect("written");
    let (mut visual, view) = below(cx, path.clone());
    assert_eq!(edited(&mut visual, &view).expect("read").entries, own);
    assert_eq!(glint::by_id(&mut visual, INHERIT).checked(), Some(false));
    glint::click(&mut visual, INHERIT);
    frame(&mut visual);
    save(&mut visual);
    assert!(glint::has_id(&mut visual, "fg-properties-sure"));
    assert!(rights(&path).expect("read").protected);
    glint::click(&mut visual, "fg-properties-sure");
    let weak = view.downgrade();
    drop(view);
    settle_saved(cx, &mut visual, &weak);
    let after = rights(&path).expect("read");
    let entries = after.entries.expect("a list");
    assert!(!after.protected && entries.contains(&own[0]));
    assert!(entries.iter().any(|entry| entry.inherited));
}

/// There is no folder above it.
#[gpui_kit::test]
fn a_drive_has_no_switch_for_inheritance(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _view) = below(cx, PathBuf::from("C:\\"));
    assert!(is_down(&mut visual) && !glint::has_id(&mut visual, INHERIT));
}

/// What the window about `path` asks before it saves, once `change` was made.
fn asked(cx: &mut TestAppContext, path: PathBuf, change: impl FnOnce(&mut VisualTestContext)) -> String {
    let (mut visual, view) = below(cx, path);
    change(&mut visual);
    frame(&mut visual);
    let asks = visual.update(|_, cx| view.read(cx).questions(cx));
    asks.iter().map(|asks| asks.says.to_string()).collect()
}

#[gpui_kit::test]
fn a_denial_from_above_that_goes_first_now_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let above = rights(&folder.path()).expect("read");
    let mut all = above.entries.clone().expect("a list");
    let everywhere = Reach {
        folders: true,
        files: true,
        ..Reach::default()
    };
    all.insert(
        0,
        Entry {
            reach: everywhere,
            ..entry(sid(GUESTS), Verdict::Deny, mask::WRITE)
        },
    );
    write_entries(&folder.path(), &above, &all).expect("written");
    let before = rights(&path).expect("read");
    let mut all = before.entries.clone().expect("a list");
    all.insert(0, entry(sid(USERS), Verdict::Allow, mask::READ));
    write_entries(&path, &before, &all).expect("written");
    let says = asked(cx, path, |visual| glint::click(visual, INHERIT));
    assert!(says.contains("denied in a folder above"), "{says}");
}

#[gpui_kit::test]
fn nobody_left_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let own = [entry(me(), Verdict::Allow, mask::FULL)];
    write_rights(&path, &before, &own, true).expect("written");
    let says = asked(cx, path.clone(), |visual| {
        glint::click(visual, "fg-properties-security-remove");
    });
    assert!(says.contains("Nobody has any permission then"), "{says}");
}

#[gpui_kit::test]
fn relying_on_the_folder_above_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("a.txt", 1);
    let before = rights(&path).expect("read");
    let own = [entry(me(), Verdict::Allow, mask::FULL)];
    write_rights(&path, &before, &own, true).expect("written");
    let says = asked(cx, path, |visual| {
        glint::click(visual, INHERIT);
        frame(visual);
        glint::click(visual, "fg-properties-security-remove");
    });
    assert!(
        says.contains("folder above alone") && !says.contains("Nobody has"),
        "{says}"
    );
}

#[gpui_kit::test]
fn inheritance_goes_with_a_new_name_and_title_in_one_save(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = picture(&folder, "a.jpg");
    let before = rights(&path).expect("read");
    let (mut visual, view) = details(cx, &Rc::default(), vec![path]);
    visual.simulate_resize(size(px(800.), px(1000.)));
    type_title(&mut visual, &view, "New");
    open(&mut visual, "security");
    settle_rights(&mut visual, &view);
    down(&mut visual);
    glint::click(&mut visual, INHERIT);
    frame(&mut visual);
    open(&mut visual, "general");
    type_name(&mut visual, &view, "b.jpg");
    let weak = view.downgrade();
    drop(view);
    save(&mut visual);
    settle_saved(cx, &mut visual, &weak);
    let path = folder.path().join("b.jpg");
    assert_eq!(title(&path), one("New"));
    let after = rights(&path).expect("read");
    let own = before.entries.expect("a list").into_iter().map(Entry::into_own);
    assert!(after.protected);
    assert_eq!(after.entries, Some(own.collect()));
}
