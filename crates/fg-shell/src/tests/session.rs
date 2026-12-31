//! What comes back at a start: the tabs and panes of last time, and what is left out after starts that failed.

use super::*;
use crate::restore_guard::{self, Restore};
use glint_explorer::explorer::{KnownFolder, ListKind};
use glint_explorer::state;
use glint_model::paths::KnownId;
use glint_model::store::{Session, SessionPane, StartFolder};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

fn pane(paths: &[&str], active: usize) -> SessionPane {
    SessionPane {
        paths: paths.iter().map(|path| Location::parse(path)).collect(),
        active,
        ..SessionPane::default()
    }
}

/// Two tabs at the start edge, two at the end edge, the keyboard in the second pane.
fn saved() -> AppState {
    AppState {
        session: Some(Session {
            dual: true,
            active_pane: 1,
            panes: vec![pane(&["C:\\x", "C:\\x\\docs"], 1), pane(&["C:\\x", ""], 0)],
            mosaic: None,
        }),
        ..AppState::default()
    }
}

/// A start with `saved` as what is kept, on `folders`.
fn start(cx: &mut TestAppContext, disk: &FakeDisk, saved: AppState, folders: &[&str]) -> VisualTestContext {
    SAVED.set(Some(saved));
    let targets = folders
        .iter()
        .map(|path| LaunchTarget {
            path: Location::parse(path),
            select: None,
        })
        .collect();
    open_on(cx, disk, targets, false)
}

fn places(visual: &mut VisualTestContext) -> [String; 2] {
    read(visual, |e| {
        [0, 1].map(|pane| {
            e.pane_tab(pane)
                .map_or_else(String::new, |tab| tab.location.text().into_owned())
        })
    })
}

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fg-session-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[gpui_kit::test]
fn the_session_comes_back_with_both_panes_and_the_active_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = start(cx, &disk(), saved(), &[]);
    assert!(read(&mut visual, Explorer::is_split));
    assert_eq!(places(&mut visual), ["C:\\x\\docs", "C:\\x"]);
    assert_eq!(shown(&mut visual), "C:\\x", "the second pane has the keyboard");
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 4);
}

#[gpui_kit::test]
fn a_folder_joins_the_session_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("D:\\new", vec![]);
    let mut visual = start(cx, &disk, saved(), &["D:\\new"]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 5);
    assert_eq!(shown(&mut visual), "D:\\new");
}

/// It isn't there any more: its tab shows the nearest folder that is, and the window says which one is gone.
#[gpui_kit::test]
fn a_missing_folder_keeps_its_tab_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let session = Session {
        panes: vec![pane(&["C:\\x", "C:\\x\\gone"], 1)],
        ..Session::default()
    };
    let gone = AppState {
        session: Some(session),
        ..AppState::default()
    };
    let mut visual = start(cx, &disk(), gone, &[]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 2);
    assert_eq!(shown(&mut visual), "C:\\x");
    assert_eq!(testing::notices(&mut visual), 1);
}

#[gpui_kit::test]
fn a_session_that_is_all_there_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = start(cx, &disk(), saved(), &[]);
    assert_eq!(testing::notices(&mut visual), 0);
}

/// A network drive that sleeps: the window doesn't wait for it.
#[gpui_kit::test]
fn a_folder_that_never_answers_does_not_hold_the_window(cx: &mut TestAppContext) {
    let shown = Rc::new(Cell::new(0));
    let (never, waits) = async_channel::bounded::<()>(1);
    let seen = shown.clone();
    let first = cx.update(|cx| {
        let listed = cx.spawn(async move |_| {
            waits.recv().await.ok();
        });
        crate::show_soon(listed, Rc::new(move || seen.set(seen.get() + 1)), cx)
    });
    cx.executor().advance_clock(Duration::from_millis(119));
    cx.run_until_parked();
    assert_eq!(shown.get(), 0, "it has a moment to answer");
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(shown.get(), 1);
    // It answers after all: the window is there already.
    drop(never);
    cx.foreground_executor().block_test(first);
    assert_eq!(shown.get(), 1);
}

#[test]
fn two_failed_starts_open_the_home_page_and_keep_the_session() {
    let dir = Dir::new("two-failed");
    std::fs::write(dir.0.join("state.json"), "the tabs").unwrap();
    assert_eq!(restore_guard::begin(&dir.0), Restore::Session);
    assert_eq!(restore_guard::begin(&dir.0), Restore::Session);
    let copy = dir.0.join("state.before-crash.json");
    assert_eq!(restore_guard::begin(&dir.0), Restore::HomePage(copy.clone()));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "the tabs");
    // It failed as well, with the home page saved by now: the copy stays what it was.
    std::fs::write(dir.0.join("state.json"), "the home page").unwrap();
    assert_eq!(restore_guard::begin(&dir.0), Restore::HomePage(copy.clone()));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), "the tabs");
    // One that gets there ends it.
    restore_guard::passed(&dir.0);
    assert_eq!(restore_guard::begin(&dir.0), Restore::Session);
}

