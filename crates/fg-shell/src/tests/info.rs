//! The info pane beside the page.

use super::pairs::{act, beside, two_folders};
use super::*;
use crate::info_pane::fits;
use glint_explorer::state;
use glint_model::store::Accent;
use gpui_kit::Modifiers;

const PANE: &str = "fg-info";
const EDGE: &str = "fg-info-edge";

fn there(visual: &mut VisualTestContext) -> bool {
    testing::has_id(visual, PANE)
}

/// The window on `C:\x` with the pane open.
fn with_pane(cx: &mut TestAppContext, rtl: bool) -> VisualTestContext {
    let mut visual = open_in(cx, &two_folders(), "C:\\x", rtl);
    visual.simulate_resize(size(px(1200.), px(700.)));
    press(&mut visual, "ctrl-alt-i");
    assert!(there(&mut visual));
    visual
}

/// The name on the pane, once it has settled on `name`.
fn names(visual: &mut VisualTestContext, name: &str) {
    testing::settle(visual, "the pane is about it", |visual| {
        frame(visual);
        let named = |id: &'static str, visual: &mut VisualTestContext| {
            testing::has_id(visual, id)
                && testing::by_id(visual, id)
                    .label()
                    .is_some_and(|label| label.contains(name))
        };
        named("preview-name", visual) || named("preview-folder-name", visual)
    });
}

fn drag_edge(visual: &mut VisualTestContext, by: f32) {
    let from = testing::bounds_of(visual, EDGE).center();
    let to = from + point(px(by), px(0.));
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for at in [from + (to - from) / 2., to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        frame(visual);
    }
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    frame(visual);
}

fn kept(visual: &mut VisualTestContext) -> Option<f64> {
    visual.update(|_, cx| state::settings(cx).preview_width)
}

#[gpui_kit::test]
fn the_info_pane_shows_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = with_pane(cx, false);
    names(&mut visual, "x");
    press(&mut visual, "end");
    names(&mut visual, "beta.md");
    press(&mut visual, "up");
    names(&mut visual, "alpha.txt");
}

#[gpui_kit::test]
fn ctrl_alt_i_and_the_button_toggle_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &two_folders(), "C:\\x");
    assert!(!there(&mut visual), "Files starts without it");
    press(&mut visual, "ctrl-alt-i");
    assert!(there(&mut visual));
    let click = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| window.click("fg-info-pane", cx));
        frame(visual);
    };
    click(&mut visual);
    assert!(!there(&mut visual));
    click(&mut visual);
    assert!(there(&mut visual));
    // Hidden with the keyboard on its edge, the files get the keyboard.
    let edge = testing::bounds_of(&mut visual, EDGE).center();
    testing::press_at(&mut visual, edge, 1);
    press(&mut visual, "ctrl-alt-i");
    assert!(!there(&mut visual));
    press(&mut visual, "end");
    assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
}

#[gpui_kit::test]
fn it_hides_on_the_home_page_unless_two_panes_show(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = with_pane(cx, false);
    let go = |visual: &mut VisualTestContext, to: &str| {
        let to = Location::parse(to);
        act(visual, |e, cx| e.navigate(to, NavOptions::default(), cx));
    };
    go(&mut visual, "");
    assert!(testing::has_id(&mut visual, "fg-home") && !there(&mut visual));
    beside(&mut visual, "C:\\y");
    assert!(there(&mut visual));
    press(&mut visual, "ctrl-alt-w");
    go(&mut visual, "C:\\x");
    assert!(there(&mut visual), "it comes back with the next folder");
}

