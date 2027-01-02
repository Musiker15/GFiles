//! The columns an app can offer beyond Glint's: what they draw, which the Recycle Bin and a search have, and their heads
//! dragged to another place.

use super::*;
use crate::components::row_facts::{self, fake};
use crate::explorer::Wider;
use glint_model::entries::{Folders, RawEntry};
use glint_model::groups::DateUnit;
use glint_model::habits::{Habits, set_habits};
use glint_model::props::PropId;
use std::sync::Arc;

const MADE: i64 = 1_600_000_000_000;

/// An app offers every column from now on.
fn offer_all() {
    set_habits(Habits {
        all_columns: true,
        ..habits()
    });
}

/// The property that Windows calls `name`, as a column.
fn prop(name: &str) -> ColumnId {
    ColumnId::Property(PropId::new(name).expect("a property"))
}

/// The list of `C:\\x` of [`small_disk`], wide, with an app's columns and `media` to read from.
fn open_all(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, media: &Arc<fake::Media>) -> Ui {
    let source: Arc<dyn row_facts::MediaSource> = media.clone();
    cx.update(|cx| row_facts::init_with(cx, source));
    let mut ui = open(cx, disk, path);
    // Opening sets Glint's own habits.
    offer_all();
    go(&mut ui, path);
    ui.visual.simulate_resize(size(px(1800.), px(700.)));
    ui.frame();
    ui
}

/// The heads after the name, in order as they stand on screen, by the columns' ids.
fn heads(ui: &Ui) -> Vec<ColumnId> {
    ui.list.read_with(&ui.visual, |list, _| {
        let column = |track: &Track| match track {
            Track::Column { id, .. } => Some(*id),
            Track::Name | Track::Where => None,
        };
        list.frame.tracks.iter().filter_map(column).collect()
    })
}

/// The columns kept for the folder shown, or for a search, whether they are drawn or not.
fn chosen(ui: &Ui) -> Vec<ColumnId> {
    ui.explorer
        .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.columns.clone()))
        .unwrap_or_default()
}

fn said(ui: &mut Ui, i: usize) -> String {
    ui.said(i).unwrap_or_default()
}

fn deleted(name: &str, origin: &str) -> FileEntry {
    let raw = RawEntry {
        name: name.into(),
        size: 5,
        modified: MADE,
        attrs: attr::RECYCLED,
        origin: Some(origin.into()),
        ..Default::default()
    };
    with_details(raw, "C:\\$Recycle.Bin")
}

fn bin() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "shell:RecycleBinFolder",
        vec![
            deleted("old.txt", "C:\\Users\\me\\Docs"),
            deleted("older.txt", "D:\\Work"),
        ],
    );
    disk.folder("C:\\x", vec![file("C:\\x", "alpha.txt", 100, MADE)]);
    disk
}

fn go(ui: &mut Ui, path: &str) {
    let there = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    ui.visual.foreground_executor().block_test(there);
    ui.frame();
}

/// Back or Forward.
fn step(ui: &mut Ui, way: fn(&mut Explorer, &mut Context<Explorer>) -> Task<bool>) {
    let there = ui.explorer.update(&mut ui.visual, way);
    ui.visual.foreground_executor().block_test(there);
    ui.frame();
}

fn search(ui: &mut Ui, words: &str) {
    let found = ui
        .explorer
        .update(&mut ui.visual, |e, cx| e.run_find(words, &Wider::default(), cx));
    ui.visual.foreground_executor().block_test(found);
    ui.frame();
}

#[gpui_kit::test]
fn each_new_column_draws_its_value(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let raw = RawEntry {
        name: "report.docx".into(),
        size: 5,
        modified: MADE + 9_000_000_000,
        created: MADE,
        attrs: attr::PINNED,
        ..Default::default()
    };
    disk.folder("C:\\x", vec![with_details(raw, "C:\\x")]);
    let media = fake::Media::with(vec![]);
    media.knows("System.Author", "Authors");
    media.say("C:\\x\\report.docx", "System.Author", "Nour");
    let mut ui = open_all(cx, &disk, "C:\\x", &media);
    let author = prop("System.Author");
    set_columns(
        &mut ui,
        vec![
            ColumnId::Created,
            ColumnId::Path,
            ColumnId::Sync,
            author,
            ColumnId::Size,
        ],
    );
    until(&mut ui, "the author", |ui| said(ui, 0).contains("Nour"));
    let made = glint_model::format::format_date(MADE, None, crate::i18n::language());
    let row = said(&mut ui, 0);
    for says in [
        format!("Date created: {made}"),
        "Path: C:\\x\\report.docx".into(),
        "Authors: Nour".into(),
    ] {
        assert!(row.contains(&says), "{says} in {row}");
    }
    for name in ["Date created", "Path", "Status", "Authors"] {
        assert_eq!(ui.role_of(name), Some(Role::Button), "{name}");
    }
    ui.visual.update(|window, _| {
        for id in ["created", "path", "sync", "System.Author"] {
            assert!(window.try_find((id, 0usize)).is_some(), "{id}");
        }
        // As wide as Windows says, or as the column was dragged.
        let head = window.find(format!("file-list-sort-{:?}", author.def().sort)).bounds();
        assert_eq!(f32::from(head.size.width), 120.);
    });
}

