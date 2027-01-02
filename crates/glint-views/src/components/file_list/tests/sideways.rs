//! A list that keeps all of its columns and scrolls sideways where they don't fit.

use super::*;
use crate::i18n;
use glint_model::habits::{Habits, habits, set_habits};

/// The list with all its columns kept, in a window so `wide`.
fn kept(cx: &mut TestAppContext, wide: f32) -> Ui {
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.keep_columns = true));
    ui.visual.simulate_resize(size(px(wide), px(500.)));
    ui.frame();
    ui.frame();
    ui
}

/// Where the head of the column that sorts by `key` begins, from the start of the line, and how wide it is.
fn head(ui: &mut Ui, key: &str) -> (f32, f32) {
    let area = ui.area();
    let id = format!("file-list-sort-{key}");
    let head = ui.visual.update(|window, _| window.find(id).bounds());
    let begin = if i18n::is_rtl() {
        area.right() - head.right()
    } else {
        head.left() - area.left()
    };
    (f32::from(begin), f32::from(head.size.width))
}

fn past(ui: &Ui) -> f32 {
    ui.list.read_with(&ui.visual, |list, _| list.sideways.past())
}

/// How far the columns can go in the frame that is shown.
fn most(ui: &mut Ui) -> f32 {
    let across = ui.frame_of().across.expect("not all fit");
    f32::from(across.past + across.to_come())
}

/// The wheel turned over `at`, so many lines to each side, with `modifiers` held.
fn wheel(ui: &mut Ui, at: Point<Pixels>, lines: (f32, f32), modifiers: Modifiers) {
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let event = ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(lines.0, lines.1)),
            modifiers,
            ..Default::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
    ui.frame();
}

#[gpui_kit::test]
fn a_list_too_narrow_leaves_columns_out_until_they_are_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.simulate_resize(size(px(420.), px(500.)));
    ui.frame();
    ui.frame();
    assert!(!testing::has_id(&mut ui.visual, "file-list-sort-Type"));
    assert!(!testing::has_id(&mut ui.visual, "file-list-sideways"));
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.keep_columns = true));
    ui.frame();
    for key in ["Modified", "Type", "Size"] {
        assert!(
            testing::has_id(&mut ui.visual, SharedString::from(format!("file-list-sort-{key}"))),
            "{key}"
        );
    }
    assert!(testing::has_id(&mut ui.visual, "file-list-sideways"));
    // With room for all of them it is the list it always was.
    ui.visual.simulate_resize(size(px(1200.), px(500.)));
    ui.frame();
    ui.frame();
    assert_eq!(ui.frame_of().across, None);
    assert!(!testing::has_id(&mut ui.visual, "file-list-sideways"));
}

#[gpui_kit::test]
fn the_columns_go_past_the_names_which_stay(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    for is_mirrored in [false, true] {
        testing::set_rtl(is_mirrored);
        ui.list.update(&mut ui.visual, |list, cx| {
            list.sideways.to(0.);
            cx.notify();
        });
        ui.frame();
        let (name, date) = (head(&mut ui, "Name"), head(&mut ui, "Modified"));
        assert_eq!(date.1, 152., "as wide as in any list: 9.5rem");
        let at = ui.area().center();
        // The other way there is nothing.
        let on = if is_mirrored { 1. } else { -1. };
        wheel(&mut ui, at, (-on, 0.), shift());
        assert_eq!(past(&ui), 0.);
        wheel(&mut ui, at, (on * 3., 0.), shift());
        assert!((past(&ui) - 100.).abs() < 0.1, "{}", past(&ui));
        assert_eq!(head(&mut ui, "Name"), name, "mirrored: {is_mirrored}");
        assert!((head(&mut ui, "Modified").0 - (date.0 - 100.)).abs() < 1.);
        // Over the header too, and as far as there is something.
        let heading = testing::bounds_of(&mut ui.visual, "file-list-header").center();
        wheel(&mut ui, heading, (on * 90., 0.), Modifiers::default());
        let most = most(&mut ui);
        assert!(most > 100. && (past(&ui) - most).abs() < 0.1);
        let (size, wide) = (head(&mut ui, "Size"), f32::from(ui.area().size.width));
        assert!(
            (size.0 + size.1 - (wide - 12.)).abs() < 1.,
            "the last ends where it does in any list"
        );
        assert_eq!(ui.selected(), Vec::<String>::new());
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn left_and_right_go_from_column_to_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    ui.click(1);
    ui.focus();
    ui.press("right");
    assert!((past(&ui) - 164.).abs() < 0.1, "past the date: {}", past(&ui));
    ui.press("left");
    assert_eq!(past(&ui), 0.);
    ui.press("ctrl-right");
    assert!(past(&ui) > 100.);
    assert_eq!(ui.selected().len(), 1, "the selection stays");
    ui.press("ctrl-left");
    assert_eq!(past(&ui), 0.);
}

#[gpui_kit::test]
fn an_edge_widens_the_column_that_ends_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 500.);
    let [name, date, kind] = ["Name", "Modified", "Type"].map(|key| head(&mut ui, key));
    // The one before the type: the date is wider, the type goes on by as much and is as wide as it was.
    drag_edge(&mut ui, "type", 30.);
    assert_eq!(head(&mut ui, "Modified"), (date.0, date.1 + 30.));
    assert_eq!(head(&mut ui, "Type"), (kind.0 + 30., kind.1));
    let kept = ui.visual.update(|_, cx| state::settings(cx).columns.date);
    assert_eq!(kept, Some(182.));
    // The first is the names' own.
    drag_edge(&mut ui, "modified", -24.);
    assert_eq!(head(&mut ui, "Name"), (name.0, name.1 - 24.));
    assert_eq!(head(&mut ui, "Modified"), (date.0 - 24., date.1 + 30.));
    // And the last column has one at its end.
    ui.list.update(&mut ui.visual, |list, cx| {
        list.sideways.to(9000.);
        cx.notify();
    });
    ui.frame();
    let size = head(&mut ui, "Size").1;
    drag_edge(&mut ui, "end", -20.);
    assert_eq!(head(&mut ui, "Size").1, size - 20.);
}

