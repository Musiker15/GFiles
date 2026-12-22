//! What a later start of the app, Win+E and an app's "Show in folder" do to the window that is open.

use super::*;
use crate::actions::open_settings;
use crate::launches;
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
    assert!(visual.update(WindowExt::has_active_dialog), "here they open");
    drop(visual);

    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let (asked_in, asked) = mpsc::channel();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| {
        let ask = move |section| asked_in.send(section).is_ok();
        secondary::use_main_ask(cx, Arc::new(ask));
        open_settings(Some("tools"), window, cx);
    });
    frame(&mut visual);
    assert_eq!(asked.try_recv(), Ok(Some("tools".to_string())));
    assert!(!visual.update(WindowExt::has_active_dialog));
}
