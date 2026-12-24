//! The commands without a place of their own on screen: the palette, hop mode, the basket, marks, the queue, and what
//! can be done with a search's results.

use super::menu::{choose, opened, right_click, spot};
use super::pairs::{act, bar, beside, folders, two_folders};
use super::*;
use fg_views::choices;
use glint_core::queue::{JobKind, JobState, JobView};
use glint_explorer::core_bridge::{self, CoreEvent};
use glint_explorer::explorer::Wider;
use glint_kit::actions;
use glint_views::components::{hop, palette};
use std::path::Path;

pub(super) fn choose_in_palette(visual: &mut VisualTestContext, words: &str) {
    press(visual, "ctrl-shift-p");
    assert!(visual.update(palette::is_open));
    visual.update(|window, cx| palette::type_query(words, window, cx));
    frame(visual);
    press(visual, "enter");
    assert!(!visual.update(palette::is_open), "{words}");
}

/// `C:\x` with a match for "notes" one folder down, and that search's results shown.
fn searched(cx: &mut TestAppContext) -> VisualTestContext {
    let disk = disk();
    disk.folder("C:\\x\\docs", vec![file("C:\\x\\docs", "notes.txt", 9, 0)]);
    let mut visual = open(cx, &disk, "C:\\x");
    act(&mut visual, |e, cx| e.run_find("notes", &Wider::default(), cx).detach());
    assert!(searching(&mut visual));
    assert!(testing::has_id(&mut visual, ("file-row", 0usize)));
    visual
}

fn searching(visual: &mut VisualTestContext) -> bool {
    read(visual, |e| e.active_tab().is_some_and(|tab| tab.find.is_some()))
}

fn job(id: u64, state: JobState) -> JobView {
    JobView {
        id,
        kind: JobKind::Copy,
        sources: vec!["C:\\x\\alpha.txt".into()],
        dest: "D:\\Backup".into(),
        state,
        files: 10,
        files_done: 4,
        bytes: 1000,
        bytes_done: 400,
        ..Default::default()
    }
}

fn queue(visual: &mut VisualTestContext, jobs: Vec<JobView>) {
    visual.update(|_, cx| core_bridge::emit(cx, CoreEvent::CopyQueue(jobs)));
    frame(visual);
}

#[gpui_kit::test]
fn the_palette_opens_and_runs_a_command(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    choose_in_palette(&mut visual, "New tab");
    assert_eq!(read(&mut visual, |e| e.tabs().count()), 2);
    press(&mut visual, "ctrl-w");
    // The keyboard is back in the files, where a command of theirs needs it.
    choose_in_palette(&mut visual, "Select all");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 3);
    // Files' own commands are in it too.
    assert!(testing::has_id(&mut visual, "fg-sidebar"));
    choose_in_palette(&mut visual, "Show or hide the sidebar");
    assert!(!testing::has_id(&mut visual, "fg-sidebar"));
}

/// A switch hid something that is selected. What isn't seen isn't moved.
#[gpui_kit::test]
fn the_palette_leaves_alone_what_is_hidden(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = two_folders();
    disk.folder(
        "C:\\x",
        vec![file("C:\\x", ".env", 1, 0), file("C:\\x", "seen.txt", 1, 0)],
    );
    let mut visual = open(cx, &disk, "C:\\x");
    beside(&mut visual, "C:\\y");
    act(&mut visual, |e, cx| e.focus_pane(0, cx));
    choose_in_palette(&mut visual, "Select all");
    visual.update(|_, cx| choices::change(cx, |choices| choices.habits.dot_files = false));
    frame(&mut visual);
    choose_in_palette(&mut visual, "Move the selection to the other pane");
    assert!(disk.exists("C:\\y\\seen.txt") && !disk.exists("C:\\x\\seen.txt"));
    assert!(disk.exists("C:\\x\\.env") && !disk.exists("C:\\y\\.env"));
}

#[gpui_kit::test]
fn the_palette_offers_nothing_that_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-alt-i");
    press(&mut visual, "ctrl-shift-p");
    visual.update(|window, cx| palette::type_query("Hide preview pane", window, cx));
    frame(&mut visual);
    assert!(
        testing::has(&mut visual, "Hide preview pane"),
        "it is on, and could be moved"
    );
    press(&mut visual, "escape");
    for words in ["Edit sidebar", "Move the preview to the sidebar"] {
        press(&mut visual, "ctrl-shift-p");
        visual.update(|window, cx| palette::type_query(words, window, cx));
        frame(&mut visual);
        assert!(!testing::has(&mut visual, words), "{words}");
        press(&mut visual, "escape");
    }
}

