//! The settings that are GFiles' own: every row changes what it says and shows what is chosen, wherever it was changed.

use crate::choices::{self, choices};
use crate::layout_menu::row_size;
use crate::settings::{
    self, DevTools, FolderPicker, InTerminal, InTerminalChoice, NOT_HERE, REPLACED, SettingsPage, SettingsTab, WinE,
    WinEChoice, control_id, found, page_of,
};
use crate::testing::{frame, greyed, open};
use glint_explorer::explorer::fake::FakeDisk;
use glint_explorer::state;
use glint_kit::actions;
use glint_kit::kit::prelude::{Entity, SharedString, Task, px, size};
use glint_model::columns::ColumnId;
use glint_model::store::{Backdrop, Settings};
use glint_views::components::settings::pages::{Page, SEARCH};
use glint_views::components::settings::widgets;
use glint_views::testing as glint;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, ElementId, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The settings in a window high enough for all of a page.
fn settings(cx: &mut TestAppContext) -> (VisualTestContext, Entity<SettingsTab>) {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![]);
    let (mut visual, view) = open(cx, &disk, "C:\\x", false, SettingsTab::new);
    visual.simulate_resize(size(px(1100.), px(3000.)));
    frame(&mut visual);
    (visual, view)
}

fn show(visual: &mut VisualTestContext, view: &Entity<SettingsTab>, page: SettingsPage) {
    visual.update(|window, cx| view.update(cx, |view, cx| view.show(page, None, window, cx)));
    frame(visual);
}

fn press(visual: &mut VisualTestContext, key: &str) {
    glint::click(visual, control_id(key));
    frame(visual);
}

/// Opens the menu of `key` and takes the choice `at` of it.
fn choose(visual: &mut VisualTestContext, key: &str, at: usize) {
    press(visual, key);
    for _ in 0..=at {
        glint::press(visual, "down");
    }
    glint::press(visual, "enter");
    frame(visual);
}

/// What the choice `key` shows.
fn chosen(visual: &mut VisualTestContext, key: &str) -> String {
    let label = glint::by_id(visual, control_id(key))
        .label()
        .unwrap_or_default()
        .to_string();
    label
        .split_once(": ")
        .map(|(_, chosen)| chosen.to_string())
        .unwrap_or_default()
}