#[test]
fn one_failed_start_restores_as_usual() {
    let dir = Dir::new("one-failed");
    for _ in 0..4 {
        assert_eq!(restore_guard::begin(&dir.0), Restore::Session, "it failed");
        assert_eq!(restore_guard::begin(&dir.0), Restore::Session, "it got there");
        restore_guard::passed(&dir.0);
    }
}

/// GPUI calls what waits for the next frame before it draws that frame, so a frame says nothing: a row that brings the
/// app down would do it with the count gone, at every start.
#[gpui_kit::test]
fn a_start_counts_until_its_folder_has_been_on_show_for_a_while(cx: &mut TestAppContext) {
    let dir = Dir::new("on-show");
    restore_guard::begin(&dir.0);
    let count = dir.0.join("starting");
    cx.update(|cx| crate::got_there(dir.0.clone(), cx));
    cx.executor().advance_clock(Duration::from_millis(4999));
    cx.run_until_parked();
    assert!(count.exists());
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(!count.exists());
}

/// Closed while a network drive kept its first folder waiting: that is no crash.
#[gpui_kit::test]
fn a_start_that_was_ended_did_not_fail(cx: &mut TestAppContext) {
    let dir = Dir::new("ended");
    let restore = cx.update(|cx| crate::guard(&dir.0, cx));
    assert_eq!(restore, Restore::Session);
    let count = dir.0.join("starting");
    assert!(count.exists());
    cx.quit();
    assert!(!count.exists());
}

/// The folder that was open last may be the one that brought the app down.
#[gpui_kit::test]
fn the_home_page_opens_in_place_of_the_last_folder_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    RESTORE.set(Some(Restore::HomePage("C:\\kept.json".into())));
    let mut last = saved();
    last.settings.start_folder = StartFolder::Last;
    last.last_folder = Some(Location::parse("C:\\x\\docs"));
    let mut visual = start(cx, &disk(), last, &[]);
    assert_eq!(shown(&mut visual), "");
}

/// After failed starts none of the tabs come back, and the window says where they are kept.
#[gpui_kit::test]
fn the_home_page_opens_in_place_of_tabs_that_failed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    RESTORE.set(Some(Restore::HomePage("C:\\kept.json".into())));
    let mut visual = start(cx, &disk(), saved(), &[]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 1);
    assert_eq!(shown(&mut visual), "");
    assert_eq!(testing::notices(&mut visual), 1);
}

/// The tabs are the first window's. That a secondary one never writes them is Glint's
/// (`a_secondary_window_reads_the_settings_and_never_writes_anything`).
#[gpui_kit::test]
fn a_secondary_window_opens_without_the_session(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let mut visual = start(cx, &disk(), saved(), &["C:\\x"]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 1);
    assert_eq!(testing::notices(&mut visual), 0);
}

#[gpui_kit::test]
fn a_measured_run_keeps_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| crate::keep_nothing(false, cx));
    let mut visual = start(cx, &disk(), saved(), &["C:\\x"]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 1, "it brings nothing back");
    press(&mut visual, "ctrl-t");
    let kept = visual.update(|_, cx| persistence::app(cx).and_then(|app| app.session.clone()));
    assert_eq!(kept, saved().session, "what was kept stays");
}

/// scripts/compare.ps1 measures how long the tabs take.
#[gpui_kit::test]
fn a_measured_run_without_a_folder_brings_the_tabs_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| crate::keep_nothing(true, cx));
    let mut visual = start(cx, &disk(), saved(), &[]);
    assert!(read(&mut visual, |e| e.tabs().count()) > 1);
    press(&mut visual, "ctrl-t");
    let kept = visual.update(|_, cx| persistence::app(cx).and_then(|app| app.session.clone()));
    assert_eq!(kept, saved().session, "what was kept stays");
}

#[gpui_kit::test]
fn with_restoring_off_the_home_page_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut off = saved();
    off.settings.startup.restore_tabs = false;
    let mut visual = start(cx, &disk(), off, &[]);
    assert_eq!(
        (shown(&mut visual).as_str(), read(&mut visual, |e| e.tabs().count())),
        ("", 1)
    );
    visual.update(|_, cx| assert!(!state::settings(cx).startup.restore_tabs));
}