/// Glint's palette knows the tabs of the pane with the keyboard; here the window's tabs are the first pane's.
#[gpui_kit::test]
fn the_palettes_tab_commands_reach_the_windows_tabs_from_the_second_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    act(&mut visual, |e, cx| e.new_tab(None, cx));
    press(&mut visual, "ctrl-shift-tab");
    press(&mut visual, "alt-shift-v");
    assert_eq!(read(&mut visual, Explorer::active_pane), 1);
    press(&mut visual, "ctrl-shift-p");
    visual.update(|window, cx| palette::type_query("tab", window, cx));
    frame(&mut visual);
    for words in ["Duplicate tab", "Move the tab to the other pane"] {
        assert!(!testing::has(&mut visual, words), "{words}");
    }
    press(&mut visual, "escape");
    press(&mut visual, "escape");
    choose_in_palette(&mut visual, "Close the other tabs");
    let tabs = (bar(&mut visual).len(), folders(&mut visual).len());
    assert_eq!(tabs, (1, 2), "the other tab is closed, both panes stay");
    assert_eq!(read(&mut visual, Explorer::active_pane), 1, "and the keyboard");
    choose_in_palette(&mut visual, "Two panes");
    assert_eq!(folders(&mut visual).len(), 1);
    // It offers them there, too.
    let offered = visual.update(|_, cx| palette::read_inputs(cx).tabs);
    assert_eq!(offered, bar(&mut visual).len());
}

#[gpui_kit::test]
fn the_palette_does_not_move_a_tab_into_the_second_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    act(&mut visual, |e, cx| e.new_tab(None, cx));
    press(&mut visual, "ctrl-shift-tab");
    press(&mut visual, "alt-shift-v");
    act(&mut visual, |e, cx| e.focus_pane(0, cx));
    press(&mut visual, "ctrl-shift-p");
    visual.update(|window, cx| palette::type_query("Move the tab to the other pane", window, cx));
    frame(&mut visual);
    assert!(!testing::has(&mut visual, "Move the tab to the other pane"));
}

#[gpui_kit::test]
fn every_action_glint_has_is_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "end");
    let unanswered = visual.update(|window, cx| {
        let glints = actions::BINDINGS.iter().chain(actions::bindings());
        let ours = glints.filter(|binding| ["Workspace", "FileList"].contains(&binding.context));
        let mut names: Vec<&str> = ours
            .map(|binding| (binding.action)())
            .filter(|action| !window.is_action_available(&**action, cx))
            .map(|action| action.name())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    });
    assert_eq!(unanswered, [""; 0]);
}

#[gpui_kit::test]
fn hop_mode_reaches_the_tabs_the_sidebar_and_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    act(&mut visual, |e, cx| e.new_tab(None, cx));
    press(&mut visual, "ctrl-tab");
    let offered = letters(&mut visual);
    let hint = |kind: hop::Kind, name: &str| {
        let found = offered.iter().find(|(_, is, called)| *is == kind && called == name);
        found.unwrap_or_else(|| panic!("{name} in {offered:?}")).0.clone()
    };
    hint(hop::Kind::Row, "alpha.txt");
    hint(hop::Kind::Tab, "x");
    let home = hint(hop::Kind::Place, "Home page");
    type_letters(&mut visual, &home);
    assert!(testing::has_id(&mut visual, "fg-home"), "its letters press it");
}

/// Turns hop mode on, and says what it offers.
fn letters(visual: &mut VisualTestContext) -> Vec<(String, hop::Kind, String)> {
    press(visual, "alt-j");
    // The frame after the first has the targets, which the app freezes before the next one.
    let hop = WINDOW.with_borrow(|files| files.as_ref().and_then(WeakEntity::upgrade));
    visual.update(|window, cx| {
        let hop = hop.expect("the window is open").read(cx).hop.clone();
        hop.update(cx, |hop, cx| hop.freeze(window, cx));
        window.render_frame(cx);
    });
    hop::offered(visual)
}

fn type_letters(visual: &mut VisualTestContext, letters: &str) {
    for letter in letters.chars() {
        press(visual, &letter.to_string());
    }
    frame(visual);
}

#[gpui_kit::test]
fn hop_mode_presses_the_buttons_of_the_bars_and_the_tiles_of_the_home_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let hint = |offered: &[(String, hop::Kind, String)], name: &str| {
        let mut buttons = offered.iter().filter(|(_, kind, _)| *kind == hop::Kind::Button);
        buttons
            .find(|(_, _, called)| called == name)
            .map(|(hint, ..)| hint.clone())
    };
    let offered = letters(&mut visual);
    assert_eq!(hint(&offered, "Cut"), None, "it can't be used");
    let layout = hint(&offered, "Layout: Adaptive").unwrap_or_else(|| panic!("the layout in {offered:?}"));
    type_letters(&mut visual, &layout);
    assert!(testing::has_id(&mut visual, "fg-layout-menu"));
    press(&mut visual, "escape");
    let offered = letters(&mut visual);
    let new = hint(&offered, "New").expect("the button for something new");
    type_letters(&mut visual, &new);
    assert!(testing::has(&mut visual, "New folder"), "its menu");
    press(&mut visual, "escape");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse(""), NavOptions::default(), cx);
    });
    opened(&mut visual);
    let open = |visual: &mut VisualTestContext| {
        let title = testing::by_id(visual, fg_views::sidebar::id_of("fg-home-title", "tags"));
        title.expanded()
    };
    let was = open(&mut visual);
    let offered = letters(&mut visual);
    let part = hint(&offered, "Tags").expect("the title of a part");
    type_letters(&mut visual, &part);
    assert_eq!(
        open(&mut visual),
        was.map(|open| !open),
        "pressed, it folds its part or opens it"
    );
}

