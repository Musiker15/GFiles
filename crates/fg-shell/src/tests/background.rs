//! Running on after the window was closed: what goes on, what is asked, and what brings the window back.

use super::*;
use crate::{again, background, launches, show_first};
use fg_views::closing;
use glint_explorer::explorer::DropAction;
use glint_explorer::platform::launch::{LaunchEvent, Target};
use glint_explorer::platform::tray;
use glint_explorer::state;
use glint_model::store::StartFolder;
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Running on, until it is dropped.
pub(super) struct RunsOn;

impl RunsOn {
    pub(super) fn new() -> Self {
        tray::set_keep_running(true);
        Self
    }
}

impl Drop for RunsOn {
    fn drop(&mut self) {
        tray::set_keep_running(false);
    }
}

/// Something is copied from now on, until the sender is dropped.
pub(super) fn copy(visual: &mut VisualTestContext, disk: &FakeDisk) -> async_channel::Sender<()> {
    let held = disk.hold_ops();
    let (files, folder) = (vec!["C:\\x\\alpha.txt".into()], PathBuf::from("C:\\x\\docs"));
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |_, cx| {
            Explorer::drop_files(files, &folder, DropAction::Copy, cx).detach();
        });
    });
    visual.run_until_parked();
    assert!(read(visual, |e| e.busy_count() > 0));
    held
}

/// Closes the window: whether it goes, and how often it was hidden.
fn close(visual: &mut VisualTestContext) -> (bool, usize) {
    let hidden = Cell::new(0);
    let goes = visual.update(|window, cx| background::close_or_hide(window, cx, |_| hidden.set(hidden.get() + 1)));
    frame(visual);
    (goes, hidden.get())
}

#[gpui_kit::test]
fn closing_hides_the_window_and_keeps_the_copying_going(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let copying = copy(&mut visual, &disk);
    assert_eq!(close(&mut visual), (false, 1));
    assert!(!asked(&mut visual));
    assert!(read(&mut visual, |e| e.busy_count() > 0));
    drop(copying);
    visual.run_until_parked();
    assert!(read(&mut visual, |e| e.busy_count() == 0), "it was finished");
}

#[gpui_kit::test]
fn without_the_background_closing_asks_while_copying(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    assert_eq!(close(&mut visual), (true, 0));
    let _copying = copy(&mut visual, &disk);
    assert_eq!(close(&mut visual), (false, 0));
    assert!(asked(&mut visual));
}

/// A window whose main one has ended goes too, but not in the middle of a copy.
#[gpui_kit::test]
fn a_window_left_alone_first_finishes_its_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let gone = Rc::new(Cell::new(false));
    let copying = copy(&mut visual, &disk);
    let end = gone.clone();
    TestAppContext::update(&visual, |cx| closing::once_idle(cx, move |_| end.set(true)));
    let later = |visual: &VisualTestContext| {
        visual.executor().advance_clock(Duration::from_secs(1));
        visual.run_until_parked();
    };
    later(&visual);
    assert!(!gone.get());
    drop(copying);
    later(&visual);
    assert!(gone.get());
}

/// The last tab's cross closes the window, so it hides it as well.
#[gpui_kit::test]
fn closing_the_last_tab_hides_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-w");
    assert_eq!(visual.update(|_, cx| cx.windows().len()), 1);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 1);
}

#[gpui_kit::test]
fn a_later_start_finds_the_hidden_window_with_its_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-t");
    close(&mut visual);
    let docs = LaunchEvent::Open(vec![Target {
        path: "C:\\x\\docs".into(),
        select: None,
    }]);
    TestAppContext::update(&visual, |cx| launches::answer(&docs, cx));
    frame(&mut visual);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 3);
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
}

#[gpui_kit::test]
fn quitting_keeps_the_session(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-t");
    close(&mut visual);
    TestAppContext::update(&visual, background::quit);
    let kept = TestAppContext::update(&visual, |cx| persistence::app(cx).and_then(|app| app.session.clone()));
    assert_eq!(kept.map(|session| session.panes[0].paths.len()), Some(2));
}