/// What someone does to a row.
enum Do {
    Turn,
    /// Takes the choice at this place, which has this name.
    Choose(usize, &'static str),
}

/// A row, what is done to it, and the value it is to change from and to.
type Case = (&'static str, Do, fn(&App) -> String, &'static str, &'static str);

fn of(cx: &App, read: impl Fn(&Settings) -> String) -> String {
    read(state::settings(cx))
}

/// A row that hides something: what is hidden now.
macro_rules! hides {
    ($row:literal, $key:literal, $list:ident) => {
        (
            $row,
            Do::Turn,
            |cx| choices(cx).$list.contains($key).to_string(),
            "false",
            "true",
        )
    };
}

/// A row for something that is hidden to begin with.
macro_rules! shows {
    ($row:literal, $key:literal, $list:ident) => {
        (
            $row,
            Do::Turn,
            |cx| choices(cx).$list.contains($key).to_string(),
            "true",
            "false",
        )
    };
}

/// A row that shows a column.
macro_rules! column {
    ($row:literal, $column:ident, $before:literal, $after:literal) => {
        (
            $row,
            Do::Turn,
            |cx| of(cx, |s| s.list_columns.contains(&ColumnId::$column).to_string()),
            $before,
            $after,
        )
    };
}

/// A row that turns a field of Glint's settings.
macro_rules! turns {
    ($row:literal, $($field:ident).+, $before:literal, $after:literal) => {
        ($row, Do::Turn, |cx| of(cx, |s| s.$($field).+.to_string()), $before, $after)
    };
}

/// A row that turns one of the switches for how lists behave.
macro_rules! habit {
    ($row:literal, $field:ident, $before:literal, $after:literal) => {
        (
            $row,
            Do::Turn,
            |cx| choices(cx).habits.$field.to_string(),
            $before,
            $after,
        )
    };
}

fn folder_cases() -> Vec<Case> {
    vec![
        turns!("hidden", show_hidden, "false", "true"),
        // Greyed out until hidden items show, which the row before sees to.
        habit!("system-files", system_files, "false", "true"),
        habit!("dot-files", dot_files, "true", "false"),
        habit!("extensions", extensions, "true", "false"),
        habit!("warn-extension", warn_extension, "true", "false"),
        habit!("slow-click", slow_click_renames, "true", "false"),
        habit!("recycle-extracted", recycle_extracted, "false", "true"),
        habit!("mark-names", mark_names, "true", "false"),
        (
            "sizes",
            Do::Choose(1, "Binary (1 KiB is 1024 bytes)"),
            |cx| choices(cx).habits.sizes.key().to_string(),
            "windows",
            "binary",
        ),
        turns!("thumbnails", preview.list_thumbnails, "true", "false"),
        turns!("stripes", list.stripes, "false", "true"),
        turns!("readme", folder.show_readme, "true", "false"),
        (
            "folder-head",
            Do::Turn,
            |cx| choices(cx).folder_head.to_string(),
            "false",
            "true",
        ),
        habit!("click-files", click_opens_files, "false", "true"),
        habit!("click-folders", click_opens_folders, "false", "true"),
        habit!("check-boxes", check_boxes, "true", "false"),
        habit!("hover-selects", hover_selects, "false", "true"),
        habit!("blank-goes-up", blank_goes_up, "true", "false"),
        habit!("folders-in-new-tab", folders_in_new_tab, "false", "true"),
        habit!("select-left-folder", select_left_folder, "true", "false"),
    ]
}

fn search_cases() -> Vec<Case> {
    macro_rules! finds {
        ($row:literal, $field:ident, $before:literal, $after:literal) => {
            (
                $row,
                Do::Turn,
                |cx| choices(cx).$field.to_string(),
                $before,
                $after,
            )
        };
    }
    vec![
        finds!("quick-programs", quick_programs, "true", "false"),
        finds!("quick-settings", quick_settings, "true", "false"),
        finds!("quick-bookmarks", quick_bookmarks, "false", "true"),
        finds!("quick-sums", quick_sums, "true", "false"),
    ]
}

#[gpui_kit::test]
fn only_a_portable_copy_offers_to_read_the_drives_itself(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let rows = |visual: &mut VisualTestContext| {
        show(visual, &view, SettingsPage::Search);
        let rows = visual.update(|_, cx| SettingsPage::Search.own(cx));
        let own = rows
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| key.starts_with("own-index"));
        own.collect::<Vec<_>>()
    };
    assert_eq!(rows(&mut visual), [""; 0], "an installed copy has the service");
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    assert_eq!(rows(&mut visual), ["own-index"], "nothing is kept of what isn't read");
    let chosen =
        |visual: &mut VisualTestContext| visual.update(|_, cx| (choices(cx).own_index, choices(cx).own_index_kept));
    assert_eq!(chosen(&mut visual), (false, false), "until someone wants it");
    press(&mut visual, "own-index");
    assert_eq!(
        chosen(&mut visual),
        (true, false),
        "nothing is written down unless that is wanted too"
    );
    assert_eq!(rows(&mut visual), ["own-index", "own-index-kept"]);
    press(&mut visual, "own-index-kept");
    assert_eq!(chosen(&mut visual), (true, true));
}

fn general_cases() -> Vec<Case> {
    vec![
        (
            "language",
            Do::Choose(1, "Deutsch"),
            |cx| format!("{:?}", choices(cx).language),
            "None",
            "Some(\"de\")",
        ),
        (
            "start",
            Do::Choose(0, "Open a new tab"),
            |cx| of(cx, |s| s.startup.restore_tabs.to_string()),
            "true",
            "false",
        ),
        (
            "start-folder",
            Do::Choose(3, "Last folder"),
            |cx| of(cx, |s| format!("{:?}", s.start_folder)),
            "Home",
            "Last",
        ),
        (
            "dates",
            Do::Choose(1, "Relative"),
            |cx| choices(cx).habits.dates.key().to_string(),
            "named",
            "relative",
        ),
        habit!("follow-new-tab", follow_new_tab, "false", "true"),
        (
            "new-tab-opens",
            Do::Choose(1, "The same folder"),
            |cx| choices(cx).new_tab.key().to_string(),
            "home-page",
            "here",
        ),
        habit!("tabs-by-use", tabs_by_use, "false", "true"),
        (
            "two-panes",
            Do::Turn,
            |cx| choices(cx).two_panes.to_string(),
            "false",
            "true",
        ),
        (
            "panes-over",
            Do::Choose(1, "Under the first one"),
            |cx| choices(cx).panes_over.to_string(),
            "false",
            "true",
        ),
        (
            "pdf-tools",
            Do::Turn,
            |cx| choices(cx).pdf_tools.to_string(),
            "false",
            "true",
        ),
        hides!("widget-quick-access", "quick-access", hidden_parts),
        hides!("widget-drives", "drives", hidden_parts),
        hides!("widget-network", "network", hidden_parts),
        hides!("widget-tags", "tags", hidden_parts),
        hides!("widget-recent", "recent", hidden_parts),
        hides!("section-pinned", "pinned", hidden_sections),
        (
            "section-library",
            Do::Turn,
            |cx| choices(cx).hidden_sections.contains("library").to_string(),
            "true",
            "false",
        ),
        hides!("section-drives", "drives", hidden_sections),
        hides!("section-cloud", "cloud", hidden_sections),
        hides!("section-network", "network", hidden_sections),
        hides!("section-wsl", "wsl", hidden_sections),
        hides!("section-tags", "tags", hidden_sections),
        hides!("section-searches", "searches", hidden_sections),
        hides!("menu-copy-path", "copy-path", menu_left_out),
        hides!("menu-pin", "pin", menu_left_out),
        hides!("menu-marks", "marks", menu_left_out),
        hides!("menu-new-tab", "new-tab", menu_left_out),
        hides!("menu-other-pane", "other-pane", menu_left_out),
        hides!("menu-terminal", "terminal", menu_left_out),
        hides!("menu-copy-to", "copy-to", menu_left_out),
        hides!("menu-compress", "compress", menu_left_out),
        hides!("menu-new-window", "new-window", menu_left_out),
        hides!("menu-create-shortcut", "create-shortcut", menu_left_out),
        hides!("menu-folder-with-selection", "folder-with-selection", menu_left_out),
        hides!("menu-duplicate", "duplicate", menu_left_out),
        hides!("menu-pin-to-start", "pin-to-start", menu_left_out),
        shows!("menu-flatten", "flatten", menu_left_out),
        shows!("menu-create-stream", "create-stream", menu_left_out),
        hides!("menu-convert", "convert", menu_left_out),
        hides!("menu-protect", "protect", menu_left_out),
        hides!("menu-packages", "packages", menu_left_out),
        hides!("menu-rules", "rules", menu_left_out),
    ]
}

fn tool_cases() -> Vec<Case> {
    vec![
        ("git", Do::Turn, |cx| choices(cx).git.to_string(), "true", "false"),
        // Before no editor is wanted, which greys it out.
        (
            "editor-places",
            Do::Choose(1, "In every folder"),
            |cx| choices(cx).editor_everywhere.to_string(),
            "false",
            "true",
        ),
        (
            "editor",
            Do::Choose(2, "None"),
            |cx| format!("{:?}", choices(cx).editor),
            "None",
            "Some(\"\")",
        ),
    ]
}

fn appearance_cases() -> Vec<Case> {
    vec![
        (
            "material",
            Do::Choose(2, "Acrylic"),
            |cx| choices(cx).material.key().to_string(),
            "mica-alt",
            "acrylic",
        ),
        (
            "coloring",
            Do::Choose(1, "Yellow gold"),
            |cx| choices(cx).coloring.write(),
            "",
            "\tyellow-gold",
        ),
        (
            "toolbar",
            Do::Turn,
            |cx| choices(cx).toolbar.to_string(),
            "true",
            "false",
        ),
        // Before the bar is off, which greys it out.
        (
            "count",
            Do::Choose(1, "Separate file and folder counts"),
            |cx| choices(cx).files_and_folders.to_string(),
            "false",
            "true",
        ),
        (
            "status-bar",
            Do::Turn,
            |cx| choices(cx).status_bar.to_string(),
            "true",
            "false",
        ),
        (
            "tabs",
            Do::Choose(1, "At the side"),
            |cx| choices(cx).side_tabs.to_string(),
            "false",
            "true",
        ),
        (
            "tab-actions",
            Do::Turn,
            |cx| choices(cx).tab_actions.to_string(),
            "true",
            "false",
        ),
        (
            "shelf-button",
            Do::Turn,
            |cx| choices(cx).shelf_button.to_string(),
            "false",
            "true",
        ),
        (
            "status-center",
            Do::Choose(1, "While something runs"),
            |cx| choices(cx).status_center.to_string(),
            "true",
            "false",
        ),
    ]
}

fn cases(page: SettingsPage) -> Vec<Case> {
    match page {
        SettingsPage::General => general_cases(),
        SettingsPage::Appearance => appearance_cases(),
        SettingsPage::DevTools => tool_cases(),
        SettingsPage::Layout => vec![
            // Before all folders share one, which greys it out.
            (
                "first-layout",
                Do::Choose(3, "Grid"),
                |cx| format!("{:?}", choices(cx).habits.first_layout),
                "Adaptive",
                "Grid",
            ),
            habit!("adaptive-photos", adaptive_photos, "false", "true"),
            turns!("one-layout", folder.per_folder_views, "true", "false"),
            (
                "sort",
                Do::Choose(12, "Size"),
                |cx| of(cx, |s| format!("{:?}", s.sort.key)),
                "Name",
                "Size",
            ),
            turns!("descending", sort.desc, "false", "true"),
            (
                "folders",
                Do::Choose(1, "Files first"),
                |cx| of(cx, |s| format!("{:?}", s.folders())),
                "First",
                "Last",
            ),
            (
                "group",
                Do::Choose(6, "Type"),
                |cx| of(cx, |s| format!("{:?}", s.group_by)),
                "None",
                "Type",
            ),
            (
                "group-order",
                Do::Choose(1, "Ascending"),
                |cx| of(cx, |s| format!("{:?}", s.list.groups_desc)),
                "None",
                "Some(false)",
            ),
            (
                "date-groups",
                Do::Choose(2, "Day"),
                |cx| of(cx, |s| format!("{:?}", s.group_unit)),
                "Year",
                "Day",
            ),
            turns!("fit-columns", list.fit_columns, "false", "true"),
            turns!("keep-columns", list.keep_columns, "false", "true"),
            column!("column-created", Created, "false", "true"),
            column!("column-path", Path, "false", "true"),
            column!("column-sync", Sync, "false", "true"),
            column!("column-modified", Modified, "true", "false"),
            column!("column-taken", Taken, "false", "true"),
            column!("column-type", Type, "true", "false"),
            column!("column-dimensions", Dimensions, "false", "true"),
            column!("column-duration", Duration, "false", "true"),
            column!("column-artist", Artist, "false", "true"),
            column!("column-album", Album, "false", "true"),
            column!("column-label", Label, "false", "true"),
            column!("column-tags", Tags, "false", "true"),
            column!("column-comment", Comment, "false", "true"),
            column!("column-size", Size, "true", "false"),
            (
                "row-height",
                Do::Choose(4, "Extra large"),
                |cx| row_size(cx).to_string(),
                "1",
                "5",
            ),
            turns!("info-pane", preview.show_preview_pane, "true", "false"),
            turns!("windows-previewers", preview.windows_previewers, "true", "false"),
            turns!("preview-edits-text", texts.edited, "false", "true"),
        ],
        SettingsPage::Advanced => vec![(
            "same-desktop",
            Do::Turn,
            |cx| choices(cx).same_desktop.to_string(),
            "true",
            "false",
        )],
        SettingsPage::Folders => folder_cases(),
        SettingsPage::Search => search_cases(),
        _ => Vec::new(),
    }
}

#[gpui_kit::test]
fn every_row_changes_its_setting_and_shows_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let tools = DevTools {
        git: Some(Some("2.56.1".into())),
        editors: vec![("zed", "Zed")],
    };
    visual.update(|_, cx| {
        cx.set_global(tools);
        // A solid window has no material, which greys its row out.
        state::update(cx, |settings| settings.backdrop = Backdrop::Mica);
    });
    for page in SettingsPage::ALL {
        show(&mut visual, &view, page);
        // The cards that fold have no setting of their own.
        let folds: &[&str] = match page {
            SettingsPage::General => &["widgets", "sections", "context-menu"],
            SettingsPage::Layout => &["columns"],
            SettingsPage::Folders => &["one-click", "aliases"],
            SettingsPage::Search => &["quick-finds"],
            _ => &[],
        };
        for card in folds {
            let id = SharedString::from(format!("fg-setting-{card}-row"));
            glint::click(&mut visual, id);
            frame(&mut visual);
        }
        let cases = cases(page);
        let mut rows = visual.update(|_, cx| page.own(cx));
        // Those with a menu are tried on their own, the aliases in `tests::aliases`.
        let menu = |key: &str| key.starts_with("alias-") || ["themes", "quick-search", "dialog-keys"].contains(&key);
        rows.retain(|(key, _)| !folds.contains(&key.as_str()) && !menu(key));
        let mut rows: Vec<String> = rows.into_iter().map(|(key, _)| key).collect();
        let mut tested: Vec<String> = cases.iter().map(|case| case.0.to_string()).collect();
        rows.sort();
        tested.sort();
        assert_eq!(rows, tested, "every row of {page:?} is tried here");
        for (key, act, read, before, after) in cases {
            assert_eq!(visual.update(|_, cx| read(cx)), before, "{key} before");
            let shown = chosen(&mut visual, key);
            let on = glint::by_id(&mut visual, control_id(key)).checked();
            if let Do::Choose(at, name) = act {
                choose(&mut visual, key, at);
                let now = chosen(&mut visual, key);
                assert!(now != shown && now == name, "{key} shows {now}");
            } else {
                press(&mut visual, key);
                let now = glint::by_id(&mut visual, control_id(key)).checked();
                assert_eq!(now, on.map(|on| !on), "{key} shows it");
                assert!(now.is_some(), "{key} is a switch");
            }
            assert_eq!(visual.update(|_, cx| read(cx)), after, "{key} after");
        }
    }
}

