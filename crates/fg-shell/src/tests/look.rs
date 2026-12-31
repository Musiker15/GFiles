//! What is kept of the window's look between runs: the sidebar, the toolbar, the rows' size.

use super::*;
use crate::look::{self, Look};
use fg_import::{Stands, ToolItem};
use fg_views::choices::{self, Choices, choices};
use fg_views::layout_menu::{row_size, set_row_size};
use fg_views::sidebar::{set_width, width};
use glint_model::grid::{cards_size, names_size, set_cards_size, set_names_size};
use glint_model::habits::{Dates, FirstLayout, Habits, Sizes, habits};
use glint_model::store::ViewMode;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A folder of the test's own, gone when it ends.
pub(super) struct Dir(PathBuf);

impl Dir {
    pub(super) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fg-look-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(super) fn file(&self) -> PathBuf {
        self.0.join("gfiles.json")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The window, with its look read from `file`.
fn open_with(cx: &mut TestAppContext, file: &Path) -> VisualTestContext {
    let path = file.to_owned();
    LOOK.set(Some(path));
    open(cx, &disk(), "C:\\x")
}

fn wait(visual: &mut VisualTestContext, ms: u64) {
    visual.executor().advance_clock(Duration::from_millis(ms));
    frame(visual);
}

fn kept(file: &Path) -> Option<Look> {
    std::fs::read(file).ok().map(|bytes| look::parse(&bytes))
}

/// Every choice as nobody has it from the start.
fn all_chosen() -> Choices {
    Choices {
        hidden_parts: ["drives".to_string()].into(),
        hidden_sections: ["wsl".to_string()].into(),
        toolbar: false,
        status_bar: false,
        start_pages: vec![String::new(), "C:\\x".into()],
        habits: Habits {
            hover_selects: true,
            dot_files: false,
            dates: Dates::Universal,
            sizes: Sizes::Decimal,
            all_layouts: true,
            all_columns: true,
            first_layout: FirstLayout::Cards,
            ..Habits::default()
        },
        files_and_folders: true,
        menu_left_out: ["pin".to_string(), "later".to_string()].into(),
        language: Some("tr".into()),
        git: false,
        editor: Some("zed".into()),
        editor_everywhere: true,
        keys: [
            ("SortByName".to_string(), vec!["ctrl-alt-n".to_string()]),
            ("DeleteItem".to_string(), Vec::new()),
        ]
        .into(),
        toolbar_items: Some(
            [(
                "AlwaysVisible".to_string(),
                vec![ToolItem::new(Stands::Command("CutItem".into()))],
            )]
            .into(),
        ),
        filter_bar: true,
        folder_head: true,
        material: choices::Material::ThinAcrylic,
        coloring: choices::Coloring::Own("Night".into()),
        themes: vec![night()],
        section_order: vec!["tags".into(), "of a newer version".into()],
        aliases: Some(vec![glint_model::aliases::Alias {
            name: "work".into(),
            path: "D:\\Work".into(),
        }]),
        shelf: true,
        shelf_button: true,
        tab_actions: false,
        side_tabs: true,
        status_center: false,
        new_tab: choices::NewTab::Picked,
        new_tab_folder: "D:\\Work".into(),
        two_panes: true,
        panes_over: true,
        pdf_tools: true,
        quick_programs: false,
        quick_settings: false,
        quick_bookmarks: true,
        quick_sums: false,
        own_index: true,
        own_index_kept: true,
        same_desktop: false,
        dialog_keys: None,
        pin_groups: vec![choices::PinGroup {
            name: "Work".into(),
            folders: vec!["D:\\Work".into(), "D:\\Mail".into()],
            folded: true,
        }],
    }
}

#[gpui_kit::test]
fn the_look_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("back");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        set_width(cx, px(320.));
        set_row_size(cx, 4);
        fg_views::tab_column::set_width(cx, px(300.));
        set_names_size(5);
        set_cards_size(3);
    });
    press(&mut visual, "ctrl-b");
    press(&mut visual, "ctrl-shift-b");
    let chosen = all_chosen();
    visual.update(|_, cx| choices::change(cx, |choices| choices.clone_from(&chosen)));
    wait(&mut visual, 600);
    let expected = Look {
        sidebar_width: 320.,
        tabs_width: 300.,
        sidebar_open: false,
        row_size: 4,
        names_size: 5,
        cards_size: 3,
        choices: chosen.clone(),
    };
    assert_eq!(kept(&dir.file()), Some(expected.clone()));

    // The next run.
    visual.update(|_, cx| {
        set_width(cx, px(200.));
        set_row_size(cx, 1);
        set_names_size(1);
        set_cards_size(1);
        choices::change(cx, |choices| *choices = Choices::default());
    });
    LOOK.set(Some(dir.file()));
    let mut again = cx.add_empty_window().clone();
    again.update(|_, cx| {
        look::init_at(cx, Some(dir.file()));
        assert_eq!((width(cx), row_size(cx)), (px(320.), 4));
        assert_eq!((names_size(), cards_size()), (5, 3));
        assert_eq!(look::of_start(cx), expected);
        assert_eq!(*choices(cx), chosen);
        assert_eq!(habits(), chosen.habits, "and lists behave so");
    });
    LOOK.set(None);
}

