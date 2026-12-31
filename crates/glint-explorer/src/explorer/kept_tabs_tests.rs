//! Headless tests of pinned tabs and of names given to tabs (`kept_tabs.rs`).

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::habits::{Habits, set_habits};
use glint_model::location::Location;
use glint_model::mosaic::{Side, Spot};
use glint_model::store::{AppState, Session};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

struct Harness {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

/// Tabs on `C:\a`, `C:\b` and so on, the first of them shown.
fn harness(cx: &mut TestAppContext, tabs: usize) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    for letter in 'a'..='f' {
        disk.folder(&format!("C:\\{letter}"), vec![]);
    }
    let h = Harness { explorer, disk, events };
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\a"), NavOptions::default(), cx)
    }));
    for letter in ('b'..='f').take(tabs - 1) {
        h.open(cx, letter);
    }
    h.run(cx, |e, cx| e.select_tab(1, cx));
    h
}

fn letter(e: &Explorer, id: TabId) -> char {
    let tab = e.tab(id).expect("a tab");
    tab.location.text().chars().last().unwrap_or('~')
}

impl Harness {
    fn open(&self, cx: &mut TestAppContext, letter: char) {
        self.run(cx, |e, cx| {
            e.new_tab(Some(Location::parse(&format!("C:\\{letter}"))), cx);
        });
    }

    /// The tabs by their letters, the pinned ones as capitals, the one shown in brackets: `A[b]c`.
    fn listed(&self, cx: &TestAppContext) -> String {
        self.read(cx, |e| {
            let pane = &e.panes()[e.lists()[0]];
            let word = |&id: &TabId| {
                let mut letter = letter(e, id);
                if e.is_pinned(id) {
                    letter = letter.to_ascii_uppercase();
                }
                if id == pane.active {
                    format!("[{letter}]")
                } else {
                    letter.to_string()
                }
            };
            pane.tabs.iter().map(word).collect()
        })
    }

    fn tab(&self, cx: &TestAppContext, on: char) -> TabId {
        self.read(cx, |e| {
            let mut tabs = e.panes()[e.lists()[0]].tabs.iter().copied();
            tabs.find(|&id| letter(e, id) == on).expect("a tab on that folder")
        })
    }

    fn pin(&self, cx: &mut TestAppContext, on: char, pinned: bool) {
        let id = self.tab(cx, on);
        self.run(cx, |e, cx| e.pin_tab(id, pinned, cx));
    }

    fn name(&self, cx: &mut TestAppContext, on: char, name: &str) {
        let id = self.tab(cx, on);
        self.run(cx, |e, cx| e.name_tab(id, name, cx));
    }

    fn name_of(&self, cx: &TestAppContext, on: char) -> Option<String> {
        let id = self.tab(cx, on);
        self.read(cx, |e| e.given_name(id).map(str::to_owned))
    }

    fn place(&self, cx: &mut TestAppContext, on: char, index: usize) {
        let id = self.tab(cx, on);
        self.run(cx, |e, cx| e.place_tab(id, e.lists()[0], index, cx));
    }
}

#[gpui_kit::test]
fn pinned_tabs_stand_first_wherever_tabs_are_opened_or_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 5);
    h.pin(cx, 'c', true);
    h.pin(cx, 'b', true);
    assert_eq!(h.listed(cx), "CB[a]de", "in the order they were pinned");
    // Opened from a pinned one: after all of them, not between.
    let first = h.tab(cx, 'c');
    h.run(cx, |e, cx| e.activate_tab(first, cx));
    h.open(cx, 'f');
    assert_eq!(h.listed(cx), "CB[f]ade");
    h.run(cx, |e, cx| e.activate_tab(first, cx));
    h.run(cx, |e, cx| e.open_in_new_tab(Location::parse("C:\\f"), cx));
    assert_eq!(h.listed(cx), "[C]Bffade");
    // Dropped among the others, and one of the others among them.
    h.place(cx, 'b', 5);
    h.place(cx, 'e', 0);
    assert_eq!(h.listed(cx), "[C]Beffad");
    h.place(cx, 'b', 0);
    assert_eq!(h.listed(cx), "B[C]effad");
    // As one of the others again it is the first of them.
    h.pin(cx, 'b', false);
    assert_eq!(h.listed(cx), "[C]beffad");
}

#[gpui_kit::test]
fn closing_the_others_leaves_the_pinned_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 5);
    h.pin(cx, 'b', true);
    let shown = h.tab(cx, 'd');
    h.run(cx, |e, cx| e.close_other_tabs(shown, cx));
    assert_eq!(h.listed(cx), "B[d]");
    // Also those of one that is pinned itself.
    let pinned = h.tab(cx, 'b');
    h.run(cx, |e, cx| e.close_other_tabs(pinned, cx));
    assert_eq!(h.listed(cx), "[B]");
}

