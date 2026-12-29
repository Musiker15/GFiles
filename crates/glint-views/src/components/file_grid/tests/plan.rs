//! The grid draws from a plan of where its tiles lie: only what is seen is built, and the keys, the wheel and a window
//! that narrows go by it, in rows and in columns.

use super::*;
use glint_model::tiles::Flow;

/// Shows the layout whose tiles run like `flow`.
fn run(env: &mut Env, flow: Flow) {
    let view = if flow == Flow::Down {
        ViewMode::Names
    } else {
        ViewMode::Grid
    };
    env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
    env.frame();
    env.visual.run_until_parked();
    env.frame();
}

fn along(env: &Env) -> f32 {
    env.grid.read_with(&env.visual, |grid, _| grid.scroll_top())
}

/// The body, and the tile where it is drawn: nothing when it isn't built.
fn drawn(env: &mut Env, tile: usize) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        let body = window.find("file-grid-body").bounds();
        let tile = window.try_find(("file-grid-tile", tile)).map(|tile| tile.bounds());
        (body, tile)
    })
}

fn assert_in_view(env: &mut Env, tile: usize, when: &str) {
    let (body, spot) = drawn(env, tile);
    let spot = spot.unwrap_or_else(|| panic!("{when}: tile {tile} isn't built"));
    let grown = body.dilate(px(1.));
    assert!(
        grown.contains(&spot.origin) && grown.contains(&spot.bottom_right()),
        "{when}: tile {tile} at {spot:?} in {body:?}"
    );
}

#[gpui_kit::test]
fn only_the_tiles_in_view_are_built(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(100_000 - 4), plain());
    for flow in [Flow::Across, Flow::Down] {
        run(&mut env, flow);
        for to in [0., 50_000., 1e9] {
            env.grid.update(&mut env.visual, |grid, cx| {
                grid.set_scroll_top(to);
                cx.notify();
            });
            let built = env.tile_names().len();
            assert!((10..400).contains(&built), "{flow:?} at {to}: {built} tiles");
        }
        assert_in_view(&mut env, 99_999, "at the end");
    }
}

#[gpui_kit::test]
fn end_and_home_bring_the_focus_into_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        for flow in [Flow::Across, Flow::Down] {
            run(&mut env, flow);
            env.click(1);
            env.press("end");
            assert_in_view(&mut env, 603, "End");
            assert!(along(&env) > 0.);
            // A step back stays where it is: the tile before is in view already.
            let end = along(&env);
            env.press("up");
            env.frame();
            assert!((along(&env) - end).abs() < 0.5, "{flow:?}");
            env.press("home");
            assert_in_view(&mut env, 0, "Home");
            assert!(along(&env).abs() < 0.5, "{flow:?}: {}", along(&env));
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_wheel_scrolls_a_plan_that_runs_down_sideways(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    env.visual.update(|_, cx| cx.set_reduce_motion(true));
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        run(&mut env, Flow::Down);
        assert!(along(&env).abs() < 0.5, "at its start: {}", along(&env));
        let (_, before) = drawn(&mut env, 0);
        env.wheel(-3., Modifiers::default());
        let gone = along(&env);
        assert!(gone > 10., "without Shift: {gone}");
        let (_, after) = drawn(&mut env, 0);
        let (before, after) = (before.expect("in view"), after.expect("still in view"));
        let went = f32::from(after.left() - before.left());
        let wanted = if rtl { gone } else { -gone };
        assert!((went - wanted).abs() < 1., "went {went}, scrolled {gone}");
        assert_eq!(before.top(), after.top());
        env.wheel(3., Modifiers::default());
        assert!(along(&env).abs() < 0.5, "back at its start");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn files_held_at_the_far_edge_scroll_a_plan_that_runs_down_sideways(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    let files = Dragging::new(&[r"C:\other\ملف.txt"]);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        run(&mut env, Flow::Down);
        let (body, _) = drawn(&mut env, 0);
        let foot = point(body.center().x, body.bottom() - px(4.));
        let far = if rtl {
            body.left() + px(4.)
        } else {
            body.right() - px(4.)
        };
        let after = |env: &mut Env, at: Point<Pixels>| {
            files.over(env, at, true);
            for _ in 0..10 {
                testing::frame_after(&mut env.visual, Duration::from_millis(16));
                env.frame();
            }
            along(env)
        };
        assert!(after(&mut env, foot).abs() < 0.5, "it doesn't go down");
        let gone = after(&mut env, point(far, body.center().y));
        assert!(gone > 100., "{gone}");
        files.drop_at(&mut env, body.center(), DropEffect::Copy);
        env.grid.update(&mut env.visual, |grid, _| grid.set_scroll_top(0.));
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_place_is_kept_when_the_window_narrows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    for flow in [Flow::Across, Flow::Down] {
        env.widen(1000.);
        run(&mut env, flow);
        env.grid.update(&mut env.visual, |grid, cx| {
            grid.set_scroll_top(2_000.);
            cx.notify();
        });
        env.frame();
        let first = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let body = window.find("file-grid-body").bounds();
            (0..604)
                .find(|&tile| {
                    window
                        .try_find(("file-grid-tile", tile))
                        .is_some_and(|tile| body.contains(&tile.bounds().center()))
                })
                .expect("a tile in view")
        });
        assert!(first > 4, "scrolled away from the start");
        env.widen(620.);
        let (body, spot) = drawn(&mut env, first);
        let spot = spot.expect("still built");
        assert!(body.intersects(&spot), "{flow:?}: tile {first} at {spot:?} in {body:?}");
    }
}