#[gpui_kit::test]
fn the_sync_mark_is_shown_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let raw = RawEntry {
        name: "kept.txt".into(),
        attrs: attr::PINNED,
        ..Default::default()
    };
    disk.folder("C:\\x", vec![with_details(raw, "C:\\x")]);
    let mut ui = open_all(cx, &disk, "C:\\x", &fake::Media::with(vec![]));
    let mark = |ui: &mut Ui| {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            let marks = window.find_all_by_role(Role::Image);
            let marks: Vec<_> = marks
                .iter()
                .filter(|mark| mark.label() == Some("Always available on this device"))
                .map(|mark| mark.bounds().left())
                .collect();
            (marks, window.find("file-list-sort-Name").bounds().right())
        })
    };
    let (beside, name_ends) = mark(&mut ui);
    assert!(beside.len() == 1 && beside[0] < name_ends, "{beside:?}");
    set_columns(&mut ui, vec![ColumnId::Size, ColumnId::Sync]);
    let (alone, name_ends) = mark(&mut ui);
    assert!(alone.len() == 1 && alone[0] > name_ends, "{alone:?}");
}

#[gpui_kit::test]
fn the_bin_has_the_columns_of_files_and_keeps_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &bin(), "C:\\x", &fake::Media::with(vec![]));
    let folders = heads(&ui);
    go(&mut ui, "shell:RecycleBinFolder");
    let usual = [ColumnId::Origin, ColumnId::Deleted, ColumnId::Type, ColumnId::Size];
    assert_eq!(heads(&ui), usual);
    assert_eq!(ui.role_of("Deleted from"), None, "the column of its own says it");
    assert!(said(&mut ui, 0).contains("Original location: C:\\Users\\me\\Docs"));
    // It keeps its own even where the folders share theirs, and they keep theirs.
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.folder.per_folder_views = false));
    ui.frame();
    set_columns(&mut ui, vec![ColumnId::Size, ColumnId::Origin]);
    assert_eq!(heads(&ui), [ColumnId::Size, ColumnId::Origin]);
    go(&mut ui, "C:\\x");
    assert_eq!(heads(&ui), folders);
    go(&mut ui, "shell:RecycleBinFolder");
    assert_eq!(heads(&ui), [ColumnId::Size, ColumnId::Origin]);
}

#[gpui_kit::test]
fn a_search_keeps_its_columns_to_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    let folders = heads(&ui);
    search(&mut ui, "be");
    assert_eq!(heads(&ui), [ColumnId::Path, ColumnId::Modified, ColumnId::Size]);
    assert_eq!(ui.role_of("Folder"), None, "the column of its own says it");
    set_columns(&mut ui, vec![ColumnId::Type, ColumnId::Path]);
    assert_eq!(heads(&ui), [ColumnId::Type, ColumnId::Path]);
    // Into the folder and back again: the results have them still. Another search begins without them.
    let shared = ui.visual.update(|_, cx| state::settings(cx).list_columns.clone());
    assert_eq!(shared, [ColumnId::Modified, ColumnId::Type, ColumnId::Size]);
    step(&mut ui, Explorer::go_back);
    assert_eq!(heads(&ui), folders);
    step(&mut ui, Explorer::go_forward);
    assert_eq!(heads(&ui), [ColumnId::Type, ColumnId::Path]);
    step(&mut ui, Explorer::go_back);
    search(&mut ui, "al");
    assert_eq!(heads(&ui), [ColumnId::Path, ColumnId::Modified, ColumnId::Size]);
}