#[gpui_kit::test]
fn a_row_is_hit_and_renamed_wherever_the_columns_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    ui.list.update(&mut ui.visual, |list, cx| {
        list.sideways.to(120.);
        cx.notify();
    });
    ui.frame();
    ui.click(1);
    assert_eq!(ui.selected(), ["alpha.txt"]);
    // The frame selects by where the pointer is, not by where the columns went.
    let area = ui.area();
    let from = point(area.right() - px(30.), area.top() + px(200.));
    ui.down(from);
    ui.drag_to(point(area.left() + px(200.), area.top() + px(48.)));
    ui.up(point(area.left() + px(200.), area.top() + px(48.)));
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png", "beta.md"]);
    // The box is in the names' cell: nothing moves.
    let name = head(&mut ui, "Name");
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.frame();
    assert_eq!((head(&mut ui, "Name"), past(&ui)), (name, 120.));
    ui.press("right");
    assert_eq!(past(&ui), 120., "the arrows are the box's");
}

/// Presses the head that sorts by `key`, and drags it to `along` from the start of the line.
fn take_head(ui: &mut Ui, key: &str, along: f32) -> Point<Pixels> {
    let area = ui.area();
    let from = ui.visual.update(|window, _| {
        let id = format!("file-list-sort-{key}");
        window.find(id).bounds().center()
    });
    let to = point(area.left() + px(along), from.y);
    ui.down(from);
    ui.drag_to(to);
    to
}

fn columns_of(ui: &Ui) -> Vec<ColumnId> {
    ui.explorer
        .read_with(&ui.visual, |e, _| e.active_tab().expect("a tab").columns.clone())
}

#[gpui_kit::test]
fn the_names_are_as_wide_as_dragged_wherever_the_columns_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    for is_mirrored in [false, true] {
        testing::set_rtl(is_mirrored);
        for past in [0., 90.] {
            ui.list.update(&mut ui.visual, |list, cx| {
                list.sideways.to(past);
                cx.notify();
            });
            ui.frame();
            let name = head(&mut ui, "Name").1;
            drag_edge(&mut ui, "modified", if is_mirrored { 20. } else { -20. });
            assert_eq!(head(&mut ui, "Name").1, name - 20., "{past} mirrored: {is_mirrored}");
        }
        ui.visual
            .update(|_, cx| state::update(cx, |settings| settings.columns.name = None));
        ui.frame();
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_head_is_dragged_past_what_is_out_of_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    // Opening sets Glint's own habits.
    set_habits(Habits {
        all_columns: true,
        ..habits()
    });
    ui.frame();
    let (date, kind, size) = (ColumnId::Modified, ColumnId::Type, ColumnId::Size);
    assert_eq!(columns_of(&ui), [date, kind, size]);
    // At the far end the others come, until the last is there, with the line in sight.
    let end = f32::from(ui.area().size.width) - 14.;
    let at = take_head(&mut ui, "Modified", end);
    for _ in 0..80 {
        // The pointer rests there.
        ui.visual.update(Window::simulate_next_frame);
        ui.frame();
    }
    assert!((past(&ui) - most(&mut ui)).abs() < 0.1, "{}", past(&ui));
    let line = testing::bounds_of(&mut ui.visual, "file-list-landing");
    assert!(
        line.right() <= ui.area().right() && line.size.width == px(2.),
        "{line:?}"
    );
    ui.up(at);
    assert_eq!(columns_of(&ui), [kind, size, date]);
    // On the names it is the first, however far they are scrolled.
    assert!(past(&ui) > 0.);
    let at = take_head(&mut ui, "Modified", 40.);
    ui.up(at);
    assert_eq!(columns_of(&ui), [date, kind, size]);
}

#[gpui_kit::test]
fn a_tree_has_the_arrows_for_its_folders_and_the_columns_view_keeps_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    let view = |ui: &mut Ui, view| {
        ui.explorer.update(&mut ui.visual, |e, cx| e.set_view(view, None, cx));
        ui.frame();
        ui.frame();
    };
    view(&mut ui, ViewMode::Tree);
    ui.click(0);
    ui.focus();
    ui.press("right");
    assert_eq!(past(&ui), 0., "it opens the folder");
    ui.press("ctrl-right");
    assert!(past(&ui) > 100.);
    view(&mut ui, ViewMode::Columns);
    assert_eq!(ui.frame_of().across, None);
}