#[gpui_kit::test]
fn escape_in_the_sidebar_leaves_a_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = searched(cx);
    let heading = testing::by_id(&mut visual, fg_views::sidebar::id_of("fg-side", "drives")).bounds();
    testing::press_at(&mut visual, heading.center(), 1);
    press(&mut visual, "escape");
    assert!(!searching(&mut visual));
    assert_eq!(shown(&mut visual), "C:\\x");
}

#[gpui_kit::test]
fn results_can_be_shown_as_a_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = searched(cx);
    for (key, drawn) in [("ctrl-shift-4", "file-grid-tile"), ("ctrl-shift-1", "file-row")] {
        press(&mut visual, key);
        assert!(testing::has_id(&mut visual, (drawn, 0usize)), "{key}");
        assert!(searching(&mut visual), "{key}: still the results");
        let at = spot(&mut visual, 0, Path::new("C:\\x\\docs\\notes.txt"));
        right_click(&mut visual, at);
        assert!(testing::has(&mut visual, "Open file location"), "{key}");
        press(&mut visual, "escape");
    }
    let at = spot(&mut visual, 0, Path::new("C:\\x\\docs\\notes.txt"));
    right_click(&mut visual, at);
    choose(&mut visual, "Open file location");
    opened(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
    let selected = read(&mut visual, Explorer::selected_paths);
    assert_eq!(selected, [Path::new("C:\\x\\docs\\notes.txt")]);
}

#[gpui_kit::test]
fn the_status_button_shows_while_something_is_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let button = |visual: &mut VisualTestContext| testing::has_id(visual, "fg-status-center");
    assert_eq!(
        testing::by_id(&mut visual, "fg-status-center").disabled(),
        Some(true),
        "nothing runs"
    );
    visual.update(|_, cx| choices::change(cx, |choices| choices.status_center = false));
    frame(&mut visual);
    assert!(!button(&mut visual));
    queue(&mut visual, vec![job(1, JobState::Copying), job(2, JobState::Waiting)]);
    assert!(button(&mut visual));
    assert!(!testing::has_id(&mut visual, "copy-queue"), "the panel waits for it");
    assert!(
        !testing::has_id(&mut visual, "copy-queue-pill"),
        "Glint's own button would be a second one"
    );
    let click = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| window.click("fg-status-center", cx));
        frame(visual);
    };
    click(&mut visual);
    let (nav, panel) = (
        testing::bounds_of(&mut visual, "fg-nav"),
        testing::bounds_of(&mut visual, "copy-queue"),
    );
    assert!(
        panel.top() >= nav.bottom() && panel.top() < nav.bottom() + px(20.),
        "it hangs from the button"
    );
    click(&mut visual);
    assert!(!testing::has_id(&mut visual, "copy-queue"));
    queue(&mut visual, vec![job(1, JobState::Done)]);
    assert!(button(&mut visual), "what it did can still be seen");
    queue(&mut visual, Vec::new());
    assert!(!button(&mut visual));
}

#[gpui_kit::test]
fn what_is_in_the_basket_can_be_seen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "alt-b");
    assert_eq!(testing::notices(&mut visual), 1, "it is empty, and says so");
    press(&mut visual, "end");
    press(&mut visual, "alt-shift-b");
    assert_eq!(read(&mut visual, |e| e.basket().to_vec()), ["C:\\x\\beta.md"]);
    press(&mut visual, "alt-b");
    let page = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
    let drawer = testing::bounds_of(&mut visual, "basket-drawer");
    assert!(
        page.contains(&drawer.origin) && drawer.bottom() <= page.bottom(),
        "{drawer:?} in {page:?}"
    );
    // Its keys are its own, and the files have the keyboard again once it closes.
    press(&mut visual, "delete");
    assert_eq!(read(&mut visual, |e| e.basket().len()), 0);
    assert!(!testing::has_id(&mut visual, "basket-drawer"));
    press(&mut visual, "home");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
    assert!(shown(&mut visual) == "C:\\x", "and nothing was deleted");
}

#[gpui_kit::test]
fn ctrl_y_does_again_what_ctrl_z_took_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut visual = open(cx, &disk, "C:\\x");
    let redo = |visual: &mut VisualTestContext| {
        press(visual, "ctrl-shift-p");
        visual.update(|window, cx| palette::type_query("Redo", window, cx));
        frame(visual);
        let there = testing::has(visual, "Redo");
        press(visual, "escape");
        there
    };
    act(&mut visual, |e, cx| {
        e.select_only(Some("C:\\x\\alpha.txt".as_ref()), cx);
    });
    press(&mut visual, "delete");
    assert!(!disk.exists("C:\\x\\alpha.txt"));
    assert!(!redo(&mut visual), "nothing was taken back yet");
    press(&mut visual, "ctrl-z");
    assert!(disk.exists("C:\\x\\alpha.txt"));
    assert!(redo(&mut visual));
    press(&mut visual, "ctrl-y");
    assert!(!disk.exists("C:\\x\\alpha.txt"));
}
