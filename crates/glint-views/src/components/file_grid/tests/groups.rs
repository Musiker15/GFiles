//! Tiles in groups, each under a head of its own.

use super::*;
use glint_model::groups::GroupBy;
use glint_model::habits::{Habits, habits, set_habits};

const TILED: [ViewMode; 4] = [ViewMode::Grid, ViewMode::Names, ViewMode::Cards, ViewMode::Photos];

/// Every layout offered, and the items grouped by their kind.
fn grouped(cx: &mut TestAppContext, more: usize) -> Env {
    let mut env = env(cx, &disk(more), plain());
    set_habits(Habits {
        all_layouts: true,
        ..habits()
    });
    env.explorer
        .update(&mut env.visual, |e, cx| e.set_group(GroupBy::Kind, cx));
    env
}

fn show(env: &mut Env, view: ViewMode) {
    env.explorer.update(&mut env.visual, |e, cx| e.set_view(view, None, cx));
    env.visual.run_until_parked();
    env.frame();
    env.frame();
}

/// The first item of each group, and what lies behind the last one.
fn firsts(env: &Env) -> Vec<usize> {
    env.explorer.read_with(&env.visual, |e, _| {
        let rows = &e.pane_tab(0).expect("a tab").rows;
        let heads = &rows.groups().expect("groups").headers;
        heads.iter().map(|head| head.first).chain([rows.len()]).collect()
    })
}

fn spot(env: &mut Env, id: (&'static str, usize)) -> Bounds<Pixels> {
    env.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

#[gpui_kit::test]
fn tiles_stand_under_their_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 6);
    // High enough for all of them: what is out of sight isn't drawn.
    env.visual.simulate_resize(size(px(900.), px(3000.)));
    for view in [ViewMode::Grid, ViewMode::Cards] {
        show(&mut env, view);
        let firsts = firsts(&env);
        assert!(firsts.len() > 3, "{firsts:?}");
        let mut above = px(0.);
        for (group, ends) in firsts.windows(2).enumerate() {
            let head = spot(&mut env, ("file-group", group));
            assert!(
                head.top() >= above,
                "{view:?}: head {group} is under the tiles before it"
            );
            for tile in ends[0]..ends[1] {
                let tile = spot(&mut env, ("file-grid-tile", tile));
                assert!(tile.top() >= head.bottom(), "{view:?}: under head {group}");
                assert!(tile.left() >= head.left() && tile.right() <= head.right());
                above = above.max(tile.bottom());
            }
        }
    }
}

#[gpui_kit::test]
fn the_list_puts_groups_side_by_side(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 0);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        show(&mut env, ViewMode::Names);
        let firsts = firsts(&env);
        for (group, first) in firsts.iter().enumerate().take(firsts.len() - 2) {
            let (head, next) = (
                spot(&mut env, ("file-group", group)),
                spot(&mut env, ("file-group", group + 1)),
            );
            assert_eq!(head.top(), next.top(), "one line of heads");
            if rtl {
                assert!(next.right() <= head.left());
            } else {
                assert!(next.left() >= head.right());
            }
            let tile = spot(&mut env, ("file-grid-tile", *first));
            assert!(tile.top() >= head.bottom());
            assert!(tile.left() >= head.left() && tile.right() <= head.right());
        }
    }
}

#[gpui_kit::test]
fn shift_selects_across_a_head_in_the_order_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 6);
    for view in TILED {
        show(&mut env, view);
        let shown = env.tile_names();
        let second = firsts(&env)[1];
        env.click(0);
        env.visual.update(|window, cx| {
            window.click_with_modifiers(("file-grid-tile", second), Modifiers::shift(), cx);
        });
        assert_eq!(env.selected(), shown[..=second], "{view:?}");
    }
}

#[gpui_kit::test]
fn a_click_on_a_head_selects_its_group_in_every_layout(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 6);
    for view in TILED {
        show(&mut env, view);
        let (shown, firsts) = (env.tile_names(), firsts(&env));
        env.visual.update(|window, cx| window.click(("file-group", 1usize), cx));
        assert_eq!(env.selected(), shown[firsts[1]..firsts[2]], "{view:?}");
        assert_eq!(env.focus().as_deref(), Some(shown[firsts[1]].as_str()));
        env.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(("file-group", 0usize), Modifiers::control(), cx);
        });
        assert_eq!(env.selected().len(), firsts[2], "{view:?}: with Ctrl both");
    }
}

#[gpui_kit::test]
fn the_keys_step_over_the_heads(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 600);
    for view in TILED {
        show(&mut env, view);
        let shown = env.explorer.read_with(&env.visual, |e, _| {
            let rows = &e.pane_tab(0).expect("a tab").rows;
            rows.iter().map(|entry| entry.name.clone()).collect::<Vec<_>>()
        });
        env.click(0);
        env.press("end");
        assert_eq!(env.focus().as_ref(), shown.last(), "{view:?}");
        let last = shown.len() - 1;
        let (body, tile) = (
            env.visual.update(|window, cx| {
                window.render_frame(cx);
                window.find("file-grid-body").bounds()
            }),
            spot(&mut env, ("file-grid-tile", last)),
        );
        assert!(body.dilate(px(1.)).contains(&tile.bottom_right()), "{view:?}");
        env.press("home");
        env.frame();
        // The first item is brought into view with its head.
        assert!(
            spot(&mut env, ("file-group", 0)).top() >= body.top() - px(1.),
            "{view:?}"
        );
    }
}

/// The columns of a group can be wider than the view: its head goes along, so the space over them never says nothing,
/// and a click on it leaves the view where it is.
#[gpui_kit::test]
fn the_head_of_a_wide_group_stays_in_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = grouped(cx, 2_000);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        show(&mut env, ViewMode::Names);
        let firsts = firsts(&env);
        let (group, ends) = firsts
            .windows(2)
            .enumerate()
            .max_by_key(|(_, ends)| ends[1] - ends[0])
            .expect("groups");
        let middle = usize::midpoint(ends[0], ends[1]);
        env.grid.update(&mut env.visual, |grid, cx| {
            let plan = grid.plan.clone().expect("drawn");
            grid.set_scroll_top(plan.line_of(middle).0);
            cx.notify();
        });
        env.frame();
        let along = |env: &Env| env.grid.read_with(&env.visual, |grid, _| grid.scroll_top());
        let before = along(&env);
        let head = spot(&mut env, ("file-group", group));
        let body = env.visual.update(|window, _| window.find("file-grid-body").bounds());
        let (start, edge) = if rtl {
            (head.right(), body.right())
        } else {
            (head.left(), body.left())
        };
        assert!((start - edge).abs() < px(1.), "rtl {rtl}: {head:?} in {body:?}");
        // On its name, at the start of the view.
        let name = if rtl { head.size.width - px(50.) } else { px(50.) };
        env.visual.update(|window, cx| {
            window.click_at(("file-group", group), point(name, head.size.height / 2.), cx);
        });
        env.frame();
        assert_eq!(env.selected().len(), ends[1] - ends[0]);
        assert!((along(&env) - before).abs() < 1., "rtl {rtl}: the view stays");
    }
}