#[gpui_kit::test]
fn the_three_places_of_the_folders_are_one_setting(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Layout);
    for (at, name, wanted) in [
        (2, "Files and folders together", (false, false)),
        (1, "Files first", (false, true)),
        (0, "Folders first", (true, false)),
    ] {
        choose(&mut visual, "folders", at);
        assert_eq!(chosen(&mut visual, "folders"), name);
        let kept = visual.update(|_, cx| {
            let settings = state::settings(cx);
            (settings.folders_first, settings.list.files_first)
        });
        assert_eq!(kept, wanted, "{name}");
    }
}

#[gpui_kit::test]
fn a_row_shows_what_changed_elsewhere(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Layout);
    assert_eq!(chosen(&mut visual, "sort"), "Name");
    visual.update(|_, cx| state::update(cx, |s| s.sort.key = glint_model::entries::SortKey::Size));
    frame(&mut visual);
    assert_eq!(chosen(&mut visual, "sort"), "Size");
    // A switch, too: a press turns it from where it is now, and not from where it was when the page opened.
    show(&mut visual, &view, SettingsPage::Appearance);
    visual.update(|_, cx| choices::change(cx, |choices| choices.toolbar = false));
    frame(&mut visual);
    press(&mut visual, "toolbar");
    assert!(visual.update(|_, cx| choices(cx).toolbar));
}