/// Another folder has nothing to say to where something was deleted from, and little to the path.
#[gpui_kit::test]
fn sorting_the_bin_or_a_search_is_nobody_elses(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for own in [true, false] {
        let mut ui = open_all(cx, &bin(), "shell:RecycleBinFolder", &fake::Media::with(vec![]));
        ui.visual
            .update(|_, cx| state::update(cx, |settings| settings.folder.per_folder_views = own));
        let shared = |ui: &mut Ui| {
            ui.visual.update(|_, cx| {
                let settings = state::settings(cx);
                (settings.sort, settings.grouping())
            })
        };
        let before = shared(&mut ui);
        let by_origin = Sort {
            key: SortKey::Origin,
            desc: true,
        };
        let grouped = GroupBy::Column(ColumnId::Origin);
        ui.explorer.update(&mut ui.visual, |e, cx| {
            e.set_sort(by_origin, cx);
            e.set_group(grouped, cx);
        });
        let now = |ui: &Ui| {
            let tab = |e: &Explorer, _: &App| e.active_tab().map(|t| (t.sort, t.group.by));
            ui.explorer.read_with(&ui.visual, tab).expect("a tab")
        };
        assert_eq!(now(&ui), (by_origin, grouped));
        assert_eq!(shared(&mut ui), before, "each folder its own: {own}");
        go(&mut ui, "C:\\x");
        assert_eq!(now(&ui).0, before.0);
        search(&mut ui, "a");
        let by_path = Sort {
            key: SortKey::Path,
            desc: false,
        };
        let by_folder = GroupBy::Column(ColumnId::Path);
        ui.explorer.update(&mut ui.visual, |e, cx| {
            e.set_sort(by_path, cx);
            e.set_group(by_folder, cx);
        });
        assert_eq!(now(&ui), (by_path, by_folder));
        assert_eq!(shared(&mut ui), before, "each folder its own: {own}");
        step(&mut ui, Explorer::go_back);
        assert_eq!(now(&ui).0, before.0);
        step(&mut ui, Explorer::go_forward);
        assert_eq!(now(&ui), (by_path, by_folder), "the results come back as they were");
        go(&mut ui, "shell:RecycleBinFolder");
        assert_eq!(now(&ui), (by_origin, grouped));
    }
}

#[gpui_kit::test]
fn glints_bin_and_results_stay_as_they_were(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &bin(), "shell:RecycleBinFolder");
    assert_eq!(heads(&ui), [ColumnId::Modified, ColumnId::Size]);
    assert_eq!(ui.role_of("Deleted from"), Some(Role::ColumnHeader));
    go(&mut ui, "C:\\x");
    search(&mut ui, "al");
    assert_eq!(heads(&ui), [ColumnId::Modified, ColumnId::Size]);
    assert_eq!(ui.role_of("Folder"), Some(Role::ColumnHeader));
}

#[gpui_kit::test]
fn a_property_windows_doesnt_know_is_left_out_but_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let media = fake::Media::with(vec![]);
    media.knows("System.Author", "Authors");
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &media);
    let (author, gone) = (prop("System.Author"), prop("Gone.Program.Rating"));
    set_columns(&mut ui, vec![gone, ColumnId::Size, ColumnId::Origin, author]);
    assert_eq!(heads(&ui), [ColumnId::Size, author]);
    // One that is taken out by the header's menu leaves it where it is.
    ui.header_menu(&["Authors"]);
    assert_eq!(
        ui.events().last(),
        Some(&FileListEvent::SetColumns {
            columns: vec![gone, ColumnId::Size, ColumnId::Origin]
        })
    );
    assert_eq!(chosen(&ui), [gone, ColumnId::Size, ColumnId::Origin, author]);
}

/// Drags the head of the column sorted by `key` to `by` pixels from where it is.
fn drag_head(ui: &mut Ui, key: &str, by: f32) {
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find(format!("file-list-sort-{key}")).bounds().center();
        window.drag(head, head + point(px(by), px(0.)), cx);
    });
    ui.frame();
}

fn sorted_by(ui: &Ui) -> Option<SortKey> {
    ui.explorer
        .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort.key))
}

