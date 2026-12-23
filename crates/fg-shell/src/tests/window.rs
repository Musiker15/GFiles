//! What the window says and counts.

use super::*;
use glint_model::store::ViewMode;
use gpui_kit::test::TestEventExt as _;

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