/// The pages that open at the start.
fn pages(visual: &mut VisualTestContext) -> Vec<String> {
    visual.update(|_, cx| choices(cx).start_pages.clone())
}

#[gpui_kit::test]
fn the_folder_of_new_tabs_is_picked(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let picks = |visual: &mut VisualTestContext, folder: Option<&'static str>| {
        visual.update(|_, cx| {
            cx.set_global(FolderPicker(Rc::new(move |_, _| {
                Task::ready(folder.map(PathBuf::from))
            })));
        });
    };
    let kept = |visual: &mut VisualTestContext| visual.update(|_, cx| choices(cx).new_tab_folder.clone());
    show(&mut visual, &view, SettingsPage::General);
    choose(&mut visual, "new-tab-opens", 2);
    picks(&mut visual, Some("C:\\x"));
    press(&mut visual, "new-tab-folder");
    assert_eq!(kept(&mut visual), "C:\\x");
    picks(&mut visual, None);
    press(&mut visual, "new-tab-folder");
    assert_eq!(kept(&mut visual), "C:\\x", "Cancel leaves it");
}

#[gpui_kit::test]
fn start_pages_are_added_and_taken_out(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = settings(cx);
    visual.update(|_, cx| {
        cx.set_global(FolderPicker(Rc::new(|_, _| Task::ready(Some(PathBuf::from("C:\\x"))))));
    });
    assert!(!glint::has_id(&mut visual, control_id("start-add")));
    choose(&mut visual, "start", 2);
    assert_eq!(pages(&mut visual), [""], "the home page to begin with");
    assert!(greyed(&mut visual, control_id("start-page-0")), "the only one stays");
    assert!(
        greyed(&mut visual, control_id("start-folder")),
        "it counts for nothing now"
    );

    choose(&mut visual, "start-add", 2);
    assert_eq!(pages(&mut visual), ["", "C:\\x"]);
    // Twice is once.
    choose(&mut visual, "start-add", 2);
    assert_eq!(pages(&mut visual), ["", "C:\\x"]);

    press(&mut visual, "start-page-0");
    assert_eq!(pages(&mut visual), ["C:\\x"]);

    // Someone who only looks at the other choices has their pages again.
    choose(&mut visual, "start", 0);
    assert_eq!(pages(&mut visual), Vec::<String>::new());
    choose(&mut visual, "start", 2);
    assert_eq!(pages(&mut visual), ["C:\\x"]);

    // Nobody chose a folder.
    visual.update(|_, cx| cx.set_global(FolderPicker(Rc::new(|_, _| Task::ready(None)))));
    choose(&mut visual, "start-add", 2);
    assert_eq!(pages(&mut visual), ["C:\\x"]);
}

#[gpui_kit::test]
fn one_layout_for_all_is_per_folder_views_turned_round(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Layout);
    let own = |visual: &mut VisualTestContext| visual.update(|_, cx| state::settings(cx).folder.per_folder_views);
    assert!(own(&mut visual), "each folder has its own to begin with");
    assert!(!greyed(&mut visual, control_id("first-layout")));
    press(&mut visual, "one-layout");
    assert!(!own(&mut visual), "one for all");
    assert!(greyed(&mut visual, control_id("first-layout")), "no folder is without");
    press(&mut visual, "one-layout");
    assert!(own(&mut visual));
}

#[gpui_kit::test]
fn switching_the_last_column_off_isnt_offered(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.folder.per_folder_views = false;
            s.list_columns = vec![ColumnId::Type, ColumnId::Size];
        });
    });
    show(&mut visual, &view, SettingsPage::Layout);
    glint::click(&mut visual, "fg-setting-columns-row");
    frame(&mut visual);
    assert!(!greyed(&mut visual, control_id("column-type")));
    press(&mut visual, "column-type");
    assert!(greyed(&mut visual, control_id("column-size")), "the last one");
    // Its name doesn't turn it either.
    glint::click(&mut visual, "fg-setting-column-size-row");
    press(&mut visual, "column-size");
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).list_columns.clone()),
        [ColumnId::Size]
    );
    press(&mut visual, "column-type");
    assert!(!greyed(&mut visual, control_id("column-size")));
}

#[test]
fn every_section_of_glint_is_on_one_page_or_replaced_for_a_reason() {
    let ours: Vec<&str> = SettingsPage::ALL
        .iter()
        .flat_map(|page| page.sections())
        .copied()
        .collect();
    for section in Page::ALL.into_iter().flat_map(Page::sections) {
        let pages = ours.iter().filter(|slot| *slot == section).count();
        let reason = REPLACED.iter().find(|(slot, _)| slot == section).map(|(_, why)| *why);
        assert_eq!(
            pages,
            usize::from(reason.is_none()),
            "{section} is on one page, or has a reason: {reason:?}"
        );
        assert!(reason.is_none_or(|why| why.len() > 10), "{section}");
        // Whoever asks for it gets to a page all the same: Glint's overview links to each.
        let page = SettingsPage::of_section(section);
        assert!(page.is_some(), "{section} leads somewhere");
    }
    for (section, _) in REPLACED {
        assert!(Page::of_section(section).is_some(), "Glint has no {section}");
    }
}

