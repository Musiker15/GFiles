//! The window that answers another program's dialog: what it shows, where the keyboard starts, the keys that are the
//! dialog's, and what the dialog hears of each way to end. The dialog and the disk are made up.

use super::*;
use crate::answering::{self, Stage, Standing};
use glint_core::file_dialog::{Outcome, Said};
use glint_explorer::platform::file_dialog::testing::{Call, FakeDialog, asked_with};
use glint_kit::actions;
use glint_model::file_dialog::{Answer, Wants};
use glint_views::components::answer_bar::Done;
use glint_views::components::shown::{Shown, shown_in};
use std::path::PathBuf;

fn window_of(_: &App) -> Entity<FilesWindow> {
    WINDOW
        .with_borrow(|window| window.as_ref().and_then(WeakEntity::upgrade))
        .expect("the window")
}

const AT: &str = "C:\\a";

thread_local! {
    /// The disk of the window opened last.
    static HELD: std::cell::RefCell<Option<FakeDisk>> = const { std::cell::RefCell::new(None) };
}

fn asked(cx: &mut TestAppContext, wants: Wants) -> (VisualTestContext, Arc<FakeDialog>) {
    let disk = FakeDisk::new();
    disk.folder(AT, vec![file(AT, "notes.txt", 120, 0), file(AT, "report.txt", 2048, 0)]);
    let dialog = Arc::new(FakeDialog::default());
    ASKED.set(Some(asked_with(&dialog, wants)));
    let mut visual = open(cx, &disk, AT);
    HELD.set(Some(disk));
    visual.update(|window, cx| {
        window.activate_window();
        let files = window_of(cx);
        let strip = files.read(cx).answers.as_ref().expect("the parts of a dialog's window");
        let standing = Standing::new(strip.strip.downgrade(), None);
        cx.set_global(standing);
    });
    frame(&mut visual);
    // It goes when it is told to.
    dialog.set_stands(None);
    (visual, dialog)
}

fn named(visual: &mut VisualTestContext) -> bool {
    visual.update(|window, cx| {
        let files = window_of(cx);
        let strip = files.read(cx).answers.as_ref().map(|answers| answers.strip.clone());
        let input = strip.map(|strip| strip.read(cx).name_input().clone());
        input.is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    })
}

fn to_the_files(visual: &mut VisualTestContext) {
    visual.update(|window, cx| window_of(cx).update(cx, |files, cx| files.focus_files(window, cx)));
    frame(visual);
}

fn select(visual: &mut VisualTestContext, name: &str) {
    let path = PathBuf::from(AT).join(name);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&path), cx)));
    frame(visual);
}

#[gpui_kit::test]
fn the_window_has_the_program_in_place_of_the_tabs_and_the_strip_at_its_foot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = asked(cx, Wants::Save);
    assert!(testing::has_id(&mut visual, "answer-bar") && testing::has_id(&mut visual, "asking"));
    assert!(!testing::has_id(&mut visual, "fg-tabs"));
    assert!(!testing::has_id(&mut visual, ("fg-status", 0usize)));
    assert!(
        testing::has_id(&mut visual, ("file-row", 0usize)),
        "the files to choose from"
    );
}

#[gpui_kit::test]
fn the_keyboard_starts_in_the_name_box_and_alt_n_brings_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = asked(cx, Wants::Save);
    assert!(named(&mut visual));
    to_the_files(&mut visual);
    assert!(!named(&mut visual));
    press(&mut visual, "alt-n");
    assert!(named(&mut visual));
}

#[gpui_kit::test]
fn escape_over_the_files_and_ctrl_w_cancel_the_dialog_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Open { several: false });
    select(&mut visual, "notes.txt");
    to_the_files(&mut visual);
    press(&mut visual, "escape");
    assert_eq!(dialog.calls(), [Call::Cancel]);
    press(&mut visual, "ctrl-w");
    assert_eq!(dialog.calls(), [], "it has heard it");
    let stage = visual.update(|_, cx| cx.global::<Standing>().stage);
    assert_eq!(stage, Stage::Over);
}

#[gpui_kit::test]
fn ctrl_w_closes_the_dialog_as_its_one_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Open { several: false });
    to_the_files(&mut visual);
    press(&mut visual, "ctrl-t");
    press(&mut visual, "ctrl-w");
    assert_eq!(dialog.calls(), [Call::Cancel]);
    assert_eq!(
        read(&mut visual, |e| e.tabs().count()),
        1,
        "it has one tab, whatever is pressed"
    );
    assert_eq!(shown(&mut visual), AT, "and that one stays where it was");
}