#[gpui_kit::test]
fn it_hides_in_a_small_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let table = [
        (450., 450., false),
        (451., 451., true),
        (701., 361., true),
        (700., 361., false),
        (701., 360., false),
    ];
    let mut visual = with_pane(cx, false);
    for (wide, high, shows) in table {
        let window = size(px(wide), px(high));
        assert_eq!(fits(window, false, false), shows, "{window:?}");
        assert!(!fits(window, true, false), "the home page");
        assert_eq!(fits(window, true, true), shows, "two panes, {window:?}");
        visual.simulate_resize(window);
        frame(&mut visual);
        assert_eq!(there(&mut visual), shows, "drawn in {window:?}");
        assert_eq!(testing::has_id(&mut visual, "fg-info-pane"), shows, "its button");
    }
    // Where there is little room, the files keep theirs and the pane gives way.
    visual.simulate_resize(size(px(620.), px(600.)));
    frame(&mut visual);
    let files = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
    let pane = testing::bounds_of(&mut visual, PANE);
    assert!(files.size.width >= px(208.), "{files:?}");
    assert!(files.right() < pane.left() && pane.right() <= px(620.), "{pane:?}");
}

#[gpui_kit::test]
fn its_width_is_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = with_pane(cx, false);
    let wide = |visual: &mut VisualTestContext| testing::bounds_of(visual, PANE).size.width;
    assert_eq!(wide(&mut visual), px(256.));
    drag_edge(&mut visual, -60.);
    assert_eq!(wide(&mut visual), px(316.));
    assert_eq!(kept(&mut visual), Some(316.));
    press(&mut visual, "ctrl-alt-i");
    press(&mut visual, "ctrl-alt-i");
    assert_eq!(wide(&mut visual), px(316.));
    drag_edge(&mut visual, 200.);
    assert_eq!(wide(&mut visual), px(256.), "no previewer has room in less");
    // Dragged over the files, it leaves them theirs, and no more than is there is kept.
    drag_edge(&mut visual, -900.);
    let files = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
    assert_eq!(files.size.width, px(208.));
    assert_eq!(kept(&mut visual), Some(f64::from(f32::from(wide(&mut visual)))));
    let edge = testing::bounds_of(&mut visual, EDGE).center();
    testing::press_at(&mut visual, edge, 2);
    frame(&mut visual);
    assert_eq!(wide(&mut visual), px(256.), "twice pressed, it is as it was at first");
    press(&mut visual, "left");
    assert_eq!(wide(&mut visual), px(272.), "with the keyboard");
}

#[gpui_kit::test]
fn it_follows_the_active_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = with_pane(cx, false);
    beside(&mut visual, "C:\\y");
    press(&mut visual, "end");
    names(&mut visual, "beta.md");
    press(&mut visual, "f6");
    press(&mut visual, "end");
    names(&mut visual, "why.txt");
    press(&mut visual, "f6");
    names(&mut visual, "beta.md");
}

#[gpui_kit::test]
fn it_stands_on_the_left_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut visual = with_pane(cx, rtl);
        let files = testing::by_id(&mut visual, ("fg-page", 0usize)).bounds();
        let (pane, edge) = (
            testing::bounds_of(&mut visual, PANE),
            testing::bounds_of(&mut visual, EDGE),
        );
        assert_eq!((pane.top(), pane.bottom()), (files.top(), files.bottom()), "one row");
        if rtl {
            assert!(
                pane.right() <= edge.left() && edge.right() <= files.left(),
                "{pane:?} {files:?}"
            );
        } else {
            assert!(
                files.right() <= edge.left() && edge.right() <= pane.left(),
                "{pane:?} {files:?}"
            );
        }
        // Away from the files it grows, whichever side it is on.
        drag_edge(&mut visual, if rtl { 40. } else { -40. });
        assert_eq!(kept(&mut visual), Some(296.));
    }
    testing::set_rtl(false);
}

/// Files draws with `SystemAccentColor`; the green of the logo is there to choose in the settings.
#[gpui_kit::test]
fn a_first_start_takes_windows_accent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, &disk(), "C:\\x");
    let accent = visual.update(|_, cx| state::settings(cx).accent);
    assert_eq!(accent, Accent::Windows);
}