#[gpui_kit::test]
fn dragging_a_head_moves_the_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    let (date, kind, size) = (ColumnId::Modified, ColumnId::Type, ColumnId::Size);
    assert_eq!(heads(&ui), [date, kind, size]);
    drag_head(&mut ui, "Size", -200.);
    assert_eq!(heads(&ui), [date, size, kind]);
    drag_head(&mut ui, "Modified", 900.);
    assert_eq!(heads(&ui), [size, kind, date], "behind them all");
    // Let go over its neighbour's near half, it is where it was.
    drag_head(&mut ui, "Size", 60.);
    assert_eq!(heads(&ui), [size, kind, date]);
    assert_eq!(sorted_by(&ui), Some(SortKey::Name), "a drag is no click");
    // In the Arabic interface the columns run the other way.
    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    drag_head(&mut ui, "Modified", 900.);
    let moved = heads(&ui);
    testing::set_rtl(false);
    assert_eq!(moved, [date, size, kind]);
}

/// Both ends of a quick tap come before the next frame, so nothing over the list has seen the second.
#[gpui_kit::test]
fn a_tap_quicker_than_a_frame_leaves_no_head_held(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    let before = chosen(&ui);
    let modifiers = Modifiers::default();
    let head = ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find("file-list-sort-Size").bounds().center();
        let button = MouseButton::Left;
        let down = MouseDownEvent {
            button,
            position: head,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        let up = MouseUpEvent {
            button,
            position: head,
            modifiers,
            click_count: 1,
        };
        window.dispatch_event(PlatformInput::MouseUp(up), cx);
        head
    });
    ui.frame();
    let away = head - point(px(400.), px(0.));
    ui.visual.simulate_mouse_move(away, None, modifiers);
    ui.frame();
    assert!(
        ui.visual
            .update(|window, _| window.try_find("file-list-landing").is_none())
    );
    ui.visual.simulate_mouse_up(away, MouseButton::Left, modifiers);
    ui.frame();
    assert_eq!(chosen(&ui), before);
}

#[gpui_kit::test]
fn a_click_on_a_head_still_sorts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    ui.visual.update(|window, cx| window.click("file-list-sort-Size", cx));
    ui.frame();
    assert_eq!(sorted_by(&ui), Some(SortKey::Size));
    // A hand that trembles.
    drag_head(&mut ui, "Type", 3.);
    assert_eq!(sorted_by(&ui), Some(SortKey::Type));
    assert_eq!(heads(&ui), [ColumnId::Modified, ColumnId::Type, ColumnId::Size]);
}

#[gpui_kit::test]
fn glints_heads_stay_where_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    drag_head(&mut ui, "Size", -200.);
    assert_eq!(heads(&ui), [ColumnId::Modified, ColumnId::Type, ColumnId::Size]);
}

#[gpui_kit::test]
fn the_headers_menu_offers_every_column_and_gives_the_usual_widths_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    ui.header_menu(&["Date created"]);
    assert_eq!(
        ui.events().last(),
        Some(&FileListEvent::SetColumns {
            columns: vec![ColumnId::Modified, ColumnId::Created, ColumnId::Type, ColumnId::Size]
        })
    );
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.columns.size = Some(200.)));
    ui.header_menu(&["Usual widths"]);
    assert_eq!(ui.visual.update(|_, cx| state::settings(cx).columns.size), None);
}

/// How wide the head of the column sorted by `key` is.
fn width_of(ui: &mut Ui, key: &str) -> f32 {
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(format!("file-list-sort-{key}")).bounds().size.width.into()
    })
}

fn kept(ui: &mut Ui) -> glint_model::store::ColumnWidths {
    ui.visual.update(|_, cx| state::settings(cx).columns.clone())
}

/// A folder with a type much longer than its column, and `more` files of a short one.
fn long_types(more: usize) -> FakeDisk {
    let disk = FakeDisk::new();
    let mut files = vec![file("C:\\x", &format!("a.{}", "w".repeat(24)), 1, MADE)];
    files.extend((0..more).map(|i| file("C:\\x", &format!("b{i:06}.txt"), 1, MADE)));
    disk.folder("C:\\x", files);
    disk.folder("C:\\y", vec![file("C:\\y", "short.md", 1, MADE)]);
    disk
}

#[gpui_kit::test]
fn a_double_click_fits_the_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &long_types(3), "C:\\x", &fake::Media::with(vec![]));
    let (date, kind) = (width_of(&mut ui, "Modified"), width_of(&mut ui, "Type"));
    ui.visual
        .update(|window, cx| window.double_click("file-list-edge-size", cx));
    ui.frame();
    assert!(width_of(&mut ui, "Type") > kind, "wider than {kind}");
    assert_eq!(width_of(&mut ui, "Modified"), date, "not beside the edge");
    let kept = kept(&mut ui);
    assert!(kept.r#type.is_some() && kept.size.is_some() && kept.date.is_none());
}