#[test]
fn the_overview_isnt_missed() {
    // What it links to are Glint's pages, by their ids or their sections.
    for page in Page::ALL {
        let first = page.sections()[0];
        assert!(SettingsPage::of_section(first).is_some(), "{first}");
    }
    assert_eq!(SettingsPage::of_section("overview"), Some(SettingsPage::General));
}

#[gpui_kit::test]
fn every_row_is_found_by_its_name(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, _) = settings(cx);
    visual.update(|_, cx| {
        for page in SettingsPage::ALL {
            for (key, label) in page.own(cx) {
                let words = settings::words_for(&key).unwrap_or_else(|| panic!("{key} has no words"));
                let english = label.to_lowercase();
                assert!(
                    english.split_whitespace().all(|word| words.contains(word)),
                    "the words of {key} have its English name"
                );
                let hits = found(&label, cx);
                assert!(hits.iter().any(|hit| hit.page == page && hit.label == label), "{label}");
            }
        }
        // Glint's are found by their names, or it is said why not.
        for entry in SEARCH.iter().filter(|entry| !NOT_HERE.contains(&entry.label)) {
            let hits = found(entry.label, cx);
            let label = glint_kit::i18n::translate(entry.label);
            let hit = hits
                .iter()
                .any(|hit| hit.label == label && Some(hit.page) == page_of(entry));
            assert!(hit, "{}", entry.label);
        }
        for label in NOT_HERE {
            assert!(SEARCH.iter().any(|entry| entry.label == *label), "Glint has no {label}");
        }
        // By another word, too, and those called so come first.
        assert_eq!(found("zebra", cx)[0].label, "Stripes in the list");
        assert_eq!(found("thumb list", cx)[0].label, "Thumbnails in the list");
        assert_eq!(found("dark", cx)[0].page, SettingsPage::Appearance);
        for (words, label) in [
            ("files first", "Order of files and folders"),
            ("month day", "Group dates by"),
            ("reverse groups", "Order of the groups"),
            ("auto width", "Fit the columns to what is in them"),
            ("sideways", "Keep all columns"),
        ] {
            assert_eq!(found(words, cx)[0].label, label, "{words}");
        }
        assert_eq!(found("export", cx)[0].page, SettingsPage::Advanced);
        assert_eq!(found("  ", cx), []);
    });
}

/// Types `words` into the search box.
fn search(visual: &mut VisualTestContext, view: &Entity<SettingsTab>, words: &str) {
    visual.update(|window, cx| view.update(cx, |view, cx| view.focus_search(window, cx)));
    for letter in words.chars() {
        visual.update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
    }
    frame(visual);
}

#[gpui_kit::test]
fn a_result_opens_its_page_at_the_row(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    // In a window too low for the page.
    visual.simulate_resize(size(px(1100.), px(400.)));
    frame(&mut visual);
    search(&mut visual, &view, "comment column");
    assert!(
        !glint::has_id(&mut visual, control_id("start")),
        "the results are in place of the page"
    );
    let hit = glint::by_id(&mut visual, ("fg-settings-found", 0_usize));
    assert_eq!(hit.label(), Some("Layout › Columns › Comment"));
    glint::click(&mut visual, ("fg-settings-found", 0_usize));
    for _ in 0..4 {
        frame(&mut visual);
    }
    visual.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.page(), SettingsPage::Layout);
        assert_eq!(view.searched(cx), "", "the search is put away");
    });
    // The card is open, the row is marked and in the window.
    let row = glint::by_id(&mut visual, SharedString::from("fg-setting-column-comment-row")).bounds();
    let body = glint::by_id(&mut visual, "fg-settings-body").bounds();
    let marked = widgets::marked_at().expect("a marked row");
    assert_eq!((marked.top(), marked.bottom()), (row.top(), row.bottom()));
    assert!(
        row.top() >= body.top() && row.bottom() <= body.bottom(),
        "{row:?} in {body:?}"
    );

    // Enter opens the first one: one of Glint's, whose row is marked by its name.
    search(&mut visual, &view, "blur");
    glint::press(&mut visual, "enter");
    for _ in 0..4 {
        frame(&mut visual);
    }
    assert_eq!(visual.update(|_, cx| view.read(cx).page()), SettingsPage::Appearance);
}

/// Each of Glint's settings that a search finds is drawn on the page it says, unless it only shows at times.
#[gpui_kit::test]
fn what_is_found_is_on_its_page(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let mut missing = Vec::new();
    for entry in SEARCH {
        let Some(page) = page_of(entry) else { continue };
        show(&mut visual, &view, page);
        widgets::mark(Some(glint_kit::i18n::translate(entry.label)));
        frame(&mut visual);
        frame(&mut visual);
        if widgets::marked_at().is_none() {
            missing.push(entry.label);
        }
    }
    widgets::mark(None);
    assert_eq!(missing, Vec::<&str>::new());
}

#[gpui_kit::test]
fn nothing_found_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    search(&mut visual, &view, "zzzz");
    let said = glint::by_id(&mut visual, "fg-settings-nothing-found");
    assert_eq!(said.label(), Some("No setting matches “zzzz”"));
    // Enter then opens nothing, and Escape brings the page back.
    glint::press(&mut visual, "enter");
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, "fg-settings-nothing-found"));
    glint::press(&mut visual, "escape");
    frame(&mut visual);
    assert!(glint::has_id(&mut visual, control_id("start")));
}

#[gpui_kit::test]
fn every_command_is_listed_with_its_keys(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    visual.simulate_resize(size(px(1100.), px(12000.)));
    show(&mut visual, &view, SettingsPage::Actions);
    let line = |what: &str| crate::sidebar::id_of("fg-command", what);
    // One frame for all of them.
    visual.update(|window, _| {
        for binding in actions::bindings() {
            assert!(window.try_find(line(binding.what)).is_some(), "{}", binding.what);
        }
    });
    let settings = glint::by_id(&mut visual, line("Settings"));
    assert_eq!(settings.label(), Some("Settings: Ctrl+,"));
}