/// Quitting from the icon stops what is being copied, so it asks although closing doesn't.
#[gpui_kit::test]
fn quitting_asks_while_copying(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let _copying = copy(&mut visual, &disk);
    TestAppContext::update(&visual, background::quit);
    frame(&mut visual);
    assert!(asked(&mut visual));
}

#[gpui_kit::test]
fn a_start_in_the_tray_shows_no_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (tray, times) in [(true, 0), (false, 1)] {
        let shown = Rc::new(Cell::new(0));
        let seen = shown.clone();
        let first = cx.update(|cx| {
            let listed = Task::ready(());
            show_first(tray, listed, Rc::new(move || seen.set(seen.get() + 1)), cx)
        });
        cx.foreground_executor().block_test(first);
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert_eq!(shown.get(), times, "in the tray: {tray}");
    }
}

#[gpui_kit::test]
fn a_secondary_window_closes_for_good(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let mut visual = open(cx, &disk(), "C:\\x");
    assert_eq!(close(&mut visual), (true, 0));
    assert!(!visual.update(|_, cx| background::has_icon(cx)));
}

/// The switch for running on takes the start with Windows with it, and brings it back.
#[gpui_kit::test]
fn starting_with_windows_needs_the_background(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    let run = Arc::new(Mutex::new(Vec::new()));
    let seen = run.clone();
    let set = move |on| {
        seen.lock().unwrap().push(on);
        Ok(())
    };
    let change = |keep: bool, start: bool| {
        TestAppContext::update(&visual, |cx| {
            state::update(cx, |s| {
                s.startup.keep_in_tray = keep;
                s.startup.start_with_windows = start;
            });
        });
        visual.run_until_parked();
    };
    TestAppContext::update(&visual, |cx| background::follow_start_with_windows(cx, true, set));
    visual.run_until_parked();
    change(true, true);
    change(false, true);
    change(true, true);
    change(true, false);
    assert_eq!(*run.lock().unwrap(), [false, true, false, true, false]);
}

/// A copy tried out beside the installed one must not take over what Windows starts, nor stop it, when it starts itself.
#[gpui_kit::test]
fn only_an_installed_copy_changes_what_starts_with_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let run = Arc::new(Mutex::new(Vec::new()));
    let seen = run.clone();
    let set = move |on| {
        seen.lock().unwrap().push(on);
        Ok(())
    };
    let change = |visual: &mut VisualTestContext, start: bool| {
        TestAppContext::update(visual, |cx| {
            state::update(cx, |s| {
                s.startup.keep_in_tray = true;
                s.startup.start_with_windows = start;
            });
        });
        visual.run_until_parked();
    };
    change(&mut visual, true);
    TestAppContext::update(&visual, |cx| background::follow_start_with_windows(cx, false, set));
    visual.run_until_parked();
    change(&mut visual, false);
    assert_eq!(testing::notices(&mut visual), 0);
    change(&mut visual, true);
    assert!(run.lock().unwrap().is_empty());
    // It says so, and the switch goes back.
    TestAppContext::update(&visual, |cx| assert!(!state::settings(cx).startup.start_with_windows));
    assert_eq!(testing::notices(&mut visual), 1);
}

/// The versions before this one kept Glint's choice, as nothing here ran on.
#[gpui_kit::test]
fn a_profile_from_before_runs_on_from_now_unless_that_is_turned_off_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| {
        let chosen = |cx: &App| {
            let settings = state::settings(cx);
            (settings.startup.keep_in_tray, settings.start_folder)
        };
        state::update(cx, |s| {
            s.startup.keep_in_tray = false;
            s.start_folder = StartFolder::Home;
            s.folder.show_readme = true;
            s.quick_shortcut = Some("Ctrl+Alt+F".into());
        });
        crate::choose_for_files(false, cx);
        assert_eq!(chosen(cx), (true, StartFolder::ThisPc));
        assert!(state::settings(cx).quick_shortcut.is_none() && !state::settings(cx).folder.show_readme);
        state::update(cx, |s| {
            s.folder.show_readme = true;
            s.startup.keep_in_tray = false;
            s.start_folder = StartFolder::Last;
        });
        crate::choose_for_files(false, cx);
        assert_eq!(chosen(cx), (false, StartFolder::Last));
        assert!(state::settings(cx).folder.show_readme, "that is chosen now");
    });
}