#[gpui_kit::test]
fn glints_double_click_takes_the_width_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &long_types(3), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.columns.r#type = Some(200.)));
    ui.frame();
    ui.visual
        .update(|window, cx| window.double_click("file-list-edge-size", cx));
    ui.frame();
    assert_eq!(kept(&mut ui).r#type, None);
}

#[gpui_kit::test]
fn the_name_keeps_its_room_beside_a_long_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let far = format!("C:\\x\\{}", "far\\".repeat(60));
    disk.folder("C:\\x", vec![file(&far, "a.txt", 1, MADE)]);
    let mut ui = open_all(cx, &disk, "C:\\x", &fake::Media::with(vec![]));
    ui.visual.simulate_resize(size(px(800.), px(700.)));
    set_columns(&mut ui, vec![ColumnId::Modified, ColumnId::Path, ColumnId::Size]);
    assert_eq!(heads(&ui).len(), 3);
    ui.header_menu(&["Fit all columns"]);
    ui.frame();
    // It gets the room there is: none of the columns goes for it.
    assert_eq!(heads(&ui).len(), 3);
    assert!(kept(&mut ui).path.is_some_and(|path| path > 200. && path < 480.));
    // The room the layout keeps for the name has the gaps between the columns in it.
    assert!(width_of(&mut ui, "Name") >= 10. * 16.);
}

#[gpui_kit::test]
fn a_list_that_gets_narrower_fits_its_columns_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let far = format!("C:\\x\\{}", "far\\".repeat(60));
    disk.folder("C:\\x", vec![file(&far, "a.txt", 1, MADE)]);
    let mut ui = open_all(cx, &disk, "C:\\x", &fake::Media::with(vec![]));
    set_columns(&mut ui, vec![ColumnId::Modified, ColumnId::Path, ColumnId::Size]);
    fit_by_itself(&mut ui);
    assert_eq!(width_of(&mut ui, "Path"), 480., "no wider than a column goes");
    ui.visual.simulate_resize(size(px(800.), px(700.)));
    stand_still(&mut ui);
    stand_still(&mut ui);
    assert_eq!(heads(&ui).len(), 3, "the path is still there");
    let narrow = width_of(&mut ui, "Path");
    assert!(narrow < 480., "{narrow}");
    ui.visual.simulate_resize(size(px(1800.), px(700.)));
    stand_still(&mut ui);
    stand_still(&mut ui);
    assert_eq!(width_of(&mut ui, "Path"), 480.);
}

#[gpui_kit::test]
fn a_hundred_thousand_rows_measure_a_few(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let mut files: Vec<_> = (0..100_000)
        .map(|i| file("C:\\x", &format!("a{i:06}.txt"), 1, MADE))
        .collect();
    files.push(file("C:\\x", &format!("z.{}", "w".repeat(24)), 1, MADE));
    disk.folder("C:\\x", files);
    let mut ui = open_all(cx, &disk, "C:\\x", &fake::Media::with(vec![]));
    let usual = width_of(&mut ui, "Type");
    ui.header_menu(&["Fit all columns"]);
    ui.frame();
    let far = width_of(&mut ui, "Type");
    assert!(far < usual, "the long one is out of sight: {far}");
    // Scrolled to, it counts.
    ui.press("end");
    ui.header_menu(&["Fit all columns"]);
    ui.frame();
    assert!(width_of(&mut ui, "Type") > usual);
}

fn fit_by_itself(ui: &mut Ui) {
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.fit_columns = true));
    stand_still(ui);
}

/// The time the rows must have stood still passes.
fn stand_still(ui: &mut Ui) {
    ui.frame();
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    ui.frame();
}

#[gpui_kit::test]
fn fitting_by_itself_saves_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &long_types(3), "C:\\x", &fake::Media::with(vec![]));
    let usual = width_of(&mut ui, "Type");
    fit_by_itself(&mut ui);
    let long = width_of(&mut ui, "Type");
    assert!(long > usual, "{long}");
    assert_eq!(kept(&mut ui), glint_model::store::ColumnWidths::default());
    // Another folder has its own.
    go(&mut ui, "C:\\y");
    stand_still(&mut ui);
    assert!(width_of(&mut ui, "Type") < long);
    // Switched off, they are as they were.
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.fit_columns = false));
    ui.frame();
    assert_eq!(width_of(&mut ui, "Type"), usual);
}