#[gpui_kit::test]
fn a_damaged_file_gives_the_defaults(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("damaged");
    std::fs::write(dir.file(), "{\"sidebar_width\": 3").unwrap();
    let mut visual = open_with(cx, &dir.file());
    assert!(testing::has_id(&mut visual, "fg-sidebar"));
    assert!(testing::has_id(&mut visual, "fg-command-bar"));
    visual.update(|_, cx| assert_eq!((width(cx), row_size(cx)), (px(255.), 2)));
    // One field that makes no sense doesn't take the others with it.
    let half = look::parse(
        br#"{"sidebar_width": "wide", "sidebar_open": false, "row_size": -3, "names_size": "big", "cards_size": 1.5}"#,
    );
    let expected = Look {
        sidebar_open: false,
        ..Look::default()
    };
    assert_eq!(half, expected);
}

/// A theme with one color.
fn night() -> choices::Theme {
    let written = serde_json::json!({ "name": "Night", "dark": { "window": "#80102030" } });
    choices::Theme::read(&written).expect("it has a color")
}

#[test]
fn an_older_file_gives_the_defaults_for_what_it_lacks() {
    let older = look::parse(br#"{"sidebar_width": 300, "sidebar_open": true, "toolbar_shown": true, "row_size": 2}"#);
    assert_eq!(older.sidebar_width.round(), 300.);
    assert_eq!(older.choices, Choices::default());
    assert!(older.choices.status_bar && older.choices.hidden_parts.is_empty());
    assert_eq!(older.choices.hidden_sections, ["library".to_string()].into());
}

#[test]
fn one_bad_value_leaves_the_others() {
    let read = look::parse(
        br#"{"hidden_parts": 7, "hidden_sections": [], "status_bar": "no", "start_pages": ["", 3, "C:\\x"]}"#,
    );
    let expected = Choices {
        hidden_sections: std::collections::BTreeSet::new(),
        start_pages: vec![String::new(), "C:\\x".into()],
        ..Choices::default()
    };
    assert_eq!(read.choices, expected);
}

#[test]
fn habits_are_read_each_on_its_own() {
    let own = fg_import::habits_of_files();
    let read = |text: &str| look::parse(text.as_bytes()).choices.habits;
    assert_eq!(read("{}"), own);
    assert_eq!(read(r#"{"habits": 3}"#), own);
    let some =
        read(r#"{"habits": {"hover_selects": true, "check_boxes": "no", "extensions": false, "sizes": "binary"}}"#);
    let expected = Habits {
        hover_selects: true,
        extensions: false,
        sizes: Sizes::Binary,
        ..own
    };
    assert_eq!(some, expected);
    assert_eq!(
        read(r#"{"habits": {"dates": "moon", "sizes": 4, "first_layout": "moon"}}"#),
        own,
        "a format it doesn't know"
    );
}

#[gpui_kit::test]
fn lists_behave_as_in_files_before_anyone_chose(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _visual = open(cx, &disk(), "C:\\x");
    assert_eq!(habits(), fg_import::habits_of_files());
}

#[gpui_kit::test]
fn a_key_of_a_newer_version_survives_a_write(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("newer");
    std::fs::write(
        dir.file(),
        r#"{"sidebar_width": 300, "later": {"a": [1, "ä"]}, "habits": {"soon": 1}}"#,
    )
    .unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| choices::change(cx, |choices| choices.status_bar = false));
    wait(&mut visual, 600);
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.file()).unwrap()).unwrap();
    assert_eq!(written["later"], serde_json::json!({"a": [1, "\u{e4}"]}));
    assert_eq!(written["habits"]["soon"], 1);
    assert_eq!(written["habits"]["blank_goes_up"], true);
    assert_eq!(
        (&written["status_bar"], &written["sidebar_width"]),
        (&false.into(), &300.0.into())
    );
}

#[gpui_kit::test]
fn a_measured_run_keeps_no_choice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| crate::keep_nothing(false, cx));
    let dir = Dir::new("measured");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| choices::change(cx, |choices| choices.status_bar = false));
    wait(&mut visual, 600);
    visual.update(|_, cx| look::flush(cx));
    assert_eq!(kept(&dir.file()), None);
}