#[gpui_kit::test]
fn the_windows_own_close_button_cancels_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Folder);
    let may = visual.update(crate::background::may_close);
    assert!(!may, "the dialog hears of it first");
    visual.run_until_parked();
    assert_eq!(dialog.calls(), [Call::Cancel]);
}

#[gpui_kit::test]
fn alt_and_the_underlined_letter_give_the_program_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Open { several: false });
    dialog.then([Outcome::Closed]);
    select(&mut visual, "notes.txt");
    to_the_files(&mut visual);
    // "&Open": Alt+O, wherever the keyboard is.
    press(&mut visual, "alt-o");
    let given = Call::Give(Answer::Files(vec![PathBuf::from(AT).join("notes.txt")]));
    let folder = Call::Say(Said::Answered {
        folder: Location::from_path(AT),
    });
    assert_eq!(dialog.calls(), [given, folder]);
}

#[gpui_kit::test]
fn the_disk_map_doesnt_take_the_files_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = asked(cx, Wants::Open { several: false });
    to_the_files(&mut visual);
    visual.dispatch_action(actions::DiskUsage);
    frame(&mut visual);
    assert_eq!(visual.update(|_, cx| shown_in(0, cx)), Some(Shown::List));
}

#[test]
fn each_way_to_end_is_told() {
    let told = |done: &Done, size| {
        let dialog = FakeDialog::default();
        answering::tell(&dialog, done, size, true);
        dialog.calls()
    };
    let size = Some((900, 600));
    let closes = || {
        Call::Say(Said::Closes {
            width: 900,
            height: 600,
            preview: true,
        })
    };
    assert_eq!(told(&Done::Cancelled, size), [Call::Cancel, closes()]);
    // One that won't go is seen again: nobody could answer it any more.
    let stays = Arc::new(FakeDialog::default());
    let _asked = asked_with(&stays, Wants::Save);
    answering::tell(&*stays, &Done::Cancelled, None, true);
    assert_eq!(stays.calls(), [Call::Cancel, Call::Leave]);
    assert_eq!(told(&Done::Left { always: false }, size), [Call::Leave, closes()]);
    assert_eq!(
        told(&Done::Left { always: true }, size),
        [Call::Leave, Call::Say(Said::LeaveProgram), closes()]
    );
    assert_eq!(
        told(&Done::Answered { folder: None }, None),
        [],
        "a web address is in no folder"
    );
}

#[gpui_kit::test]
fn the_window_stays_hidden_until_it_is_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Save);
    // The dialog is in front from the start, which is heard at once.
    assert!(!visual.update(|_, cx| answering::comes_forward(cx)));
    visual.update(|_, cx| {
        answering::appear(cx);
        answering::appear(cx);
        assert!(answering::comes_forward(cx));
    });
    visual.run_until_parked();
    assert_eq!(dialog.calls(), [Call::Say(Said::Shown)], "that is said once");
}

#[gpui_kit::test]
fn the_window_stays_as_big_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = asked(cx, Wants::Save);
    to_the_files(&mut visual);
    for keys in ["f11", "f12"] {
        press(&mut visual, keys);
    }
    let changed = visual.update(|window, _| window.is_fullscreen() || crate::compact::is_on());
    assert!(!changed, "the next dialog's window would have that size");
}

#[gpui_kit::test]
fn several_files_go_to_the_program_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Open { several: true });
    let files: Vec<FileEntry> = read(&mut visual, |e| {
        let tab = e.active_tab().expect("a tab");
        (0..2).filter_map(|at| tab.rows.get(at)).cloned().collect()
    });
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.open_entries(&files, cx)));
    frame(&mut visual);
    let names = ["notes.txt", "report.txt"].map(|name| PathBuf::from(AT).join(name));
    assert_eq!(dialog.calls()[..1], [Call::Give(Answer::Files(names.into()))]);
}

/// What was started in the window goes on after the dialog has its answer.
#[gpui_kit::test]
fn the_window_stays_until_its_work_is_done(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, dialog) = asked(cx, Wants::Save);
    let hold = HELD.take().expect("the disk");
    let running = hold.hold_ops();
    select(&mut visual, "notes.txt");
    to_the_files(&mut visual);
    press(&mut visual, "delete");
    visual.update(|_, cx| answering::finish(Done::Cancelled, cx));
    visual.run_until_parked();
    let stage = |visual: &mut VisualTestContext| visual.update(|_, cx| cx.global::<Standing>().stage);
    assert_eq!(stage(&mut visual), Stage::Waits);
    assert_eq!(dialog.calls(), [Call::Cancel], "the program doesn't wait for it");
    drop(running);
    visual.executor().advance_clock(std::time::Duration::from_secs(1));
    visual.run_until_parked();
    assert_eq!(stage(&mut visual), Stage::Over);
}
