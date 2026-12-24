//! Keys someone changed, commands without an action of their own, and the bar that filters the list.

use super::look::Dir;
use super::menu::opened;
use super::pairs::act;
use super::*;
use crate::look;
use fg_views::choices::{self, choices};
use fg_views::keys;
use glint_model::entries::SortKey;
use glint_model::store::ViewMode;
use glint_views::components::settings::open_at;

fn change(visual: &mut VisualTestContext, change: impl FnOnce(&mut keys::Chosen)) {
    visual.update(|_, cx| choices::change(cx, |choices| change(&mut choices.keys)));
    frame(visual);
}

fn view(visual: &mut VisualTestContext) -> Option<ViewMode> {
    read(visual, |e| e.active_tab().map(|tab| tab.view))
}

fn sorted(visual: &mut VisualTestContext) -> Option<SortKey> {
    read(visual, |e| e.active_tab().map(|tab| tab.sort.key))
}

fn names(visual: &mut VisualTestContext) -> Vec<String> {
    read(visual, |e| {
        let tab = e.active_tab().expect("a tab");
        tab.rows.iter().map(|entry| entry.name.clone()).collect()
    })
}

#[gpui_kit::test]
fn a_changed_key_does_the_new_thing_and_not_the_old_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "ctrl-shift-1");
    assert_eq!(view(&mut visual), Some(ViewMode::List));
    // From the grid to sorting by size, which has no action of its own.
    change(&mut visual, |chosen| {
        keys::give("ctrl-shift-4", "SortBySize", chosen).unwrap();
    });
    press(&mut visual, "ctrl-shift-4");
    assert_eq!(
        (view(&mut visual), sorted(&mut visual)),
        (Some(ViewMode::List), Some(SortKey::Size))
    );
    // Another one for the grid, at once.
    change(&mut visual, |chosen| {
        keys::give("f8", "LayoutGrid", chosen).unwrap();
    });
    press(&mut visual, "f8");
    assert_eq!(view(&mut visual), Some(ViewMode::Grid));
    change(&mut visual, keys::Chosen::clear);
    press(&mut visual, "ctrl-shift-1");
    press(&mut visual, "f8");
    assert_eq!(view(&mut visual), Some(ViewMode::List), "it is no key any more");
    press(&mut visual, "ctrl-shift-4");
    assert_eq!(view(&mut visual), Some(ViewMode::Grid));
}

#[gpui_kit::test]
fn a_changed_key_types_nothing_into_a_box_and_edits_as_ever(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    // Someone gave Ctrl+V to something else: in a box it still pastes, and the list hears it.
    change(&mut visual, |chosen| {
        keys::give("ctrl-v", "SortBySize", chosen).unwrap();
    });
    press(&mut visual, "ctrl-v");
    assert_eq!(sorted(&mut visual), Some(SortKey::Size));
    change(&mut visual, |chosen| {
        keys::give("f8", "SortByName", chosen).unwrap();
    });
    press(&mut visual, "f8");
    visual.write_to_clipboard(ClipboardItem::new_string("alpha".into()));
    press(&mut visual, "ctrl-f");
    press(&mut visual, "ctrl-v");
    assert_eq!(names(&mut visual), ["alpha.txt"], "it filters by what was pasted");
    assert_eq!(sorted(&mut visual), Some(SortKey::Name));
    change(&mut visual, keys::Chosen::clear);
}

#[gpui_kit::test]
fn keys_come_back_at_the_next_start_and_a_broken_file_locks_nobody_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("keys");
    std::fs::write(
        dir.file(),
        r#"{"keys": {"LayoutGrid": ["f8"], "Later": ["ctrl-k"], "CutItem": "x", "CopyItem": [7, "nonsense", "a"],
            "glint::GoToTab": []}, "toolbar_items": 7}"#,
    )
    .unwrap();
    LOOK.set(Some(dir.file()));
    let mut visual = open(cx, &disk(), "C:\\x");
    press(&mut visual, "f8");
    assert_eq!(view(&mut visual), Some(ViewMode::Grid));
    press(&mut visual, "ctrl-k");
    assert!(testing::has_id(&mut visual, "palette"), "nobody took its key");
    press(&mut visual, "escape");
    assert!(testing::has_id(&mut visual, "fg-tool-CopyItem"), "the first toolbar");
    visual.update(|_, cx| {
        let kept = look::parse(&std::fs::read(dir.file()).unwrap());
        assert_eq!(kept.choices.keys["LayoutGrid"], ["f8"]);
        choices::change(cx, |choices| choices.keys.clear());
    });
}