#[gpui_kit::test]
fn the_status_bar_goes_and_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    for shown in [false, true] {
        visual.update(|_, cx| choices::change(cx, |choices| choices.status_bar = shown));
        frame(&mut visual);
        assert_eq!(testing::has_id(&mut visual, ("fg-status", 0usize)), shown);
    }
}

#[gpui_kit::test]
fn values_out_of_range_are_clamped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("range");
    std::fs::write(
        dir.file(),
        r#"{"sidebar_width": 9000, "row_size": 77, "names_size": 0, "cards_size": 77}"#,
    )
    .unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        assert_eq!((row_size(cx), names_size(), cards_size()), (5, 1, 4));
        let wide = width(cx);
        set_width(cx, px(9000.));
        assert_eq!(wide, width(cx), "as wide as it can be dragged");
        assert!(wide < px(1000.));
    });
}

#[gpui_kit::test]
fn a_secondary_window_never_writes_the_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _secondary = secondary::as_secondary(secondary::window_on("C:\\x"));
    let dir = Dir::new("secondary");
    let written = r#"{"sidebar_width": 300}"#;
    std::fs::write(dir.file(), written).unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        assert_eq!(width(cx), px(300.), "it reads it");
        set_width(cx, px(320.));
        choices::change(cx, |choices| choices.start_pages.push("C:\\x".into()));
        set_names_size(5);
        set_cards_size(4);
    });
    wait(&mut visual, 600);
    visual.update(|_, cx| look::flush(cx));
    assert_eq!(std::fs::read_to_string(dir.file()).unwrap(), written);
}

#[gpui_kit::test]
fn dragging_the_edge_writes_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("drag");
    let mut visual = open_with(cx, &dir.file());
    wait(&mut visual, 600);
    assert_eq!(kept(&dir.file()), None, "nothing changed, nothing written");
    for step in 0..10_u8 {
        visual.update(|_, cx| set_width(cx, px(260. + f32::from(step))));
        wait(&mut visual, 200);
        assert_eq!(kept(&dir.file()), None, "not while it is dragged");
    }
    wait(&mut visual, 600);
    assert_eq!(kept(&dir.file()).map(|look| look.sidebar_width), Some(269.));
}

/// Closed within the moment that is waited for: it is written all the same.
#[gpui_kit::test]
fn quitting_writes_what_was_still_waiting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("quit");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| set_width(cx, px(301.)));
    frame(&mut visual);
    visual.update(|_, cx| look::flush(cx));
    assert_eq!(kept(&dir.file()).map(|look| look.sidebar_width), Some(301.));
}

