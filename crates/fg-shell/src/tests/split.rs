//! The two panes as they are drawn: a card each, the seam between them, the pointer and the keyboard.

use super::pairs::{act, bar, beside, folders, pair_of, two_folders};
use super::*;
use gpui_kit::{Modifiers, MouseUpEvent};

fn bounds(visual: &mut VisualTestContext, id: &'static str, pane: usize) -> Bounds<Pixels> {
    testing::by_id(visual, (id, pane)).bounds()
}

fn split(cx: &mut TestAppContext, rtl: bool) -> VisualTestContext {
    let mut visual = open_in(cx, &two_folders(), "C:\\x", rtl);
    beside(&mut visual, "C:\\y");
    visual
}

fn share(visual: &mut VisualTestContext) -> f32 {
    let front = bar(visual)[0];
    pair_of(visual, front).map_or(0., |pair| pair.share)
}

fn drag(visual: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    // The first move begins the drag, and the next ones carry it.
    for at in [from + (to - from) / 2., to] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        frame(visual);
    }
    visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    frame(visual);
}

#[gpui_kit::test]
fn a_click_makes_that_pane_the_active_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    for (pane, folder) in [(1, "C:\\y"), (0, "C:\\x")] {
        let at = bounds(&mut visual, "fg-page", pane).center();
        testing::press_at(&mut visual, at, 1);
        frame(&mut visual);
        assert_eq!(shown(&mut visual), folder);
        // The keys go there too.
        press(&mut visual, "home");
        assert_eq!(read(&mut visual, |e| e.selected_paths().len()), 1);
    }
    // The buttons on the mouse's side move the pane under the pointer.
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\z"), NavOptions::default(), cx);
    });
    press(&mut visual, "f6");
    let at = bounds(&mut visual, "fg-page", 0).center();
    let back = MouseButton::Navigate(NavigationDirection::Back);
    visual.simulate_mouse_down(at, back, Modifiers::default());
    visual.simulate_event(MouseUpEvent {
        position: at,
        button: back,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    frame(&mut visual);
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

#[gpui_kit::test]
fn only_the_active_pane_has_the_bright_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    let bright =
        |visual: &mut VisualTestContext| visual.update(|_, cx| [0, 1].map(|pane| FilesWindow::bright(pane, cx)));
    let first = read(&mut visual, Explorer::active_pane) == 0;
    assert_eq!(bright(&mut visual), [first, !first]);
    press(&mut visual, "f6");
    assert_eq!(bright(&mut visual), [!first, first]);
    press(&mut visual, "ctrl-shift-s");
    let left = read(&mut visual, Explorer::active_pane);
    assert!(bright(&mut visual)[left], "a pane on its own is always bright");
}

#[gpui_kit::test]
fn each_pane_counts_its_own_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    let said = [0, 1].map(|pane: usize| {
        let line = testing::by_id(&mut visual, ("fg-status", pane));
        line.label().unwrap_or_default().to_string()
    });
    assert_eq!(said, ["3 items", "1 item"]);
}

#[gpui_kit::test]
fn the_seam_stops_at_a_hundred_pixels(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    let whole = bounds(&mut visual, "fg-page", 0).union(&bounds(&mut visual, "fg-page", 1));
    for (to, narrow) in [(whole.left() - px(50.), 0), (whole.right() + px(50.), 1)] {
        let from = testing::bounds_of(&mut visual, "fg-seam").center();
        drag(&mut visual, from, point(to, from.y));
        let width = bounds(&mut visual, "fg-page", narrow).size.width;
        assert!((width - px(100.)).abs() < px(1.), "pane {narrow} is {width:?}");
    }
    let from = testing::bounds_of(&mut visual, "fg-seam").center();
    let to = whole.left() + px(300.);
    drag(&mut visual, from, point(to, from.y));
    let seam = testing::bounds_of(&mut visual, "fg-seam");
    assert_eq!(seam.size.width, px(4.));
    assert!((seam.center().x - to).abs() < px(1.5), "it is where the pointer let go");
}

#[gpui_kit::test]
fn a_double_click_on_the_seam_halves_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    let from = testing::bounds_of(&mut visual, "fg-seam").center();
    drag(&mut visual, from, from - point(px(120.), px(0.)));
    assert!(share(&mut visual) < 0.45);
    let at = testing::bounds_of(&mut visual, "fg-seam").center();
    testing::press_at(&mut visual, at, 1);
    testing::press_at(&mut visual, at, 2);
    frame(&mut visual);
    assert!((share(&mut visual) - 0.5).abs() < f32::EPSILON);
    let [one, other] = [0, 1].map(|pane| bounds(&mut visual, "fg-page", pane).size.width);
    assert!((one - other).abs() <= px(1.));
}