#[gpui_kit::test]
fn a_dragged_column_stays_while_the_folder_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &long_types(3), "C:\\x", &fake::Media::with(vec![]));
    fit_by_itself(&mut ui);
    let fitted = width_of(&mut ui, "Modified");
    drag_edge(&mut ui, "type", -25.);
    let dragged = width_of(&mut ui, "Type");
    assert_eq!(width_of(&mut ui, "Modified"), fitted - 25.);
    set_columns(
        &mut ui,
        vec![ColumnId::Modified, ColumnId::Created, ColumnId::Type, ColumnId::Size],
    );
    stand_still(&mut ui);
    assert_eq!(width_of(&mut ui, "Type"), dragged);
}

#[gpui_kit::test]
fn a_column_without_text_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    set_columns(&mut ui, vec![ColumnId::Artist, ColumnId::Size]);
    let usual = width_of(&mut ui, "Artist");
    ui.header_menu(&["Fit all columns"]);
    ui.frame();
    assert_eq!(width_of(&mut ui, "Artist"), usual);
    assert_eq!(kept(&mut ui).artist, None);
}

#[gpui_kit::test]
fn the_heads_menu_turns_the_groups_and_shows_a_column_it_sorts_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    set_columns(&mut ui, vec![ColumnId::Type, ColumnId::Size]);
    let arranged = |ui: &Ui| {
        let tab = |e: &Explorer, _: &App| e.active_tab().map(|t| (t.sort, t.folders, t.group));
        ui.explorer.read_with(&ui.visual, tab).expect("a tab")
    };
    ui.header_menu(&["Group by", "More", "Date created"]);
    assert_eq!(arranged(&ui).2.by, GroupBy::Column(ColumnId::Created));
    ui.header_menu(&["Group by", "Month"]);
    ui.header_menu(&["Group by", "Ascending"]);
    let group = arranged(&ui).2;
    assert_eq!((group.unit, group.desc), (DateUnit::Month, Some(false)));
    ui.header_menu(&["Sort by", "Files first"]);
    assert_eq!(arranged(&ui).1, Folders::Last);
    // As a click on its head does: the newest first, and the column shows.
    ui.header_menu(&["Sort by", "More", "Date created"]);
    let sort = arranged(&ui).0;
    assert_eq!((sort.key, sort.desc), (SortKey::Created, true));
    assert_eq!(
        ui.events().last(),
        Some(&FileListEvent::SetColumns {
            columns: vec![ColumnId::Created, ColumnId::Type, ColumnId::Size]
        })
    );
}

/// The columns alone don't ask for the names: a folder can come with such a grouping from an import.
#[gpui_kit::test]
fn a_folder_only_grouped_by_a_property_knows_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let media = fake::Media::with(vec![]);
    media.knows("System.Author", "Authors");
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &media);
    let author = GroupBy::of(prop("System.Author")).expect("a grouping");
    ui.explorer.update(&mut ui.visual, |e, cx| e.set_group(author, cx));
    until(&mut ui, "the names", |ui| {
        ui.list.read_with(&ui.visual, |_, cx| {
            row_facts::column_name(prop("System.Author"), cx) == "Authors"
        })
    });
    ui.header_menu(&["Group by", "More", "Authors"]);
}

/// Right-clicks the head of the column sorted by `key`, and answers what the menu says of moving it.
fn moves_on(ui: &mut Ui, key: &str) -> Vec<String> {
    use crate::components::menus::Node;
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.right_click(format!("file-list-sort-{key}"), cx);
    });
    ui.frame();
    let menu = ui
        .list
        .read_with(&ui.visual, |list, _| list.header_menu_view().cloned())
        .expect("the header's menu opened");
    menu.read_with(&ui.visual, |menu, _| {
        let labels = menu.nodes().iter().filter_map(|node| match node {
            Node::Item(entry) => Some(entry.label.to_string()),
            _ => None,
        });
        labels.filter(|label| label.starts_with("Move ")).collect()
    })
}

