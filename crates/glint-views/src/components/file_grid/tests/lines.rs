//! The layout of names: a small picture and a name in one line, down one column and on in the next.

use super::*;
use glint_model::grid::{NAMES_SIZES, set_names_size};
use glint_model::habits::{Habits, set_habits};

fn names(env: &mut Env) {
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_view(ViewMode::Names, None, cx));
    env.visual.run_until_parked();
    env.frame();
    env.frame();
}

fn spot(env: &mut Env, id: (&'static str, usize)) -> Bounds<Pixels> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

fn per_line(env: &Env) -> usize {
    env.grid
        .read_with(&env.visual, |grid, _| grid.metrics.expect("drawn").cols)
}

#[gpui_kit::test]
fn the_list_runs_down_and_then_across(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(60), plain());
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        names(&mut env);
        let lines = per_line(&env);
        assert!((2..64).contains(&lines), "{lines} to a column");
        let tile = |env: &mut Env, i| spot(env, ("file-grid-tile", i));
        let (first, below, beside) = (tile(&mut env, 0), tile(&mut env, 1), tile(&mut env, lines));
        assert_eq!(f32::from(below.top() - first.top()), 32., "Files' usual line");
        assert_eq!(below.left(), first.left());
        assert_eq!(beside.top(), first.top());
        let step = f32::from(beside.left() - first.left());
        assert_eq!(step, if rtl { -260. } else { 260. });
        // The picture stands before the name, in one line with it.
        let picture = spot(&mut env, ("file-grid-picture", 0));
        let name = spot(&mut env, ("file-grid-name", 0));
        assert!(
            (picture.center().y - name.center().y).abs() < px(1.),
            "{picture:?} {name:?}"
        );
        assert_eq!(picture.left() < name.left(), !rtl);
        assert!(name.is_contained_within(&first), "{name:?} in {first:?}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn up_and_down_follow_the_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(60), plain());
    names(&mut env);
    let lines = per_line(&env);
    let rows = env.explorer.read_with(&env.visual, |e, _| {
        let rows = &e.pane_tab(0).expect("a tab").rows;
        rows.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>()
    });
    env.click(0);
    for (key, at) in [
        ("down", 1),
        ("right", lines + 1),
        ("up", lines),
        ("up", lines - 1),
        ("down", lines),
        ("left", 0),
    ] {
        env.press(key);
        assert_eq!(env.focus().as_deref(), Some(rows[at].as_str()), "{key}");
    }
}

#[gpui_kit::test]
fn every_size_has_its_line_and_only_the_largest_shows_what_is_in_a_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(4), plain());
    names(&mut env);
    for (size, line) in (1..=NAMES_SIZES).zip([24., 32., 36., 40., 44.]) {
        set_names_size(size);
        env.grid.update(&mut env.visual, |_, cx| cx.notify());
        env.frame();
        let (first, below) = (
            spot(&mut env, ("file-grid-tile", 0)),
            spot(&mut env, ("file-grid-tile", 1)),
        );
        assert_eq!(f32::from(below.top() - first.top()), line, "size {size}");
        let side = env.thumb();
        assert_eq!(
            crate::components::file_grid::names::pictured(side, 16.),
            size == NAMES_SIZES,
            "size {size}: {side}"
        );
    }
}

#[gpui_kit::test]
fn names_have_no_zoom_and_leave_the_tiles_their_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(4), plain());
    let size = env.tile_size();
    names(&mut env);
    env.act(&GridLarger);
    env.wheel(3., Modifiers::control());
    env.pinch(0.6);
    assert_eq!(env.tile_size(), size);
}

#[gpui_kit::test]
fn a_box_takes_the_pictures_place_on_a_selected_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(4), plain());
    set_habits(Habits {
        check_boxes: true,
        ..Habits::GLINT
    });
    names(&mut env);
    // Until the pointer is on it, a line that isn't selected shows its picture.
    for (tile, selected) in [(2, 1), (3, 2)] {
        let picture = spot(&mut env, ("file-grid-picture", tile));
        env.visual.update(|window, cx| {
            window.pointer_move(picture.center(), None, cx);
            window.render_frame(cx);
        });
        assert_eq!(spot(&mut env, ("file-grid-check", tile)), picture);
        env.visual
            .update(|window, cx| window.click(("file-grid-check", tile), cx));
        env.visual.run_until_parked();
        assert_eq!(env.selected().len(), selected, "a box adds to what is selected");
    }
}