#[test]
fn the_language_is_read_without_the_rest_of_the_file() {
    let dir = Dir::new("language");
    let file = dir.file();
    assert_eq!(look::language_in(&file), None, "there is no file");
    for (text, language) in [
        (r#"{"language": "tr"}"#, Some("tr")),
        (
            r#"{"sidebar_width": "wide", "language": "tr", "habits": 3}"#,
            Some("tr"),
        ),
        (r#"{"language": 3}"#, None),
        (r#"{"language": null}"#, None),
        ("{}", None),
        ("not a file of ours", None),
    ] {
        std::fs::write(&file, text).unwrap();
        assert_eq!(look::language_in(&file).as_deref(), language, "{text}");
    }
}

#[gpui_kit::test]
fn what_a_newer_version_has_in_the_toolbar_stays_in_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("newer");
    let kept =
        r#"{"toolbar_items": {"Tomorrow": [{"CommandCode": "X"}], "AlwaysVisible": [{"CommandCode": "CutItem"}]}}"#;
    std::fs::write(dir.file(), kept).unwrap();
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| set_width(cx, px(320.)));
    wait(&mut visual, 600);
    let text = std::fs::read_to_string(dir.file()).unwrap();
    let read: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(read["sidebar_width"], 320., "it was written again");
    assert_eq!(read["toolbar_items"]["Tomorrow"][0]["CommandCode"], "X");
    assert_eq!(read["toolbar_items"]["AlwaysVisible"][0]["CommandCode"], "CutItem");
}

#[gpui_kit::test]
fn a_later_window_takes_the_keys_and_the_toolbar_of_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        choices::change(cx, |choices| choices.filter_bar = true);
        look::take_over(
            br#"{"keys": {"LayoutGrid": ["f8"]}, "toolbar_items": {"AlwaysVisible": []}, "filter_bar": false}"#,
            cx,
        );
        assert_eq!(choices(cx).keys["LayoutGrid"], ["f8"]);
        assert!(choices(cx).filter_bar, "that is this window's");
        look::take_over(b"{\"keys\": {", cx);
        assert_eq!(choices(cx).keys["LayoutGrid"], ["f8"], "half a file says nothing");
    });
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "fg-tool-CutItem"));
    press(&mut visual, "f8");
    assert_eq!(
        read(&mut visual, |e| e.active_tab().map(|tab| tab.view)),
        Some(ViewMode::Grid)
    );
    visual.update(|_, cx| choices::change(cx, |choices| *choices = Choices::default()));
}

/// A theme of this name with this color for the window.
fn theme(name: &str, color: &str) -> choices::Theme {
    let written = serde_json::json!({ "name": name, "dark": { "window": color } });
    choices::Theme::read(&written).expect("it has a color")
}

fn alias(name: &str) -> glint_model::aliases::Alias {
    glint_model::aliases::Alias {
        name: name.into(),
        path: format!("D:\\{name}"),
    }
}

#[gpui_kit::test]
fn the_look_goes_into_a_settings_file_and_comes_out_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let there = visual.update(|_, cx| {
        choices::change(cx, |choices| {
            choices.themes = vec![theme("Night", "#80102030")];
            choices.coloring = choices::Coloring::Own("Night".into());
            choices.status_bar = false;
            choices.aliases = Some(vec![alias("work")]);
            choices.keys = [("DeleteItem".to_string(), vec!["f8".to_string()])].into();
        });
        (look::export(cx), look::now(cx).choices)
    });
    visual.update(|_, cx| {
        // Another PC, with things of its own.
        choices::change(cx, |choices| {
            *choices = Choices::default();
            choices.shelf = true;
            choices.themes = vec![theme("Night", "#FF000000")];
            choices.aliases = Some(vec![alias("Work"), alias("home")]);
            choices.keys = [("CutItem".to_string(), vec!["f7".to_string()])].into();
        });
        look::import(&there.0, false, cx);
        let now = look::now(cx).choices;
        assert!(!now.status_bar && !now.shelf, "what the file says goes");
        let names: Vec<_> = now.themes.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Night", "Night 2"], "the person's own stays what it was");
        assert_eq!(now.themes[0], theme("Night", "#FF000000"));
        assert_eq!(now.coloring, choices::Coloring::Own("Night 2".into()));
        let names: Vec<_> = now.aliases.iter().flatten().map(|alias| alias.name.as_str()).collect();
        assert_eq!(names, ["Work", "home"]);
        assert_eq!(now.keys.keys().collect::<Vec<_>>(), ["CutItem", "DeleteItem"]);
        // Once more brings nothing twice.
        look::import(&there.0, false, cx);
        let again = look::now(cx).choices;
        assert_eq!((again.themes, again.coloring), (now.themes, now.coloring));

        look::import(&there.0, true, cx);
        assert_eq!(look::now(cx).choices, there.1, "in place of everything here");
    });
}