#[gpui_kit::test]
fn a_name_stays_where_the_tab_goes_and_comes_back_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.name(cx, 'a', "  My \n work ");
    h.pin(cx, 'a', true);
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\f"), NavOptions::default(), cx)
    }));
    assert_eq!(h.name_of(cx, 'f').as_deref(), Some("My work"));
    assert_eq!(h.name_of(cx, 'b'), None);
    let id = h.tab(cx, 'f');
    h.run(cx, |e, cx| e.duplicate_tab(id, cx));
    assert_eq!(h.listed(cx), "F[f]bc", "a copy is a tab like the others");
    h.run(cx, |e, cx| e.close_tab(None, cx));
    h.run(cx, |e, cx| e.close_tab(Some(id), cx));
    assert_eq!(h.listed(cx), "[b]c");
    h.run(cx, |e, _| e.keep_pinned_first());
    assert!(h.read(cx, |e| e.given.is_empty()), "nothing is left of it");
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(
        (h.listed(cx), h.name_of(cx, 'f').as_deref()),
        ("[F]bc".into(), Some("My work"))
    );
    h.name(cx, 'f', " ");
    assert_eq!(h.name_of(cx, 'f'), None);
}

/// The folder that stood for the tab can be closed: the tab goes on with the other one.
#[gpui_kit::test]
fn a_tab_with_two_folders_is_pinned_as_a_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 2);
    h.name(cx, 'a', "Both");
    h.pin(cx, 'a', true);
    let first = h.tab(cx, 'a');
    h.run(cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\c"), &Spot::Edge(Side::End), cx);
    });
    h.read(cx, |e| {
        let panes = e.set_of(first).expect("two folders").laid.panes();
        assert!(panes.iter().all(|&id| e.is_pinned(id)));
    });
    let session = h.read(cx, Explorer::session_now);
    h.run(cx, |e, cx| e.close_tab(Some(first), cx));
    assert!(h.read(cx, |e| e.tab(first).is_none()), "both are closed with their tab");
    h.run(cx, Explorer::reopen_closed_tab);
    let panes = h.read(cx, Explorer::on_screen);
    h.run(cx, |e, cx| e.close_pane(panes[0], cx));
    let left = h.listed(cx);
    assert!(left.starts_with("[A]") || left.starts_with("[C]"), "{left}");
    let on = if left.starts_with("[A]") { 'a' } else { 'c' };
    assert_eq!(h.name_of(cx, on).as_deref(), Some("Both"));

    let other = harness(cx, 1);
    assert!(other.run(cx, |e, _| e.restore_session(&session)));
    assert_eq!(other.read(cx, Explorer::session_now), session);
    assert_eq!(other.name_of(cx, 'a').as_deref(), Some("Both"));
}

/// Starts with `session` as the last one, with or without the setting that brings all tabs back.
fn started(cx: &mut TestAppContext, session: Session, all: bool, open: &[&str]) -> Harness {
    let h = harness(cx, 1);
    h.disk.fail_listing("E:\\music", ListKind::DriveLocked, "It is locked.");
    cx.update(|cx| crate::state::update(cx, |s| s.startup.restore_tabs = all));
    let targets = open.iter().map(|path| LaunchTarget {
        path: Location::parse(path),
        select: None,
    });
    let targets: Vec<LaunchTarget> = targets.collect();
    let task = h.explorer.update(cx, |e, cx| {
        let app = AppState {
            session: Some(session),
            ..AppState::default()
        };
        e.set_memory(Memory::from_app_state(app), cx);
        e.init_explorer(targets, cx)
    });
    cx.foreground_executor().block_test(task);
    cx.run_until_parked();
    h
}

