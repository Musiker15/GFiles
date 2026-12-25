//! What the window says and counts.

use super::*;
use crate::connections;
use glint_kit::theme;
use glint_model::store::Backdrop;
use glint_model::store::ViewMode;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{Modifiers, MouseButton, WindowBackgroundAppearance};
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
        // Another test may have asked for Windows' decimal sign.
        assert_eq!(
            label.map(|label| label.replace(",0 KB", ".0 KB")).as_deref(),
            Some(said)
        );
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

/// What the window is filled with has to let the desktop through where a material is on, and to cover it where none is.
#[gpui_kit::test]
fn nothing_opaque_lies_under_a_window_with_a_material(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let covered = |visual: &mut VisualTestContext| {
        frame(visual);
        visual.update(|window, _| {
            let all = window.viewport_size().scale(window.scale_factor());
            let quads = window.painted_quads();
            quads
                .iter()
                .filter(|quad| quad.bounds.size.width >= all.width && quad.bounds.size.height >= all.height)
                .any(|quad| quad.background.as_solid().is_some_and(|color| color.a > 0.99))
        })
    };
    let window = visual.update(|window, _| window.window_handle());
    TestAppContext::update(&visual, |cx| crate::clear_root(window, cx)).expect("the window is there");
    let backdrop = |visual: &mut VisualTestContext, wanted: Backdrop| {
        visual.update(|_, cx| glint_explorer::state::update(cx, |settings| settings.backdrop = wanted));
        visual.run_until_parked();
    };
    backdrop(&mut visual, Backdrop::Solid);
    assert!(covered(&mut visual), "without a material the window is solid");
    visual.update(|_, cx| {
        theme::set_material_hook(cx, |_| {
            Some(theme::Material {
                kind: WindowBackgroundAppearance::MicaAltBackdrop,
                veil: None,
            })
        });
    });
    backdrop(&mut visual, Backdrop::Mica);
    assert!(visual.update(|_, cx| theme::backdrop_on(cx)));
    assert!(!covered(&mut visual));
}

/// Moving a window sends it messages before the call returns, more of them when it comes to another screen, and GPUI
/// can't take them while it is at work: a tab dragged to a second screen was gone, as its window ended at its start.
#[gpui_kit::test]
fn a_secondary_window_gets_its_place_once_gpui_is_done(cx: &mut TestAppContext) {
    struct Deaf;
    impl glint_win::message::Procedure for Deaf {
        fn handle(_: glint_win::window::Hwnd, _: glint_win::message::AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }
    let _guard = testing::lock();
    let _secondary = secondary::as_secondary(secondary::SecondaryWindow {
        size: Some((700, 500)),
        at: Some((20, 30)),
        ..secondary::window_on("C:\\x")
    });
    let window = glint_win::message::Window::hidden::<Deaf>("GFilesPlaceTest", "").expect("a window");
    let before = window.handle().rect().expect("its place");
    cx.update(|cx| crate::place(window.handle(), cx));
    assert_eq!(window.handle().rect().ok(), Some(before));
}

#[gpui_kit::test]
fn a_dialog_opens_in_the_middle_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let words = |window: &mut Window, cx: &mut App| {
        glint_views::dialogs::confirm(
            window,
            cx,
            "Title".into(),
            "One line".into(),
            "Yes".into(),
            glint_views::dialogs::Question::Plain,
            |_, _| {},
        );
    };
    let tall = |window: &mut Window, cx: &mut App| {
        connections::dialog::show(None, None, window, cx);
    };
    let palette = |window: &mut Window, cx: &mut App| glint_views::components::palette::open(window, cx);
    // The palette's list is as tall as its rows, and what is around it is known to a few pixels only.
    let all = [(words as fn(&mut Window, &mut App), 1.), (tall, 1.), (palette, 16.)];
    for (show, most) in all {
        visual.update(show);
        visual.run_until_parked();
        frame(&mut visual);
        let place = visual.debug_bounds("dialog-0").expect("it is shown");
        let whole = visual.update(|window, _| window.viewport_size());
        let off = place.center() - point(whole.width / 2., whole.height / 2.);
        assert!(
            off.x.abs() <= px(1.) && off.y.abs() <= px(most),
            "{place:?} in {whole:?}"
        );
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();
    }
}