#[gpui_kit::test]
fn a_look_that_makes_no_sense_changes_nothing_or_what_it_can(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        let before = look::now(cx);
        for given in [
            serde_json::json!("words"),
            serde_json::json!([1, 2]),
            serde_json::json!({}),
        ] {
            look::import(&given, false, cx);
            assert_eq!(look::now(cx), before, "{given}");
        }
        let odd = serde_json::json!({ "row_size": 900, "sidebar_width": -4, "status_bar": "maybe", "keys": 7 });
        look::import(&odd, false, cx);
        let now = look::now(cx);
        assert!(now.sidebar_width >= 100. && now.row_size < 10);
        assert_eq!(now.choices.status_bar, before.choices.status_bar);
    });
}

#[gpui_kit::test]
fn what_a_file_adds_takes_nothing_that_was_made_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let toolbar: fg_import::Toolbar = [("AlwaysVisible".to_string(), Vec::new())].into();
    visual.update(|_, cx| {
        // From a PC where nothing of this was ever changed.
        let untouched = look::export(cx);
        choices::change(cx, |choices| {
            choices.toolbar_items = Some(toolbar.clone());
            choices.section_order = vec!["tags".into()];
            choices.start_pages = vec!["C:\\x".into()];
            choices.keys = [("PasteItem".to_string(), vec!["f7".to_string()])].into();
        });
        look::import(&untouched, false, cx);
        let now = look::now(cx).choices;
        assert_eq!(now.toolbar_items, Some(toolbar.clone()));
        assert_eq!(
            (now.section_order, now.start_pages),
            (vec!["tags".into()], vec!["C:\\x".into()])
        );

        // Nor does one that has its own.
        let other = serde_json::json!({
            "start_pages": ["D:\\"], "keys": { "CopyItem": ["f7"], "CutItem": ["f7", "f8"] },
            "aliases": [{ "name": "work", "path": "D:\\Work" }],
        });
        look::import(&other, false, cx);
        let now = look::now(cx).choices;
        assert_eq!(now.start_pages, ["C:\\x"]);
        let keys: Vec<_> = now
            .keys
            .iter()
            .map(|(id, keys)| (id.as_str(), keys.join(" ")))
            .collect();
        assert_eq!(keys, [("CutItem", "f8".into()), ("PasteItem", "f7".into())]);
        assert!(now.aliases.iter().flatten().any(|alias| alias.name == "work"));
    });
}

#[gpui_kit::test]
fn the_theme_that_a_file_has_on_is_the_one_that_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        choices::change(cx, |choices| {
            choices.themes = vec![theme("Night", "#FF000000")];
            choices.coloring = choices::Coloring::Own("Night".into());
        });
        let themes = serde_json::json!([
            { "name": "Night", "dark": { "window": "#FF111111" } },
            { "name": "Night 2", "dark": { "window": "#FF222222" } },
        ]);
        // It says nothing of which one is on.
        look::import(&serde_json::json!({ "themes": themes }), false, cx);
        assert_eq!(look::now(cx).choices.coloring, choices::Coloring::Own("Night".into()));
        choices::change(cx, |choices| choices.themes.truncate(1));
        let on = choices::Coloring::Own("Night".into()).write();
        look::import(&serde_json::json!({ "themes": themes, "coloring": on }), false, cx);
        let now = look::now(cx).choices;
        assert_eq!(now.coloring.theme(&now.themes).dark, theme("x", "#FF111111").dark);
    });
}

#[gpui_kit::test]
fn a_later_window_has_the_groups_and_the_dialog_keys_of_the_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let file = br#"{"dialog_keys": "", "pin_groups": [{"name": "Work", "folders": ["C:\\x"], "folded": false}]}"#;
    visual.update(|_, cx| {
        look::take_over(file, cx);
        assert_eq!(choices(cx).dialog_keys, None);
        assert_eq!(choices(cx).pin_groups[0].name, "Work");
        assert_eq!(look::changed_groups(cx), None, "the first window has them");
        choices::change(cx, |choices| choices.pin_groups[0].folded = true);
        let change = look::changed_groups(cx).expect("that is news");
        assert_eq!(look::changed_groups(cx), None, "told once");
        // The first window gets it.
        choices::change(cx, |choices| {
            choices.pin_groups.clear();
            choices.status_bar = false;
        });
        look::keep_for_another(&change, cx);
        assert!(choices(cx).pin_groups[0].folded);
        assert!(!choices(cx).status_bar, "nothing else changes");
        look::keep_for_another("{}", cx);
        look::keep_for_another("no json", cx);
        assert_eq!(choices(cx).pin_groups.len(), 1);
        choices::change(cx, |choices| *choices = Choices::default());
    });
}