#[gpui_kit::test]
fn pinned_tabs_come_back_at_every_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.pin(cx, 'c', true);
    h.pin(cx, 'b', true);
    h.name(cx, 'c', "Work");
    h.name(cx, 'd', "Lost");
    let session = h.read(cx, Explorer::session_now);
    assert_eq!((session.panes[0].pinned, h.listed(cx)), (2, "CB[a]d".into()));

    let all = started(cx, session.clone(), true, &[]);
    assert_eq!(all.listed(cx), "CB[a]d");
    assert_eq!(all.read(cx, Explorer::session_now), session);

    // Only those, before what the start opens, which is what is shown.
    let some = started(cx, session.clone(), false, &["C:\\e", "C:\\f"]);
    assert_eq!(some.listed(cx), "CBe[f]");
    assert_eq!(some.name_of(cx, 'c').as_deref(), Some("Work"));
    let kept = some.read(cx, |e| e.memory().session().cloned()).expect("a session");
    assert_eq!((kept.panes[0].pinned, kept.panes[0].paths.len()), (2, 4));
    let first = some.tab(cx, 'c');
    some.run(cx, |e, cx| e.activate_tab(first, cx));
    assert_eq!(some.path(cx), "C:\\c", "it opens as any tab does");

    // One that was open with none pinned brings none.
    let mut plain = session;
    plain.panes[0].pinned = 0;
    assert_eq!(started(cx, plain, false, &["C:\\e"]).listed(cx), "[e]");
}

/// Nobody asked for last time's tabs just now, so nobody is asked for a password at every start.
#[gpui_kit::test]
fn a_tab_on_a_locked_drive_keeps_its_place_for_the_next_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 2);
    let mut session = h.read(cx, Explorer::session_now);
    let locked = Location::parse("E:\\music");
    session.panes[0].paths[0] = locked.clone();
    let h = started(cx, session.clone(), true, &[]);
    assert_ne!(
        h.read(cx, |e| e.current_location().clone()),
        locked,
        "another place is shown"
    );
    let asks = |h: &Harness| {
        let events = h.events.borrow();
        let asks = |event: &&ExplorerEvent| matches!(event, ExplorerEvent::Notice(Notice::DriveLocked { .. }));
        events.iter().filter(asks).count()
    };
    assert_eq!(asks(&h), 0);
    let kept = |h: &Harness, cx: &TestAppContext| h.read(cx, |e| e.memory().session().cloned()).expect("a session");
    assert_eq!(kept(&h, cx).panes[0].paths, session.panes[0].paths);
    // A folder that this start was told to open is asked for.
    assert_eq!(asks(&started(cx, session, false, &["E:\\music"])), 1);
    // Once someone goes on in it, that is what is kept.
    h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\c"), NavOptions::default(), cx)
    });
    assert_eq!(kept(&h, cx).panes[0].paths[0], Location::parse("C:\\c"));
}

/// Numbers that a damaged file has don't bring it down.
#[gpui_kit::test]
fn a_session_with_wrong_numbers_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 2);
    let mut session = h.read(cx, Explorer::session_now);
    session.panes[0].pinned = 9;
    session.panes[0].names = Some(vec![Some(" ".into())]);
    for all in [true, false] {
        let started = started(cx, session.clone(), all, &["C:\\e"]);
        assert!(started.listed(cx).starts_with("AB"), "{}", started.listed(cx));
        assert_eq!(started.name_of(cx, 'a'), None);
    }
}

impl Harness {
    /// The names that are written down, tab by tab.
    fn written(&self, cx: &TestAppContext) -> Vec<Option<String>> {
        let session = self.read(cx, Explorer::session_now);
        (0..session.panes[0].paths.len())
            .map(|at| session.panes[0].name_of(at).map(str::to_owned))
            .collect()
    }

    fn leave(&self, cx: &mut TestAppContext, folder: &str) {
        self.run(cx, |e, cx| e.leave_place(folder, cx));
    }
}

/// What is said in a folder with a password stays there: not only while the tab is in it.
#[gpui_kit::test]
fn a_name_given_in_a_folder_with_a_password_is_never_written_down(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    glint_core::fsx::set_locked_folders(&["C:\\c".into()]);
    h.name(cx, 'c', "Secret");
    h.name(cx, 'b', "Work");
    assert_eq!(h.name_of(cx, 'c').as_deref(), Some("Secret"), "the tab shows it");
    assert_eq!(h.written(cx), [None, Some("Work".into()), None]);
    let id = h.tab(cx, 'c');
    h.run(cx, |e, cx| e.activate_tab(id, cx));
    assert!(h.task(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\d"), NavOptions::default(), cx)
    }));
    assert_eq!(h.name_of(cx, 'd').as_deref(), Some("Secret"), "it goes along");
    assert_eq!(h.written(cx), [None, Some("Work".into()), None]);
    // Closed and open again.
    h.run(cx, |e, cx| e.close_tab(Some(id), cx));
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.written(cx).iter().flatten().collect::<Vec<_>>(), ["Work"]);
    // Another one, given outside, is one like any other.
    h.name(cx, 'd', "Open");
    assert!(h.written(cx).contains(&Some("Open".into())));
    glint_core::fsx::set_locked_folders(&[]);
}