/// A window nothing could bring back must not be hidden.
#[gpui_kit::test]
fn without_its_icon_the_app_ends_with_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let mut visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| {
        state::update(cx, |s| s.startup.keep_in_tray = true);
        background::apply(cx, false, |_| Err("no icon"));
    });
    assert_eq!(close(&mut visual), (true, 0));
    assert_eq!(testing::notices(&mut visual), 1);
}

#[gpui_kit::test]
fn that_it_runs_on_is_said_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let visual = open(cx, &disk(), "C:\\x");
    TestAppContext::update(&visual, |cx| cx.set_app_identity("test", "Test"));
    let told = || visual.shown_system_notifications().len();
    TestAppContext::update(&visual, |cx| background::tell_once(cx, false));
    assert_eq!(told(), 0, "Windows shows none of an app that isn't installed");
    TestAppContext::update(&visual, |cx| background::tell_once(cx, true));
    TestAppContext::update(&visual, |cx| background::tell_once(cx, true));
    assert_eq!(told(), 1);
}

static STARTS: AtomicUsize = AtomicUsize::new(0);

/// Starts the app again, without starting one: how many were started, and whether something is asked.
fn again(visual: &mut VisualTestContext) -> (usize, bool) {
    let count = || {
        STARTS.fetch_add(1, Ordering::Relaxed);
        Ok(())
    };
    visual.update(|window, cx| again::end_and(count, window, cx));
    frame(visual);
    (STARTS.load(Ordering::Relaxed), asked(visual))
}

#[gpui_kit::test]
fn starting_again_starts_one_and_keeps_the_session(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    STARTS.store(0, Ordering::Relaxed);
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-t");
    assert_eq!(again(&mut visual), (1, false));
    let kept = TestAppContext::update(&visual, |cx| persistence::app(cx).and_then(|app| app.session.clone()));
    assert_eq!(kept.map(|session| session.panes[0].paths.len()), Some(2));
}

#[gpui_kit::test]
fn cancelling_the_question_doesnt_restart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    STARTS.store(0, Ordering::Relaxed);
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let _copying = copy(&mut visual, &disk);
    assert_eq!(again(&mut visual), (0, true));
    press(&mut visual, "escape");
    frame(&mut visual);
    assert!(!asked(&mut visual));
    assert_eq!(STARTS.load(Ordering::Relaxed), 0);
    // Asked again, and answered with yes.
    assert_eq!(again(&mut visual), (0, true));
    testing::click(&mut visual, "confirm-ok");
    visual.run_until_parked();
    assert_eq!(STARTS.load(Ordering::Relaxed), 1);
}

#[gpui_kit::test]
fn the_app_stays_if_no_other_one_starts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| {
        again::end_and(|| Err(std::io::Error::other("no such program")), window, cx);
    });
    frame(&mut visual);
    assert_eq!(testing::notices(&mut visual), 1);
}

/// Bug: with the app in the notification area, the password of an archive stayed in memory for days.
#[gpui_kit::test]
fn a_hidden_window_keeps_no_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _runs_on = RunsOn::new();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::password_given));
    assert_eq!(close(&mut visual), (false, 1));
    let every_one = (Vec::new(), Duration::ZERO);
    assert_eq!(disk.forgettings(), [every_one], "whatever is on screen");
}

/// What Windows takes back can go to the pagefile, and so could a password that is being typed or used.
#[test]
fn the_memory_does_not_rest_while_a_password_is_in_it() {
    let _password = glint_win::memory::Wiping::start();
    assert!(!crate::may_rest());
}
