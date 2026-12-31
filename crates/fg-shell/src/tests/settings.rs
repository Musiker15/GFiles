//! The settings in a tab of the window.

use super::pairs::act;
use super::*;
use fg_views::settings;
use glint_explorer::explorer::{UndoAction, UndoWhat};
use glint_views::components::settings::open_at;
use gpui_kit::px;

const TAB: &str = "fg-settings";

fn tabs(visual: &mut VisualTestContext) -> usize {
    read(visual, |e| e.tabs().count())
}

fn open_settings(visual: &mut VisualTestContext) {
    press(visual, "ctrl-,");
}

fn name_of_tab(visual: &mut VisualTestContext) -> String {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        let tab = explorer.active_tab().expect("a tab");
        fg_views::place::tab_name(explorer, tab, cx).to_string()
    })
}

fn shown_page(visual: &mut VisualTestContext) -> &'static str {
    visual.update(|_, cx| settings::in_front(cx).expect("the settings").read(cx).page().key())
}

#[gpui_kit::test]
fn settings_open_in_a_tab_of_their_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let before = tabs(&mut visual);
    open_settings(&mut visual);
    assert_eq!(tabs(&mut visual), before + 1);
    assert!(testing::has_id(&mut visual, TAB));
    assert_eq!(name_of_tab(&mut visual), "Settings");
    assert_eq!(shown_page(&mut visual), "general");
    assert!(!visual.update(WindowExt::has_active_dialog), "no dialog besides");
}

#[gpui_kit::test]
fn a_second_time_brings_that_tab_to_the_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let first = read(&mut visual, Explorer::active_tab_id);
    open_settings(&mut visual);
    let settings = read(&mut visual, Explorer::active_tab_id);
    testing::click(&mut visual, "fg-settings-page-tags");
    act(&mut visual, |e, cx| e.activate_tab(first, cx));
    assert!(!testing::has_id(&mut visual, TAB));
    let count = tabs(&mut visual);
    open_settings(&mut visual);
    assert_eq!(read(&mut visual, Explorer::active_tab_id), settings);
    assert_eq!(tabs(&mut visual), count);
    assert_eq!(shown_page(&mut visual), "tags", "on the page it was left on");
}

#[gpui_kit::test]
fn a_section_asked_for_opens_its_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for (section, page) in [
        ("wallpaper", "appearance"),
        ("settings-about", "about"),
        ("tools", "advanced"),
    ] {
        visual.update(|window, cx| settings_tab_open(section, window, cx));
        frame(&mut visual);
        assert_eq!(shown_page(&mut visual), page, "{section}");
    }
    assert_eq!(tabs(&mut visual), 2, "one tab for them all");
}

fn settings_tab_open(section: &str, window: &mut Window, cx: &mut App) {
    crate::settings_tab::open(Some(section), window, cx);
}

#[gpui_kit::test]
fn going_somewhere_makes_it_an_ordinary_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    assert!(!testing::has_id(&mut visual, TAB));
    assert_ne!(name_of_tab(&mut visual), "Settings");
    // Back is where the tab lay, not what was in it.
    press(&mut visual, "alt-left");
    assert!(!testing::has_id(&mut visual, TAB));
    assert_eq!(name_of_tab(&mut visual), "Home page");
    // Neither does it stay in a tab sent to where it is.
    open_settings(&mut visual);
    act(&mut visual, |e, cx| {
        e.navigate(Location::default(), NavOptions::default(), cx);
    });
    assert!(!testing::has_id(&mut visual, TAB));
}

#[gpui_kit::test]
fn keys_work_after_a_frame_while_the_folder_behind_the_settings_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
        });
    });
    visual.update(TestWindowExt::render_frame);
    assert_eq!(shown(&mut visual), "", "it isn't there yet");
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\x");
    press(&mut visual, "ctrl-a");
    assert_eq!(read(&mut visual, Explorer::selected_paths).len(), 3);
}

#[gpui_kit::test]
fn file_commands_have_nothing_to_act_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    for keys in ["delete", "ctrl-v", "f2", "f5", "ctrl-a", "enter", "alt-up"] {
        press(&mut visual, keys);
        assert!(testing::has_id(&mut visual, TAB), "{keys}");
        assert!(!visual.update(WindowExt::has_active_dialog), "{keys}");
    }
}

