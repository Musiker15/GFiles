//! The page of the rights: who has which, how they are changed, and when they are written.

use super::properties::{FakeHost, Folder, about, label, save, settle_windows, type_name};
use super::property_pages::{details, one, open, picture, title, type_title};
use crate::properties::{Basic, Edited, PropertiesWindow, doubts};
use crate::sidebar::id_of;
use crate::testing::{frame, greyed};
use fg_properties::{Entry, Reach, Rights, Sid, Verdict, holds, mask, rights, write_entries};
use glint_kit::kit::prelude::*;
use glint_views::testing as glint;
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
    drop(view);
    save(&mut visual);
    glint::click(&mut visual, "fg-properties-sure");
    settle_windows(cx, 0);
    let path = folder.path().join("b.jpg");
    assert_eq!(title(&path), one("New"));
    let denied = entries_of(&path, &me());
    assert!(denied.iter().any(|entry| entry.verdict == Verdict::Deny), "{denied:?}");
    assert!(std::fs::write(&path, "x").is_err());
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
    assert_eq!(doubts(false, false, false), None);
    let all = doubts(true, true, true).expect("asked").to_string();
    for word in ["deny", "drive", "Windows"] {
        assert!(all.contains(word), "{all}");
        assert_eq!(all.matches("Do you want").count(), 1);
    }
    assert!(!doubts(true, false, false).expect("asked").contains("drive"));
}