#[gpui_kit::test]
fn split_horizontally_puts_one_over_the_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    let [one, other] = [0, 1].map(|pane| bounds(&mut visual, "fg-page", pane));
    assert!(one.right() < other.left() && one.top() == other.top(), "side by side");
    press(&mut visual, "alt-shift-h");
    let [one, other] = [0, 1].map(|pane| bounds(&mut visual, "fg-page", pane));
    assert!(one.bottom() < other.top() && one.left() == other.left());
    let from = testing::bounds_of(&mut visual, "fg-seam").center();
    drag(&mut visual, from, from + point(px(0.), px(60.)));
    assert!(share(&mut visual) > 0.5);
}

#[gpui_kit::test]
fn the_arrow_keys_move_the_seam(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    assert_eq!(testing::by_id(&mut visual, "fg-seam").role(), Some(Role::Splitter));
    let at = testing::bounds_of(&mut visual, "fg-seam").center();
    testing::press_at(&mut visual, at, 1);
    press(&mut visual, "right");
    let right = share(&mut visual);
    assert!(right > 0.5);
    press(&mut visual, "left");
    press(&mut visual, "left");
    assert!(share(&mut visual) < 0.5);
    for _ in 0..60 {
        press(&mut visual, "left");
    }
    let width = bounds(&mut visual, "fg-page", 0).size.width;
    assert!((width - px(100.)).abs() < px(1.), "{width:?}");
    press(&mut visual, "right");
    assert!(
        bounds(&mut visual, "fg-page", 0).size.width > px(105.),
        "one press back is seen at once"
    );
}

#[gpui_kit::test]
fn under_750_pixels_one_pane_is_left_and_the_other_returns(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    visual.simulate_resize(size(px(700.), px(600.)));
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, ("fg-page", 1usize)) && !testing::has_id(&mut visual, "fg-seam"));
    visual.simulate_resize(size(px(1200.), px(600.)));
    frame(&mut visual);
    assert!(testing::has_id(&mut visual, ("fg-page", 1usize)));
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\y"]);
}

#[gpui_kit::test]
fn the_panes_mirror_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, true);
    let [one, other] = [0, 1].map(|pane| bounds(&mut visual, "fg-page", pane));
    let from = testing::bounds_of(&mut visual, "fg-seam").center();
    drag(&mut visual, from, from - point(px(80.), px(0.)));
    let share = share(&mut visual);
    let seam = testing::bounds_of(&mut visual, "fg-seam").center();
    testing::set_rtl(false);
    assert!(one.left() > other.right(), "the first is on the right");
    assert!(share > 0.5, "and grows to the left");
    assert!((seam.x - from.x + px(80.)).abs() < px(1.5));
}

#[gpui_kit::test]
fn each_pane_can_show_the_home_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    press(&mut visual, "f6");
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse(""), NavOptions::default(), cx);
    });
    let home = testing::bounds_of(&mut visual, "fg-home");
    assert!(bounds(&mut visual, "fg-page", 1).contains(&home.center()));
    assert!(testing::has_id(&mut visual, ("fg-status", 0usize)));
    assert!(!testing::has_id(&mut visual, ("fg-status", 1usize)));
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("C:\\z"), NavOptions::default(), cx);
    });
    assert_eq!(folders(&mut visual), ["C:\\x", "C:\\z"]);
}

#[gpui_kit::test]
fn the_panes_can_be_compared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    press(&mut visual, "ctrl-shift-m");
    assert!(read(&mut visual, |e| e.dual_view.compare), "the keys turn it on");
    for pane in [0usize, 1] {
        assert!(testing::has_id(&mut visual, ("compare-bar", pane)), "pane {pane}");
    }
    // A tab with one pane compares nothing.
    act(&mut visual, |e, cx| e.new_tab(Some(Location::parse("C:\\z")), cx));
    assert!(!testing::has_id(&mut visual, ("compare-bar", 0usize)));
}

#[gpui_kit::test]
fn comparing_ends_with_the_pane_that_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = split(cx, false);
    press(&mut visual, "ctrl-shift-m");
    act(&mut visual, |e, _| e.dual_view.diff_only = true);
    press(&mut visual, "ctrl-alt-w");
    beside(&mut visual, "C:\\y");
    let two = read(&mut visual, |e| e.dual_view);
    assert_eq!(folders(&mut visual).len(), 2);
    assert!(!two.compare && !two.diff_only);
}