#[gpui_kit::test]
fn closing_the_tab_and_opening_again_works(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    let tab = read(&mut visual, Explorer::active_tab_id);
    act(&mut visual, |e, cx| e.close_tab(Some(tab), cx));
    assert!(!testing::has_id(&mut visual, TAB));
    assert!(
        visual.update(|_, cx| settings::drawn(cx).is_none()),
        "its views go with it"
    );
    open_settings(&mut visual);
    assert!(testing::has_id(&mut visual, TAB));
    assert_eq!(tabs(&mut visual), 2);
}

#[gpui_kit::test]
fn a_link_inside_glints_views_opens_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|window, cx| open_at(window, cx, Some("wallpaper")));
    frame(&mut visual);
    assert_eq!(shown_page(&mut visual), "appearance");
    assert!(!visual.update(WindowExt::has_active_dialog));
}

#[gpui_kit::test]
fn the_list_is_signs_alone_when_narrow(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    let wide = testing::bounds_of(&mut visual, "fg-settings-page-general").size.width;
    visual.simulate_resize(size(px(700.), px(600.)));
    frame(&mut visual);
    frame(&mut visual);
    let narrow = testing::bounds_of(&mut visual, "fg-settings-page-general").size.width;
    assert!(narrow < px(50.) && wide > px(200.), "{narrow} after {wide}");
}

#[gpui_kit::test]
fn the_arrows_go_through_the_pages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    for (key, page) in [
        ("down", "appearance"),
        ("down", "layout"),
        ("up", "appearance"),
        ("end", "changed"),
        ("down", "changed"),
        ("home", "general"),
        ("up", "general"),
    ] {
        press(&mut visual, key);
        assert_eq!(shown_page(&mut visual), page, "after {key}");
    }
}

/// Ctrl+F is for the settings while they are in front, and Escape empties the box.
#[gpui_kit::test]
fn find_searches_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    let typed = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| settings::in_front(cx).expect("settings").read(cx).searched(cx))
    };
    press(&mut visual, "ctrl-f");
    visual.simulate_input("grid");
    frame(&mut visual);
    assert_eq!(typed(&mut visual), "grid");
    press(&mut visual, "escape");
    assert_eq!(typed(&mut visual), "");
}

/// Win+E asks for the home page, which the settings aren't, though their tab lies there.
#[gpui_kit::test]
fn win_e_opens_the_home_page_beside_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    open_settings(&mut visual);
    let home = glint_explorer::platform::launch::Target {
        path: String::new(),
        select: None,
    };
    let asked = glint_explorer::platform::launch::LaunchEvent::Open(vec![home]);
    visual.update(|_, cx| crate::launches::answer(&asked, cx));
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, TAB));
    assert_eq!(name_of_tab(&mut visual), "Home page");
}

/// Whoever presses it here means a setting, and not the file they moved an hour ago.
#[gpui_kit::test]
fn undo_leaves_the_last_file_operation_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let step = UndoAction::RemoveLinks(Vec::new());
    act(&mut visual, |e, cx| {
        e.remember_undo(UndoWhat::Link("a".into()), step, cx);
    });
    open_settings(&mut visual);
    press(&mut visual, "ctrl-z");
    assert!(read(&mut visual, |e| e.next_undo().is_some()));
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    press(&mut visual, "ctrl-z");
    assert!(read(&mut visual, |e| e.next_undo().is_none()), "in a folder it works");
}

#[gpui_kit::test]
fn a_second_pane_opens_beside_the_settings_and_each_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let split = |visual: &mut VisualTestContext| read(visual, |e| e.other_pane(e.active_pane()).is_some());
    for closed in [0, 1] {
        let mut visual = open(cx, &disk(), "C:\\x");
        open_settings(&mut visual);
        press(&mut visual, "ctrl-shift-d");
        assert!(split(&mut visual));
        assert!(testing::has_id(&mut visual, TAB), "they stay beside it");
        act(&mut visual, |e, cx| e.close_pane(closed, cx));
        assert!(!split(&mut visual));
        assert_eq!(testing::has_id(&mut visual, TAB), closed == 1);
    }
}

#[gpui_kit::test]
fn the_address_bar_says_that_these_are_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let named = |visual: &mut VisualTestContext| {
        let place = testing::by_id(visual, "address-this-pc");
        place.label().map(String::from)
    };
    visual.update(|window, cx| crate::settings_tab::open(None, window, cx));
    frame(&mut visual);
    assert_eq!(named(&mut visual).as_deref(), Some("Settings"));
    press(&mut visual, "ctrl-t");
    assert_eq!(named(&mut visual).as_deref(), Some("This PC"));
}