/// In the tray nothing is drawn, and what a later window changed there would be gone with the app.
#[gpui_kit::test]
fn what_a_later_window_changed_is_written_without_a_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Dir::new("told");
    let mut visual = open_with(cx, &dir.file());
    visual.update(|_, cx| {
        look::keep_for_another(r#"{"pin_groups": [{"name": "Work", "folders": ["C:\\x"]}]}"#, cx);
        look::flush(cx);
    });
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.file()).unwrap()).unwrap();
    assert_eq!(written["pin_groups"][0]["name"], "Work");
    visual.update(|_, cx| choices::change(cx, |choices| *choices = Choices::default()));
}

/// The first window's file comes a little later than what it is told, and has the state from before until then.
#[gpui_kit::test]
fn quick_changes_in_a_later_window_dont_undo_each_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let file = |folded: [bool; 2]| {
        let [a, b] = folded;
        serde_json::json!({ "pin_groups": [
            { "name": "A", "folders": ["C:\\a"], "folded": a }, { "name": "B", "folders": ["C:\\b"], "folded": b }
        ]})
        .to_string()
    };
    let folded = |cx: &App| {
        choices(cx)
            .pin_groups
            .iter()
            .map(|group| group.folded)
            .collect::<Vec<_>>()
    };
    let fold = |at: usize, cx: &mut App| {
        choices::change(cx, |choices| choices.pin_groups[at].folded = true);
        assert!(look::changed_groups(cx).is_some());
    };
    visual.update(|_, cx| {
        look::take_over(file([false, false]).as_bytes(), cx);
        fold(0, cx);
        fold(1, cx);
        look::take_over(file([true, false]).as_bytes(), cx);
        assert_eq!(folded(cx), [true, true], "the file is from before the second");
        look::take_over(file([true, true]).as_bytes(), cx);
        // It has it all, and what comes now is news.
        look::take_over(file([false, true]).as_bytes(), cx);
        assert_eq!(folded(cx), [false, true]);
        assert_eq!(look::changed_groups(cx), None);
        fold(0, cx);
        look::take_over(file([false, false]).as_bytes(), cx);
        assert_eq!(folded(cx), [true, true]);
    });
    // The first window never took it, or another one changed the groups too.
    wait(&mut visual, 6000);
    visual.update(|_, cx| {
        assert_eq!(folded(cx), [false, false]);
        assert_eq!(look::changed_groups(cx), None);
        choices::change(cx, |choices| *choices = Choices::default());
    });
}

#[gpui_kit::test]
fn a_file_with_groups_leaves_those_that_are_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let group = |name: &str| choices::PinGroup {
        name: name.into(),
        folders: vec!["C:\\x".into()],
        folded: false,
    };
    visual.update(|_, cx| {
        let given = serde_json::json!({ "pin_groups": [{ "name": "Theirs", "folders": ["C:\\y"] }] });
        choices::change(cx, |choices| choices.pin_groups = vec![group("Mine")]);
        look::import(&given, false, cx);
        assert_eq!(choices(cx).pin_groups, [group("Mine")]);
        choices::change(cx, |choices| choices.pin_groups.clear());
        look::import(&given, false, cx);
        assert_eq!(choices(cx).pin_groups[0].name, "Theirs");
        choices::change(cx, |choices| *choices = Choices::default());
    });
}

#[gpui_kit::test]
fn the_keys_for_dialogs_are_those_of_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    visual.update(|_, cx| {
        let keys = |chosen: Option<&str>, cx: &mut App| {
            choices::change(cx, |choices| choices.dialog_keys = chosen.map(Into::into));
            crate::dialog_keys(cx)
        };
        assert_eq!(keys(None, cx), (None, false));
        // Ctrl+Alt+G too, but not where that is how a letter is typed.
        let types_a_letter = fg_import::types_with_alt_gr(u32::from(b'G'));
        assert_eq!(keys(Some("Ctrl+G"), cx), (Some((2, 0x47)), !types_a_letter));
        assert_eq!(keys(Some("Ctrl+Shift+J"), cx), (Some((6, 0x4A)), false));
        choices::change(cx, |choices| *choices = Choices::default());
    });
}