/// What a start opens with these pages, as `off` says not to bring the tabs back: the tabs, and the one in front.
fn with_pages(cx: &mut TestAppContext, restore: bool, pages: &[&str], folders: &[&str]) -> (Vec<String>, String) {
    let dir = Dir::new(&format!("pages-{restore}-{}-{}", pages.len(), folders.len()));
    let file = dir.0.join("gfiles.json");
    std::fs::write(
        &file,
        serde_json::json!({ "start_pages": pages, "habits": { "follow_new_tab": true } }).to_string(),
    )
    .unwrap();
    LOOK.set(Some(file));
    let mut kept = saved();
    kept.settings.startup.restore_tabs = restore;
    let disk = disk();
    disk.folder("D:\\new", vec![]);
    let mut visual = start(cx, &disk, kept, folders);
    let tabs = read(&mut visual, |e| {
        e.panes()[0]
            .tabs
            .iter()
            .filter_map(|id| Some(e.tab(*id)?.location.text().into_owned()))
            .collect()
    });
    (tabs, shown(&mut visual))
}

/// Even where a new tab comes to the front, as in all of these.
#[gpui_kit::test]
fn start_pages_open_as_tabs_with_the_first_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (tabs, front) = with_pages(cx, false, &["D:\\new", "", "C:\\x"], &[]);
    assert_eq!(tabs, ["D:\\new", "", "C:\\x"]);
    assert_eq!(front, "D:\\new");
}

#[gpui_kit::test]
fn a_folder_that_was_asked_for_comes_before_start_pages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (tabs, front) = with_pages(cx, false, &["D:\\new"], &["C:\\x"]);
    assert_eq!((tabs.len(), front.as_str()), (1, "C:\\x"));
}

#[gpui_kit::test]
fn my_tabs_come_before_start_pages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (tabs, front) = with_pages(cx, true, &["D:\\new"], &[]);
    assert_eq!(tabs, ["C:\\x", "C:\\x\\docs"]);
    assert_eq!(front, "C:\\x");
}

/// It was on a drive that isn't there any more.
#[gpui_kit::test]
fn a_start_page_that_is_gone_leaves_the_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (tabs, _) = with_pages(cx, false, &["E:\\gone", "C:\\x"], &[]);
    assert_eq!((tabs.len(), tabs[1].as_str()), (2, "C:\\x"));
}

/// Neither do the pages of a start come back after starts that failed: one of them may be why.
#[gpui_kit::test]
fn the_home_page_opens_in_place_of_start_pages_after_failed_starts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    RESTORE.set(Some(Restore::HomePage("C:\\kept.json".into())));
    let (tabs, _) = with_pages(cx, false, &["D:\\new", "C:\\x"], &[]);
    assert_eq!(tabs, [""]);
}

/// A first page that never answers doesn't keep the others away.
#[gpui_kit::test]
fn the_other_start_pages_dont_wait_for_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let disk = disk();
    disk.folder("Z:\\", vec![]);
    let _never = disk.hold("Z:\\");
    cx.update(|cx| {
        persistence::init_with(cx, AppState::default());
        state::update(cx, |settings| settings.startup.restore_tabs = false);
        explorer::init_with(cx, disk.source());
        choices::change(cx, |choices| choices.start_pages = vec!["Z:\\".into(), "C:\\x".into()]);
        crate::first_folders(Vec::new(), cx).detach();
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let e = explorer::explorer(cx).read(cx);
        let tabs: Vec<_> = e.tabs().map(|tab| tab.location.text().into_owned()).collect();
        assert_eq!(tabs.len(), 2, "{tabs:?}");
        assert!(tabs.contains(&"C:\\x".to_string()));
    });
}

/// It is still there, so nothing says that it is gone, and it is tried again the next time.
#[gpui_kit::test]
fn a_tab_on_a_locked_drive_is_kept_for_the_next_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.folder("C:\\me", vec![]);
    disk.set_known(vec![KnownFolder {
        id: KnownId::Home,
        name: "me",
        path: "C:\\me".into(),
    }]);
    disk.fail_listing("Q:\\music", ListKind::DriveLocked, "It is locked.");
    let session = Session {
        panes: vec![pane(&["Q:\\music", "C:\\x"], 0)],
        ..Session::default()
    };
    let kept = AppState {
        session: Some(session.clone()),
        ..AppState::default()
    };
    let mut visual = start(cx, &disk, kept, &[]);
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(
        read(&mut visual, |e| e.current_location().text().into_owned()),
        "C:\\me"
    );
    // The folder it shows meanwhile changes.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.reload_folder("C:\\me", cx);
            e.reload(None, cx).detach();
        });
    });
    visual.run_until_parked();
    let kept = read(&mut visual, |e| e.memory().session().cloned()).expect("a session");
    assert_eq!(kept.panes[0].paths, session.panes[0].paths);
}

#[gpui_kit::test]
fn the_tabs_come_back_after_a_restart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| cx.set_global(crate::again::Again));
    let mut off = saved();
    off.settings.startup.restore_tabs = false;
    let mut visual = start(cx, &disk(), off, &[]);
    assert_eq!(places(&mut visual), ["C:\\x\\docs", "C:\\x"]);
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 4);
    // For this start alone.
    visual.update(|_, cx| assert!(!state::settings(cx).startup.restore_tabs));
}
