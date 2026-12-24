//! What the window says and counts.

use super::*;
use glint_model::store::ViewMode;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{Modifiers, MouseButton};
use std::sync::atomic::{AtomicUsize, Ordering};

#[gpui_kit::test]
fn the_count_leaves_out_what_a_switch_hides(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let files = [".env", "a.txt", "b.txt"].map(|name| file("C:\\d", name, 1024, 1));
    disk.folder("C:\\d", files.to_vec());
    let mut visual = open(cx, &disk, "C:\\d");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let rows = e.active_tab().expect("a tab").rows.clone();
            e.select_all(&rows, cx);
        });
    });
    for (dot_files, said) in [
        (true, "3 items, 3 items selected, 3.0 KB"),
        (false, "2 items, 2 items selected, 2.0 KB"),
    ] {
        visual.update(|_, cx| choices::change(cx, |choices| choices.habits.dot_files = dot_files));
        frame(&mut visual);
        let label = visual.update(|window, _| {
            let line = window.find(("fg-status", 0usize));
            line.label().map(ToOwned::to_owned)
        });
        assert_eq!(label.as_deref(), Some(said));
    }
}

/// The column in the middle is the one whose items can be selected; those at its sides open what is clicked.
#[gpui_kit::test]
fn the_column_with_the_keyboard_has_boxes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let ticked = |visual: &mut VisualTestContext, i: usize| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-list-check", i))
                .and_then(|found| found.checked())
        })
    };
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.set_view(ViewMode::Columns, None, cx);
            let first = e
                .active_tab()
                .and_then(|tab| tab.rows.get(0))
                .expect("a row")
                .path
                .clone();
            e.select_only(Some(&first), cx);
        });
    });
    frame(&mut visual);
    assert_eq!([0, 1].map(|i| ticked(&mut visual, i)), [Some(true), Some(false)]);
    visual.update(|window, cx| {
        // It shows once the pointer is there.
        let at = window.find(("file-list-check", 1usize)).bounds().center();
        window.pointer_move(at, None, cx);
        window.render_frame(cx);
        window.click(("file-list-check", 1usize), cx);
    });
    frame(&mut visual);
    assert_eq!([0, 1].map(|i| ticked(&mut visual, i)), [Some(true), Some(true)]);
}

/// Escape puts a tab that is dragged back, wherever it is let go of then.
#[gpui_kit::test]
fn escape_ends_dragging_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let started = Arc::new(AtomicUsize::new(0));
    let count = started.clone();
    TestAppContext::update(&visual, |cx| {
        secondary::use_spawner(
            cx,
            Arc::new(move |_: &secondary::Spawn| {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
        );
    });
    for _ in 0..2 {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.new_tab(None, cx)));
    }
    frame(&mut visual);
    let id = read(&mut visual, Explorer::active_tab_id);
    let from = testing::by_id(&mut visual, ("fg-tab", usize::try_from(id.0).unwrap())).bounds();
    let (from, none) = (from.center(), Modifiers::default());
    for (escape, windows) in [(true, 0), (false, 1)] {
        visual.simulate_mouse_down(from, MouseButton::Left, none);
        let out = point(px(300.), px(5000.));
        for at in [from + point(px(0.), px(20.)), out] {
            visual.simulate_mouse_move(at, MouseButton::Left, none);
            frame(&mut visual);
        }
        if escape {
            press(&mut visual, "escape");
        }
        visual.simulate_mouse_up(out, MouseButton::Left, none);
        frame(&mut visual);
        assert_eq!(started.load(Ordering::SeqCst), windows, "{escape}");
    }
}