#[gpui_kit::test]
fn a_folder_that_is_locked_takes_the_names_given_there_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    glint_core::fsx::set_locked_folders(&["C:\\c".into()]);
    h.name(cx, 'c', "Secret");
    // One that is closed comes back without it.
    let closed = h.tab(cx, 'c');
    h.run(cx, |e, cx| e.close_tab(Some(closed), cx));
    h.leave(cx, "C:\\c");
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.name_of(cx, 'c'), None);
    h.name(cx, 'c', "Secret");
    h.name(cx, 'b', "Work");
    let (inside, other) = (h.tab(cx, 'c'), h.tab(cx, 'b'));
    h.leave(cx, "C:\\c");
    assert_eq!(h.read(cx, |e| e.given_name(inside).map(str::to_owned)), None);
    h.leave(cx, "C:\\b");
    let kept = h.read(cx, |e| e.given_name(other).map(str::to_owned));
    assert_eq!(kept.as_deref(), Some("Work"), "a share that is gone takes none");
    glint_core::fsx::set_locked_folders(&[]);
    // One that gets a password now takes all that were given in it.
    h.run(cx, |e, cx| e.forget_names_in("C:\\a", cx));
    h.name(cx, 'a', "Before");
    h.open(cx, 'b');
    h.name(cx, 'b', "Work");
    let closed = h.tab(cx, 'b');
    h.run(cx, |e, cx| e.close_tab(Some(closed), cx));
    h.run(cx, |e, cx| e.forget_names_in("C:\\a", cx));
    h.run(cx, |e, cx| e.forget_names_in("C:\\b", cx));
    assert_eq!(h.name_of(cx, 'a'), None);
    h.run(cx, Explorer::reopen_closed_tab);
    assert_eq!(h.name_of(cx, 'b'), None);
}

#[gpui_kit::test]
fn a_tab_with_a_locked_folder_beside_it_keeps_its_name_to_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 1);
    glint_core::fsx::set_locked_folders(&["C:\\c".into()]);
    h.name(cx, 'a', "Work");
    assert_eq!(h.written(cx), [Some("Work".into())]);
    h.run(cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\c"), &Spot::Edge(Side::End), cx);
    });
    assert_eq!(h.written(cx), [None], "not while that folder is beside it");
    h.name(cx, 'a', "Secret");
    assert_eq!(h.name_of(cx, 'a').as_deref(), Some("Secret"));
    assert_eq!(h.written(cx), [None]);
    glint_core::fsx::set_locked_folders(&[]);
}

/// Glint keeps two lists where it shows two panes. GFiles has one, which takes the pinned tabs of both.
#[gpui_kit::test]
fn the_pinned_tabs_of_a_second_list_come_back_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 3);
    h.pin(cx, 'b', true);
    h.name(cx, 'b', "Work");
    let mut session = h.read(cx, Explorer::session_now);
    let mut second = session.panes[0].clone();
    second.paths[0] = Location::parse("C:\\d");
    second.names = Some(vec![Some("Rest".into())]);
    session.panes.truncate(1);
    session.panes.push(second);
    let both = started(cx, session.clone(), false, &["C:\\e"]);
    assert_eq!(both.listed(cx), "BD[e]");
    assert_eq!(both.name_of(cx, 'd').as_deref(), Some("Rest"));
    session.panes[0].pinned = 0;
    assert_eq!(started(cx, session, false, &["C:\\e"]).listed(cx), "D[e]");
}

/// The tab that a session put in front was in front, although nobody went to it.
#[gpui_kit::test]
fn ctrl_tab_by_use_goes_back_to_the_tab_that_was_in_front_at_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx, 4);
    h.pin(cx, 'b', true);
    let last = h.tab(cx, 'd');
    h.run(cx, |e, cx| e.activate_tab(last, cx));
    let session = h.read(cx, Explorer::session_now);
    for all in [true, false] {
        // Without the tabs of last time only the pinned one comes back, and a folder that was handed over is in front.
        let open: &[&str] = if all { &[] } else { &["C:\\d"] };
        let h = started(cx, session.clone(), all, open);
        set_habits(Habits {
            tabs_by_use: true,
            ..Habits::default()
        });
        let before = h.listed(cx);
        assert!(before.ends_with("[d]"), "{before}");
        let first = h.tab(cx, 'b');
        h.run(cx, |e, cx| e.activate_tab(first, cx));
        h.run(cx, |e, cx| e.cycle_tab(1, cx));
        h.run(cx, |e, _| e.end_tab_cycle());
        assert_eq!(h.listed(cx), before);
    }
}