#[gpui_kit::test]
fn the_filter_bar_filters_and_goes_with_what_it_filtered_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let all = names(&mut visual);
    assert!(all.len() > 1);
    press(&mut visual, "ctrl-shift-f");
    assert!(testing::has_id(&mut visual, "fg-filter-bar"));
    visual.simulate_input("alpha");
    frame(&mut visual);
    assert_eq!(names(&mut visual), ["alpha.txt"]);
    press(&mut visual, "escape");
    assert_eq!(names(&mut visual), all, "the words go first");
    assert!(testing::has_id(&mut visual, "fg-filter-bar"));
    visual.simulate_input("beta");
    frame(&mut visual);
    // In another folder it is empty again, as the search box is.
    act(&mut visual, |e, cx| e.new_tab(None, cx));
    opened(&mut visual);
    press(&mut visual, "ctrl-tab");
    opened(&mut visual);
    assert_eq!((shown(&mut visual).as_str(), names(&mut visual).len()), ("C:\\x", 1));
    press(&mut visual, "ctrl-shift-f");
    assert!(!testing::has_id(&mut visual, "fg-filter-bar"));
    assert_eq!(
        names(&mut visual),
        all,
        "nothing stays filtered without a bar that says so"
    );
    press(&mut visual, "ctrl-a");
    assert_eq!(
        read(&mut visual, |e| e.selected_paths().len()),
        all.len(),
        "the list has the keyboard"
    );
}

#[gpui_kit::test]
fn the_switches_have_commands(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let dark = |visual: &mut VisualTestContext| visual.update(|_, cx| glint_kit::theme::tokens(cx).dark);
    let was = dark(&mut visual);
    press(&mut visual, "ctrl-alt-t");
    assert_eq!(dark(&mut visual), !was);
    press(&mut visual, "ctrl-alt-t");
    assert_eq!(dark(&mut visual), was);
    change(&mut visual, |chosen| {
        keys::give("f8", "ToggleShowFileExtensions", chosen).unwrap();
        keys::give("f9", "ToggleDotFilesSetting", chosen).unwrap();
    });
    let habits = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| (choices(cx).habits.extensions, choices(cx).habits.dot_files))
    };
    let before = habits(&mut visual);
    press(&mut visual, "f8");
    press(&mut visual, "f9");
    assert_eq!(habits(&mut visual), (!before.0, !before.1));
    press(&mut visual, "f8");
    press(&mut visual, "f9");
    press(&mut visual, "f1");
    assert!(
        !testing::has(&mut visual, "Keyboard shortcuts"),
        "the help is on the web"
    );
    change(&mut visual, keys::Chosen::clear);
}

#[gpui_kit::test]
fn the_settings_change_a_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.simulate_resize(size(px(1100.), px(12000.)));
    visual.update(|window, cx| open_at(window, cx, Some("settings-context-menu")));
    frame(&mut visual);
    testing::click(&mut visual, fg_views::sidebar::id_of("fg-command-keys", "SortBySize"));
    frame(&mut visual);
    testing::click(&mut visual, "fg-keys-add");
    press(&mut visual, "ctrl-alt-s");
    testing::click(&mut visual, "fg-keys-done");
    frame(&mut visual);
    let keys = visual.update(|_, cx| choices(cx).keys.clone());
    assert_eq!(keys["SortBySize"], ["ctrl-alt-s"]);
    let line = testing::by_id(&mut visual, fg_views::sidebar::id_of("fg-command", "Sort by size"));
    assert_eq!(line.label(), Some("Sort by size: Ctrl+Alt+S"));
    testing::click(&mut visual, "settings-button-fg-commands-reset");
    frame(&mut visual);
    press(&mut visual, "enter");
    frame(&mut visual);
    assert!(visual.update(|_, cx| choices(cx).keys.is_empty()));
}