#[gpui_kit::test]
fn the_columns_can_be_chosen_whether_folders_have_their_own_or_not(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Layout);
    glint::click(&mut visual, "fg-setting-columns-row");
    frame(&mut visual);
    assert!(!greyed(&mut visual, control_id("column-type")));
    press(&mut visual, "one-layout");
    assert!(!greyed(&mut visual, control_id("column-type")));
}

#[gpui_kit::test]
fn system_files_need_hidden_items(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Folders);
    assert!(greyed(&mut visual, control_id("system-files")));
    press(&mut visual, "hidden");
    assert!(!greyed(&mut visual, control_id("system-files")));
    press(&mut visual, "system-files");
    press(&mut visual, "dot-files");
    press(&mut visual, "extensions");
    let now = visual.update(|_, cx| choices(cx).habits);
    assert_eq!((now.system_files, now.dot_files, now.extensions), (true, false, false));
    assert_eq!(glint_model::habits::habits(), now, "and the lists behave so");
}

#[gpui_kit::test]
fn the_row_offers_a_restart_only_when_it_is_due(cx: &mut TestAppContext) {
    static RESTARTS: AtomicUsize = AtomicUsize::new(0);
    let _guard = glint::lock();
    RESTARTS.store(0, Ordering::Relaxed);
    let (mut visual, _) = settings(cx);
    visual.update(|_, cx| {
        cx.set_global(settings::StartAgain(|_, _| {
            RESTARTS.fetch_add(1, Ordering::Relaxed);
        }));
    });
    let due = |visual: &mut VisualTestContext| glint::has_id(visual, control_id("language-restart"));
    let language = |visual: &mut VisualTestContext| visual.update(|_, cx| choices(cx).language.clone());
    assert!(!due(&mut visual));
    // These tests speak English.
    choose(&mut visual, "language", 2);
    assert_eq!(language(&mut visual).as_deref(), Some("en"));
    assert!(!due(&mut visual), "it speaks it already");
    choose(&mut visual, "language", 8);
    assert_eq!(chosen(&mut visual, "language"), "Tiếng Việt");
    assert!(due(&mut visual));
    press(&mut visual, "language-restart");
    assert_eq!(RESTARTS.load(Ordering::Relaxed), 1);
    choose(&mut visual, "language", 0);
    assert_eq!(language(&mut visual), None);
    assert!(!due(&mut visual));
    // One of a later version is Windows' and stays where it is.
    visual.update(|_, cx| choices::change(cx, |choices| choices.language = Some("tlh".into())));
    frame(&mut visual);
    assert_eq!(chosen(&mut visual, "language"), "Same as Windows");
    assert!(!due(&mut visual));
    assert_eq!(language(&mut visual).as_deref(), Some("tlh"));
}

#[gpui_kit::test]
fn the_helper_for_win_e_is_offered_only_where_it_is_needed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Advanced);
    assert!(!glint::has_id(&mut visual, control_id("win-e")));
    visual.update(|_, cx| {
        cx.set_global(WinEChoice {
            choose: |on, _, cx| {
                cx.set_global(WinE {
                    offered: true,
                    on,
                    ..WinE::default()
                });
            },
            look: |cx| {
                cx.set_global(WinE {
                    offered: true,
                    ..WinE::default()
                });
            },
        });
    });
    // Win+E was made the app's meanwhile.
    let rows = view.read_with(&visual, SettingsTab::integration);
    rows.update(&mut visual, |_, cx| cx.notify());
    show(&mut visual, &view, SettingsPage::Advanced);
    press(&mut visual, "win-e");
    assert!(visual.update(|_, cx| cx.global::<WinE>().on));
}

#[gpui_kit::test]
fn the_command_for_the_terminal_is_offered_where_it_can_be(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Advanced);
    assert!(!glint::has_id(&mut visual, control_id("in-terminal")));
    visual.update(|_, cx| {
        cx.set_global(InTerminal {
            offered: true,
            on: false,
        });
        cx.set_global(InTerminalChoice(|on, _, cx| {
            cx.set_global(InTerminal { offered: true, on });
        }));
    });
    let rows = view.read_with(&visual, SettingsTab::integration);
    rows.update(&mut visual, |_, cx| cx.notify());
    show(&mut visual, &view, SettingsPage::Advanced);
    press(&mut visual, "in-terminal");
    assert!(visual.update(|_, cx| cx.global::<InTerminal>().on));
}

#[gpui_kit::test]
fn the_keys_of_quick_search_are_pressed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let key = |cx: &App| state::settings(cx).quick_shortcut.clone();
    show(&mut visual, &view, SettingsPage::Search);
    choose(&mut visual, "quick-search", 0);
    visual.update(|_, cx| assert_eq!(key(cx), None, "off"));
    choose(&mut visual, "quick-search", 1);
    visual.update(|window, cx| crate::quick_keys::open(crate::quick_keys::For::QuickSearch, window, cx));
    frame(&mut visual);
    let press = |visual: &mut VisualTestContext, keys: &str| {
        visual.update(|window, cx| window.press(keys, cx));
        frame(visual);
    };
    press(&mut visual, "shift-j");
    assert!(glint::has_id(&mut visual, "fg-quick-refused"));
    visual.update(|_, cx| assert_eq!(key(cx).as_deref(), Some("Ctrl+Alt+F")));
    press(&mut visual, "ctrl-c");
    visual.update(|_, cx| assert_eq!(key(cx).as_deref(), Some("Ctrl+Alt+F"), "or nobody could copy"));
    press(&mut visual, "ctrl-shift-j");
    visual.update(|_, cx| assert_eq!(key(cx).as_deref(), Some("Ctrl+Shift+J")));
    assert!(!glint::has_id(&mut visual, "fg-quick-keys"), "that was all");
}

