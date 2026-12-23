//! The settings that are GFiles' own: every row changes what it says and shows what is chosen, wherever it was changed.

use crate::choices::{self, choices};
use crate::layout_menu::row_size;
use crate::settings::{FolderPicker, SettingsPage, SettingsTab, control_id};
use crate::testing::{frame, greyed, open};
use glint_explorer::explorer::fake::FakeDisk;
use glint_explorer::state;
use glint_kit::kit::prelude::{Entity, SharedString, Task, px, size};
use glint_model::columns::ColumnId;
use glint_model::store::Settings;
use glint_views::testing as glint;
use gpui_kit::{App, TestAppContext, VisualTestContext};
use std::path::PathBuf;
use std::rc::Rc;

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

fn cases(page: SettingsPage) -> Vec<Case> {
    match page {
        SettingsPage::General => vec![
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
        ],
        SettingsPage::Appearance => vec![
            (
                "toolbar",
                Do::Turn,
                |cx| choices(cx).toolbar.to_string(),
                "true",
                "false",
            ),
            (
                "status-bar",
                Do::Turn,
                |cx| choices(cx).status_bar.to_string(),
                "true",
                "false",
            ),
        ],
        SettingsPage::Layout => vec![
            turns!("one-layout", folder.per_folder_views, "true", "false"),
            (
                "sort",
                Do::Choose(11, "Size"),
                |cx| of(cx, |s| format!("{:?}", s.sort.key)),
                "Name",
                "Size",
            ),
            turns!("descending", sort.desc, "false", "true"),
            turns!("folders-first", folders_first, "true", "false"),
            (
                "group",
                Do::Choose(4, "Type"),
                |cx| of(cx, |s| format!("{:?}", s.group_by)),
                "None",
                "Type",
            ),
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
        ],
        SettingsPage::Folders => vec![
            turns!("hidden", show_hidden, "false", "true"),
            turns!("thumbnails", preview.list_thumbnails, "true", "false"),
            turns!("stripes", list.stripes, "false", "true"),
            turns!("readme", folder.show_readme, "true", "false"),
        ],
        _ => Vec::new(),
    }
}

#[gpui_kit::test]
fn every_row_changes_its_setting_and_shows_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    for page in SettingsPage::ALL {
        show(&mut visual, &view, page);
        // The cards that fold have no setting of their own.
        let folds: &[&str] = match page {
            SettingsPage::General => &["widgets", "sections"],
            SettingsPage::Layout => &["columns"],
            _ => &[],
        };
        for card in folds {
            let id = SharedString::from(format!("fg-setting-{card}-row"));
            glint::click(&mut visual, id);
            frame(&mut visual);
        }
        let cases = cases(page);
        let mut rows = visual.update(|_, cx| page.own(cx));
        rows.retain(|(key, _)| !folds.contains(&key.as_str()));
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
    press(&mut visual, "one-layout");
    assert!(!own(&mut visual), "one for all");
    press(&mut visual, "one-layout");
    assert!(own(&mut visual));
}

#[gpui_kit::test]
fn switching_the_last_column_off_isnt_offered(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let (mut visual, view) = settings(cx);
    visual.update(|_, cx| state::update(cx, |s| s.list_columns = vec![ColumnId::Type, ColumnId::Size]));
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
