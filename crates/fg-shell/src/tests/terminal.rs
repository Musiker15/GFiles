//! What `gfiles` in a terminal gets from the window that is open.

use super::*;
use crate::terminal::answer;
use fg_cli::{Answer, Ask, Name, Tab};
use glint_explorer::platform::secondary::{self, Spawn};
use glint_model::paths::into_text;
use std::sync::{Arc, Mutex};

fn ask(visual: &mut VisualTestContext, ask: &Ask) -> Answer {
    let says = visual.update(|window, cx| answer(ask, window, cx));
    frame(visual);
    says
}

fn state(visual: &mut VisualTestContext) -> fg_cli::Window {
    match ask(visual, &Ask::State) {
        Answer::State(window) => window,
        other => panic!("{other:?}"),
    }
}

fn names(paths: &[&str]) -> Vec<Name> {
    paths.iter().map(|path| Name::from(Path::new(path))).collect()
}

/// The tabs' folders, with a star before the one in front.
fn folders(window: &fg_cli::Window) -> Vec<String> {
    let tabs = window.panes.iter().flat_map(|pane| &pane.tabs);
    tabs.map(|tab| {
        format!(
            "{}{}",
            if tab.active { "*" } else { "" },
            tab.path.as_deref().unwrap_or("-")
        )
    })
    .collect()
}

#[gpui_kit::test]
fn the_state_has_every_tab_and_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let says = state(&mut visual);
    assert_eq!(
        (says.process, folders(&says)),
        (std::process::id(), vec!["*C:\\x".to_string()])
    );

    let both = names(&["C:\\x\\alpha.txt", "C:\\x\\beta.md"]);
    assert_eq!(ask(&mut visual, &Ask::Select(both)), Answer::Done);
    let says = state(&mut visual);
    assert_eq!(folders(&says), ["C:\\x", "*C:\\x"], "in a tab of its own");
    assert_eq!(says.panes[0].tabs[1].selected, ["C:\\x\\alpha.txt", "C:\\x\\beta.md"]);
    assert!(says.panes[0].active);
}

#[gpui_kit::test]
fn items_of_several_folders_get_a_tab_for_each(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "");
    let items = names(&["C:\\x\\alpha.txt", "C:\\x\\docs\\a", "c:\\X\\docs"]);
    assert_eq!(ask(&mut visual, &Ask::Select(items)), Answer::Done);
    let says = state(&mut visual);
    assert_eq!(folders(&says), ["-", "C:\\x", "*C:\\x\\docs"]);
    assert_eq!(
        says.panes[0].tabs[0].name, "This PC",
        "a place that is no folder has a name alone"
    );
}

#[gpui_kit::test]
fn nothing_is_said_of_a_folder_with_a_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let both = names(&["C:\\x\\alpha.txt"]);
    ask(&mut visual, &Ask::Select(both));
    glint_core::fsx::set_locked_folders(&["C:\\x".into()]);
    let says = state(&mut visual);
    glint_core::fsx::set_locked_folders(&[]);
    let secret = |active| Tab {
        active,
        locked: true,
        ..Tab::default()
    };
    assert_eq!(says.panes[0].tabs, [secret(false), secret(true)]);
}

#[gpui_kit::test]
fn new_windows_are_started_on_their_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let started = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = started.clone();
    visual.update(|_, cx| {
        let spawner = move |spawn: &Spawn| {
            let window = secondary::parse(spawn.args.clone()).ok().flatten();
            let folder = window.map_or_else(String::new, |window| into_text(window.folder.to_path_buf()));
            seen.lock().unwrap().push(folder);
            Ok(())
        };
        secondary::use_spawner(cx, Arc::new(spawner));
    });
    assert_eq!(
        ask(&mut visual, &Ask::NewWindows(names(&["C:\\x\\docs", "C:\\x"]))),
        Answer::Done
    );
    let mut folders = std::mem::take(&mut *started.lock().unwrap());
    folders.sort();
    assert_eq!(folders, ["C:\\x", "C:\\x\\docs"]);
    ask(&mut visual, &Ask::NewWindows(Vec::new()));
    assert_eq!(started.lock().unwrap().len(), 1, "the home page");
    assert_eq!(tabs_here(&mut visual), 1, "this one stays as it was");
}

fn tabs_here(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.tabs().count())
}