/// It names one column, so the list goes by that one alone.
#[gpui_kit::test]
fn a_sort_chosen_there_is_the_only_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    show(&mut visual, &view, SettingsPage::Layout);
    let sort = |key| glint_model::entries::Sort { key, desc: true };
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.then = glint_model::entries::Then::new([sort(glint_model::entries::SortKey::Modified)]);
        });
    });
    choose(&mut visual, "sort", 1);
    let settings = visual.update(|_, cx| state::settings(cx).clone());
    assert_ne!(settings.sort.key, glint_model::entries::SortKey::Name);
    assert!(settings.then.is_empty());
}

#[gpui_kit::test]
fn the_keys_for_dialogs_are_offered_pressed_and_turned_off(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    let key = |visual: &mut VisualTestContext| visual.update(|_, cx| choices(cx).dialog_keys.clone());
    show(&mut visual, &view, SettingsPage::Advanced);
    assert_eq!(key(&mut visual).as_deref(), Some("Ctrl+G"));
    choose(&mut visual, "dialog-keys", 2);
    assert_eq!(key(&mut visual).as_deref(), Some("Ctrl+Alt+G"));
    choose(&mut visual, "dialog-keys", 0);
    assert_eq!(key(&mut visual), None);
    visual.update(|window, cx| crate::quick_keys::open(crate::quick_keys::For::Dialogs, window, cx));
    frame(&mut visual);
    for (keys, then) in [("ctrl-v", None), ("ctrl-shift-j", Some("Ctrl+Shift+J"))] {
        visual.update(|window, cx| window.press(keys, cx));
        frame(&mut visual);
        assert_eq!(key(&mut visual).as_deref(), then, "{keys}");
    }
    visual.update(|_, cx| {
        let quick = state::settings(cx).quick_shortcut.clone();
        assert_eq!(quick, Settings::default().quick_shortcut, "those are others");
    });
}

/// The ids of what is changed, or of the buttons that set it back.
fn changed_ids(visual: &mut VisualTestContext, view: &Entity<SettingsTab>, word: &str) -> Vec<ElementId> {
    let keys = visual.update(|_, cx| view.read(cx).changed_keys(cx));
    keys.iter().map(|key| widgets::id(&[word, key]).into()).collect()
}

/// The names on the page of what is changed, with what each says.
fn listed(visual: &mut VisualTestContext, view: &Entity<SettingsTab>) -> Vec<String> {
    changed_ids(visual, view, "fg-settings-changed")
        .into_iter()
        .map(|id| glint::by_id(visual, id).label().unwrap_or_default().to_string())
        .collect()
}

/// Presses the button that sets the `at`th of them back.
fn set_back(visual: &mut VisualTestContext, view: &Entity<SettingsTab>, at: usize) {
    let id = changed_ids(visual, view, "fg-settings-changed-back").remove(at);
    glint::click(visual, id);
    frame(visual);
}

/// The page of what is changed, once `change` was, with nothing else on it.
fn only_changed(visual: &mut VisualTestContext, view: &Entity<SettingsTab>, change: impl FnOnce(&mut App)) {
    visual.update(|_, cx| {
        state::update(cx, |settings| settings.backdrop = Settings::default().backdrop);
        crate::layout_menu::set_row_size(cx, fg_import::WindowLook::default().row_size);
        change(cx);
    });
    show(visual, view, SettingsPage::Changed);
}

#[gpui_kit::test]
fn what_is_changed_is_listed_goes_back_and_leads_to_its_row(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    visual.update(|_, cx| {
        state::update(cx, |settings| settings.backdrop = Settings::default().backdrop);
        crate::layout_menu::set_row_size(cx, fg_import::WindowLook::default().row_size);
    });
    let before = visual.update(|_, cx| (state::settings(cx).clone(), choices(cx).clone(), row_size(cx)));
    show(&mut visual, &view, SettingsPage::Changed);
    assert_eq!(listed(&mut visual, &view), [""; 0]);
    assert!(glint::has_id(&mut visual, "fg-settings-nothing-changed"));
    let same = visual.update(|_, cx| {
        let now = (state::settings(cx).clone(), choices(cx).clone(), row_size(cx));
        now == before
    });
    assert!(same, "looking at the first settings leaves those here alone");
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.show_hidden = true;
            settings.transfers.limit = 50;
            settings.quick_renames = vec!["My client {n}".into()];
        });
        choices::change(cx, |choices| {
            choices.status_bar = false;
            choices.hidden_parts.insert("recent".into());
            choices.aliases = Some(Vec::new());
        });
    });
    frame(&mut visual);
    let expected = [
        "Widgets › Recent files: Off, originally On",
        "Show status bar: Off, originally On",
        "Show hidden items: On, originally Off",
        "Speed limit: 50 MB/s, originally No limit",
        "Quick renames: 1, originally 3",
        "Folder aliases: Changed, originally Usual",
    ];
    assert_eq!(listed(&mut visual, &view), expected);
    set_back(&mut visual, &view, 3);
    visual.update(|_, cx| assert_eq!(state::settings(cx).transfers.limit, 0));
    set_back(&mut visual, &view, 1);
    visual.update(|_, cx| assert!(choices(cx).status_bar));
    // What someone put together is only gone once they say so.
    set_back(&mut visual, &view, 2);
    visual.update(|_, cx| assert_eq!(state::settings(cx).quick_renames.len(), 1, "asked first"));
    glint::press(&mut visual, "enter");
    frame(&mut visual);
    visual.update(|_, cx| assert_eq!(state::settings(cx).quick_renames, Settings::default().quick_renames));
    let first = changed_ids(&mut visual, &view, "fg-settings-changed").remove(0);
    glint::click(&mut visual, first);
    frame(&mut visual);
    visual.update(|_, cx| assert_eq!(view.read(cx).page(), SettingsPage::General));
    assert!(there_and_marked(&mut visual, "widget-recent"));
}

/// Whether the row `key` is drawn, and marked as the one that was looked for.
fn there_and_marked(visual: &mut VisualTestContext, key: &str) -> bool {
    glint::has_id(visual, control_id(key)) && widgets::marked_at().is_some()
}

