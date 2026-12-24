//! What a later start of the app, Win+E and an app's "Show in folder" do to the window that is open.

use super::*;
use crate::launches;
use crate::settings_tab;
use glint_explorer::platform::launch::{LaunchEvent, Target};
use std::sync::mpsc;

fn target(path: &str, select: Option<&str>) -> Target {
    Target {
        path: path.into(),
        select: select.map(Into::into),
    }
}

fn hear(visual: &mut VisualTestContext, event: &LaunchEvent) {
    // As the launch's own: not while the window is updated.
    TestAppContext::update(visual, |cx| launches::answer(event, cx));
    frame(visual);
}

fn tabs(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.tabs().count())
}

fn selected(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| {
        e.selected_paths()
            .iter()
            .map(|path| path.display().to_string())
            .collect()
    })
}

#[gpui_kit::test]
fn win_e_opens_the_home_page_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let win_e = || LaunchEvent::Open(vec![target("", None)]);
    hear(&mut visual, &win_e());
    assert_eq!((tabs(&mut visual), shown(&mut visual).as_str()), (2, ""));
    hear(&mut visual, &win_e());
    assert_eq!(tabs(&mut visual), 2, "it is there already");
}

#[gpui_kit::test]
fn a_folder_from_another_app_gets_a_tab_and_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    // The keyboard is in the address.
    press(&mut visual, "ctrl-l");
    hear(
        &mut visual,
        &LaunchEvent::Open(vec![target("C:\\x\\docs", None), target("C:\\x", None)]),
    );
    assert_eq!((tabs(&mut visual), shown(&mut visual).as_str()), (3, "C:\\x"));
    press(&mut visual, "down");
    assert_eq!(selected(&mut visual).len(), 1, "an arrow key reaches the files");
}

#[gpui_kit::test]
fn show_in_folder_selects_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    hear(
        &mut visual,
        &LaunchEvent::Open(vec![target("C:\\x", Some("C:\\x\\beta.md"))]),
    );
    assert_eq!(selected(&mut visual), ["C:\\x\\beta.md"]);
    // Asked for once the folder was there.
    hear(
        &mut visual,
        &LaunchEvent::Reveal(vec![target("C:\\x", Some("C:\\x\\alpha.txt"))]),
    );
    assert_eq!(selected(&mut visual), ["C:\\x\\alpha.txt"]);
    assert_eq!(tabs(&mut visual), 2, "in the tab that shows it");
}

#[gpui_kit::test]
fn a_secondary_window_asks_the_main_one_for_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let settings = LaunchEvent::Settings {
        section: Some("about".into()),
    };
    hear(&mut visual, &settings);
    assert!(testing::has_id(&mut visual, "fg-settings"), "here they open");
    drop(visual);

    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let (asked_in, asked) = mpsc::channel();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| {
        let ask = move |section| asked_in.send(section).is_ok();
        secondary::use_main_ask(cx, Arc::new(ask));
        settings_tab::open(Some("tools"), window, cx);
    });
    frame(&mut visual);
    assert_eq!(asked.try_recv(), Ok(Some("tools".to_string())));
    assert!(!testing::has_id(&mut visual, "fg-settings"));
}

#[gpui_kit::test]
fn a_start_that_comes_too_early_is_answered_after_the_first_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let tabs = |visual: &mut VisualTestContext| read(visual, |e| e.panes()[0].tabs.len());
    let asked = LaunchEvent::Open(vec![target("C:\\x\\docs", None)]);
    TestAppContext::update(&visual, |cx| {
        launches::wait(cx);
        launches::heard(asked.clone(), cx);
        launches::heard(asked.clone(), cx);
    });
    frame(&mut visual);
    assert_eq!(
        (shown(&mut visual).as_str(), tabs(&mut visual)),
        ("C:\\x", 1),
        "not yet"
    );
    TestAppContext::update(&visual, launches::answer_waiting);
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\x\\docs");
    let before = tabs(&mut visual);
    TestAppContext::update(&visual, |cx| {
        launches::answer_waiting(cx);
        launches::heard(asked, cx);
    });
    frame(&mut visual);
    assert!(tabs(&mut visual) >= before, "at once from now on");
}