#[gpui_kit::test]
fn columns_are_filled_from_the_top_and_a_press_and_a_marquee_find_their_tiles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        run(&mut env, Flow::Down);
        let per_line = env
            .grid
            .read_with(&env.visual, |grid, _| grid.metrics.expect("drawn").cols);
        assert!(per_line > 1, "{per_line} to a column");
        let spot = |env: &mut Env, tile| drawn(env, tile).1.expect("in view");
        let (first, below, beside) = (spot(&mut env, 0), spot(&mut env, 1), spot(&mut env, per_line));
        assert!(below.top() >= first.bottom() && below.left() == first.left());
        assert_eq!(beside.top(), first.top());
        assert_eq!(beside.left() > first.left(), !rtl);
        // Scrolled, a press is on the tile that is drawn there.
        env.wheel(-3., Modifiers::default());
        env.click(per_line + 1);
        let rows = env.tile_names();
        let row = env.explorer.read_with(&env.visual, |e, _| {
            e.pane_tab(0)
                .expect("a tab")
                .rows
                .get(per_line + 1)
                .expect("a row")
                .name
                .clone()
        });
        assert!(rows.contains(&row));
        assert_eq!(env.selected(), [row]);
        env.press("home");
        // The two last tiles of the first column, under a marquee that starts beside it.
        let (from, to) = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let body = window.find("file-grid-body").bounds();
            let beside = if rtl {
                body.right() - px(2.)
            } else {
                body.left() + px(2.)
            };
            let last = window.find(("file-grid-tile", per_line - 1)).bounds();
            let before = window.find(("file-grid-tile", per_line - 2)).bounds();
            (point(beside, last.center().y), before.center())
        });
        env.visual.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        });
        assert_eq!(env.selected().len(), 2, "{:?}", env.selected());
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn columns_scroll_on_sideways_under_a_held_marquee_and_the_middle_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(600), plain());
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        run(&mut env, Flow::Down);
        let (from, end, docs) = env.visual.update(|window, cx| {
            window.render_frame(cx);
            let body = window.find("file-grid-body").bounds();
            let docs = window.find(("file-grid-tile", 0usize)).bounds().center();
            let y = body.center().y;
            let (left, right) = (body.left() + px(2.), body.right() - px(2.));
            let (from, end) = if rtl { (right, left) } else { (left, right) };
            (point(from, y), point(end, y), docs)
        });
        env.visual.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(end, Some(MouseButton::Left), cx);
        });
        let picked = env.selected().len();
        for _ in 0..10 {
            env.visual.executor().advance_clock(Duration::from_millis(40));
            env.visual.run_until_parked();
        }
        env.frame();
        assert!(along(&env) > 0. && env.selected().len() > picked, "held at the end");
        env.visual
            .update(|window, cx| window.pointer_up(end, MouseButton::Left, cx));
        env.press("home");
        env.frame();
        // The middle button on the first tile, and the pointer steered toward the end.
        let on = docs + point(if rtl { px(-150.) } else { px(150.) }, px(0.));
        env.visual.update(|window, cx| {
            window.pointer_down(docs, MouseButton::Middle, cx);
            window.pointer_move(on, Some(MouseButton::Middle), cx);
        });
        for _ in 0..10 {
            env.visual.executor().advance_clock(Duration::from_millis(16));
            env.visual.run_until_parked();
        }
        env.frame();
        assert!(along(&env) > 0., "the middle button");
        env.visual
            .update(|window, cx| window.pointer_up(on, MouseButton::Middle, cx));
        env.grid.update(&mut env.visual, |grid, _| grid.set_scroll_top(0.));
        env.frame();
        assert!(along(&env).abs() < 0.5);
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_file_that_went_from_a_column_lets_the_tiles_after_it_come_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk(40);
    let mut env = env(cx, &disk, plain());
    env.visual.update(|_, cx| cx.set_reduce_motion(false));
    run(&mut env, Flow::Down);
    let painted = |env: &mut Env, tile| drawn(env, tile).1.expect("in view");
    let rests = painted(&mut env, 1);
    let left: Vec<FileEntry> = (1..40).map(|n| file("C:\\x", &format!("f{n:03}.dat"), 1, 4)).collect();
    disk.folder(
        "C:\\x",
        (0..40).map(|n| file("C:\\x", &format!("f{n:03}.dat"), 1, 4)).collect(),
    );
    let count = |env: &mut Env, rows: usize| {
        env.explorer
            .update(&mut env.visual, |e, cx| e.reload(None, cx).detach());
        env.settle(|env| {
            env.explorer.read_with(&env.visual, |e, _| {
                e.pane_tab(0).is_some_and(|tab| !tab.loading && tab.rows.len() == rows)
            })
        });
        env.frame();
    };
    count(&mut env, 40);
    env.visual.executor().advance_clock(Duration::from_millis(400));
    env.frame();
    disk.folder("C:\\x", left);
    count(&mut env, 39);
    let way = env.grid.read_with(&env.visual, |grid, cx| {
        let settle = grid.settle.tiles.as_ref()?;
        settle.way(1, settle.progress(cx.background_executor().now())?)
    });
    let way = way.expect("on its way");
    assert!(way.on > 0. && way.down == 0., "a place down its column: {way:?}");
    // It is laid out where it rests all the while.
    assert_eq!(painted(&mut env, 1), rests);
}

#[gpui_kit::test]
fn the_place_is_kept_from_one_layout_to_the_next(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = env(cx, &disk(2_000 - 4), plain());
    for (rtl, focused) in [(false, false), (false, true), (true, false)] {
        testing::set_rtl(rtl);
        run(&mut env, Flow::Across);
        env.press("escape");
        if focused {
            // Out of sight once the wheel has turned: the place is what is seen, not what the keyboard is on.
            env.grid.update(&mut env.visual, |grid, _| grid.set_scroll_top(0.));
            env.frame();
            env.click(1);
        }
        env.grid.update(&mut env.visual, |grid, cx| {
            grid.set_scroll_top(9_000.);
            cx.notify();
        });
        env.frame();
        let first = env.grid.read_with(&env.visual, |grid, _| {
            let plan = grid.plan.clone().expect("drawn");
            plan.seen(grid.scroll_top(), grid.scroll_top() + 1.).start
        });
        assert!(first > 100, "{first}");
        for view in [ViewMode::Names, ViewMode::Cards, ViewMode::Grid] {
            env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
            env.frame();
            env.visual.run_until_parked();
            env.frame();
            assert_in_view(&mut env, first, &format!("{view:?}, rtl {rtl}, focused {focused}"));
        }
    }
}