#[gpui_kit::test]
fn the_text_for_a_report_has_no_path_and_no_name_of_the_person(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.editor_path = PathBuf::from("C:\\Secret\\edit.exe");
            settings.gallery_folders = vec![PathBuf::from("C:\\Secret\\pictures")];
            settings.exclusions = vec!["Secret".into()];
            settings.quick_folders = vec!["Secret".into()];
        });
        choices::change(cx, |choices| {
            choices.themes = vec![fg_import::Theme {
                name: "Secret".into(),
                light: choices::Coloring::Usual.theme(&[]).light,
                dark: choices::Coloring::Usual.theme(&[]).dark,
            }];
            choices.coloring = choices::Coloring::Own("Secret".into());
            choices.start_pages = vec!["C:\\Secret".into()];
            choices.new_tab = choices::NewTab::Picked;
            choices.new_tab_folder = "C:\\Secret".into();
            choices.keys.insert("Secret".into(), vec!["ctrl-j".into()]);
            choices.aliases = Some(vec![glint_model::aliases::Alias {
                name: "Secret".into(),
                path: "C:\\Secret".into(),
            }]);
        });
    });
    show(&mut visual, &view, SettingsPage::Changed);
    glint::click(&mut visual, "fg-settings-changed-copy");
    frame(&mut visual);
    let text = visual.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    let text = text.expect("something was copied");
    assert!(!text.contains("Secret") && !text.contains(":\\"), "{text}");
    for line in [
        "- Appearance › Colors of the window: one of my own (originally Usual)",
        "- Search › Open files with: A program of your own (originally None)",
    ] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

#[gpui_kit::test]
fn the_programs_left_to_windows_are_only_forgotten_once_asked(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    only_changed(&mut visual, &view, |cx| {
        state::update(cx, |settings| settings.file_dialogs.leave_to_windows("cad.exe"));
    });
    assert_eq!(
        listed(&mut visual, &view),
        ["Programs that keep Windows' dialogs: 1, originally None"]
    );
    let left =
        |visual: &mut VisualTestContext| visual.update(|_, cx| state::settings(cx).file_dialogs.left_to_windows.len());
    set_back(&mut visual, &view, 0);
    assert_eq!(left(&mut visual), 1, "asked first");
    glint::press(&mut visual, "enter");
    frame(&mut visual);
    assert_eq!(left(&mut visual), 0);
    assert!(glint::has_id(&mut visual, "fg-settings-nothing-changed"));
}

#[gpui_kit::test]
fn what_someone_put_together_only_goes_once_asked(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    only_changed(&mut visual, &view, |cx| {
        choices::change(cx, |choices| {
            choices.keys.insert("LayoutGrid".into(), vec!["f8".into()]);
            choices.toolbar_items = Some(choices::Choices::default().toolbar_items.unwrap_or_default());
            choices.section_order = vec!["cloud".into()];
            choices.aliases = Some(Vec::new());
        });
    });
    let before = visual.update(|_, cx| choices(cx).clone());
    let all = listed(&mut visual, &view).len();
    assert_eq!(all, 4);
    for at in 0..all {
        set_back(&mut visual, &view, at);
        glint::press(&mut visual, "escape");
        frame(&mut visual);
    }
    let after = visual.update(|_, cx| choices(cx).clone());
    assert!(after == before, "no was the answer each time");
}

#[gpui_kit::test]
fn what_has_no_name_or_only_comes_with_another_is_listed_too(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let (mut visual, view) = settings(cx);
    visual.update(|_, cx| {
        cx.set_global(InTerminal {
            offered: true,
            on: true,
        });
        cx.set_global(InTerminalChoice(|on, _, cx| {
            cx.set_global(InTerminal { offered: true, on });
        }));
    });
    only_changed(&mut visual, &view, |cx| {
        choices::change(cx, |choices| {
            // It isn't installed.
            choices.editor = Some("zed".into());
            choices.own_index = true;
            choices.own_index_kept = true;
        });
    });
    let all = listed(&mut visual, &view);
    let has = |word: &str| all.iter().filter(|one| one.contains(word)).count();
    assert_eq!(
        has("Code editor for folders: Changed, originally The first one found"),
        1,
        "{all:?}"
    );
    assert_eq!(has("in the terminal: On, originally Off"), 1, "{all:?}");
    assert_eq!(has("Keep it for the next start: On, originally Off"), 1, "{all:?}");
    let at = all
        .iter()
        .position(|one| one.contains("in the terminal"))
        .expect("listed");
    set_back(&mut visual, &view, at);
    assert!(!visual.update(|_, cx| cx.global::<InTerminal>().on));
}

#[gpui_kit::test]
fn each_line_says_which_setting_it_is(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    only_changed(&mut visual, &view, |cx| {
        state::update(cx, |settings| {
            settings.file_ops.confirm_delete ^= true;
            settings.cleanup.confirm_before_recycle ^= true;
            settings.max_history_items += 1;
        });
    });
    let all = listed(&mut visual, &view);
    let names: Vec<_> = all.iter().filter_map(|one| Some(one.split_once(": ")?.0)).collect();
    assert_eq!(
        names,
        [
            "Search history › Keep up to",
            "Ask before moving to the Recycle Bin",
            "Clean up › Ask before moving to the Recycle Bin",
        ]
    );
}

#[gpui_kit::test]
fn a_double_click_or_a_second_enter_sets_one_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    only_changed(&mut visual, &view, |cx| {
        choices::change(cx, |choices| {
            choices.status_bar = false;
            choices.git = false;
            choices.tab_actions = false;
        });
    });
    assert_eq!(listed(&mut visual, &view).len(), 3);
    let first = changed_ids(&mut visual, &view, "fg-settings-changed-back").remove(0);
    let at = glint::by_id(&mut visual, first).bounds().center();
    for click_count in [1, 2] {
        visual.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            click_count,
            ..MouseDownEvent::default()
        });
        visual.simulate_event(MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            click_count,
            ..MouseUpEvent::default()
        });
        frame(&mut visual);
    }
    assert_eq!(
        listed(&mut visual, &view).len(),
        2,
        "the next one is under the pointer by then"
    );
    // By the keyboard: from the top of the page over the button that copies and the first one's words.
    for key in ["tab", "tab", "tab", "enter", "enter"] {
        glint::press(&mut visual, key);
        frame(&mut visual);
    }
    assert_eq!(listed(&mut visual, &view).len(), 1);
}