#[gpui_kit::test]
fn the_menu_of_a_head_moves_its_column_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    let (date, kind, size) = (ColumnId::Modified, ColumnId::Type, ColumnId::Size);
    assert_eq!(moves_on(&mut ui, "Modified"), ["Move right"]);
    close_menu(&mut ui);
    assert_eq!(moves_on(&mut ui, "Size"), ["Move left"]);
    close_menu(&mut ui);
    assert_eq!(moves_on(&mut ui, "Name"), Vec::<String>::new());
    close_menu(&mut ui);
    assert_eq!(moves_on(&mut ui, "Type"), ["Move left", "Move right"]);
    // It opens on its first row, and Enter is its own, though the list has a shortcut for it.
    ui.press("enter");
    assert_eq!(heads(&ui), [kind, date, size]);
    assert!(
        ui.list
            .read_with(&ui.visual, |list, _| list.header_menu_view().is_none())
    );
    // Nothing was opened, and the list has the keyboard again.
    assert_eq!(ui.selected(), Vec::<String>::new());
    ui.press("end");
    assert_eq!(ui.selected().len(), 1);
    assert_eq!(moves_on(&mut ui, "Type"), ["Move right"]);
    close_menu(&mut ui);
    // Where the interface reads the other way, left is towards the end.
    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    let first = moves_on(&mut ui, "Type");
    ui.press("enter");
    let moved = heads(&ui);
    testing::set_rtl(false);
    assert_eq!(first, ["Move left"]);
    assert_eq!(moved, [date, kind, size]);
}

#[gpui_kit::test]
fn a_column_goes_past_one_that_is_out_of_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &fake::Media::with(vec![]));
    let (date, kind, size) = (ColumnId::Modified, ColumnId::Type, ColumnId::Size);
    // A list this narrow leaves the type out.
    ui.visual.simulate_resize(size_of_window(500.));
    ui.frame();
    ui.frame();
    assert_eq!(heads(&ui), [date, size]);
    moves_on(&mut ui, "Modified");
    ui.press("enter");
    assert_eq!(heads(&ui), [size, date]);
    assert_eq!(chosen(&ui), [kind, size, date]);
}

fn size_of_window(wide: f32) -> Size<Pixels> {
    size(px(wide), px(500.))
}

fn close_menu(ui: &mut Ui) {
    ui.list.update(&mut ui.visual, FileList::close_header_menu);
    ui.frame();
}

/// What an item takes up on the drive, as an app of ours says it.
fn taken() -> ColumnId {
    props::also(props::Own {
        prefix: glint_model::props::ON_DISK,
        known: Vec::new,
        here: |_| true,
        everywhere: true,
        read: |_, _, _| Vec::new(),
    });
    prop(glint_model::props::ON_DISK)
}

#[gpui_kit::test]
fn the_size_on_disk_reads_as_a_size_wherever_an_item_is_listed(cx: &mut TestAppContext) {
    use glint_model::props::{PropOrder, PropValue};
    let _guard = testing::lock();
    let media = fake::Media::with(vec![]);
    media.knows(glint_model::props::ON_DISK, "Size on disk");
    for (name, bytes) in [("alpha.txt", 3 << 20), ("beta.md", 12 << 20)] {
        let value = PropValue {
            text: "".into(),
            order: PropOrder::Bytes(bytes),
        };
        let at = (format!("C:\\x\\{name}"), glint_model::props::ON_DISK);
        media.props.lock().unwrap().insert(at, value);
    }
    let mut ui = open_all(cx, &small_disk(), "C:\\x", &media);
    let taken = taken();
    set_columns(&mut ui, vec![ColumnId::Modified, ColumnId::Size, taken]);
    assert_eq!(heads(&ui), [ColumnId::Modified, ColumnId::Size, taken]);
    until(&mut ui, "the sizes", |ui| {
        let rows: Vec<String> = (0..4).map(|i| said(ui, i)).collect();
        ["3.0 MB", "12 MB"]
            .map(|size| format!("Size on disk: {size}"))
            .iter()
            .all(|says| rows.iter().any(|row| row.contains(says)))
    });
    // The first click puts the biggest first.
    let head = format!("file-list-sort-{:?}", taken.def().sort);
    ui.visual.update(|window, cx| window.click(head, cx));
    ui.frame();
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().unwrap().sort);
    assert!(sort.desc && sort.key == taken.def().sort);
    // A search says it too, where other columns of an app's own say nothing.
    search(&mut ui, "a");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_columns(vec![ColumnId::Size, taken], cx));
    ui.frame();
    assert_eq!(heads(&ui), [ColumnId::Size, taken]);
}
