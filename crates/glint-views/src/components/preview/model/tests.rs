//! Headless tests of a 3D model on screen.

use super::*;
use crate::components::preview::frame::Place;
use crate::components::preview::picture::is_retired;
use crate::components::preview::probe::{As, Probed, TextProbe};
use crate::components::preview::sources::{Unread, fake};
use crate::testing::{self, entry_of, has};
use fg_models::Unit;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

fn wedge() -> Model {
    let square = [[0., 0., 0.], [20., 0., 0.], [20., 30., 5.], [0., 30., 5.]];
    Model::of(
        &[[square[0], square[1], square[2]], [square[0], square[2], square[3]]],
        Some(Unit::Millimeter),
    )
    .unwrap()
}

/// Opens the model in a window of its own, drawn as finely as it will be.
fn opened(cx: &mut TestAppContext) -> (Entity<ModelView>, VisualTestContext) {
    cx.update(testing::init);
    let entry = entry_of("C:\\a\\wedge.stl");
    let (mut visual, view) = testing::open_window(cx, move |_, cx| {
        cx.new(|cx| ModelView::new(&entry, Arc::new(wedge()), cx))
    });
    still(&view, &mut visual);
    (view, visual)
}

/// Waits until it stands still and has smooth edges.
fn still(view: &Entity<ModelView>, visual: &mut VisualTestContext) {
    testing::settle(visual, "the model is drawn", |cx| {
        view.read_with(cx, |view, _| {
            matches!(&view.shown, Some((_, asked, true)) if asked.view == view.view) && !view.is_drawing
        })
    });
}

fn view_of(view: &Entity<ModelView>, visual: &VisualTestContext) -> View {
    view.read_with(visual, |view, _| view.view)
}

#[gpui_kit::test]
fn a_model_turns_with_the_mouse_and_zooms_with_the_wheel(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = opened(cx);
    let start = view_of(&view, &visual);
    let space = view.read_with(&visual, |view, _| view.space.get());
    let middle = space.center();
    visual.simulate_mouse_down(middle, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        middle + point(px(40.), px(20.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    let turned = view_of(&view, &visual);
    assert!(turned.turn > start.turn && turned.tilt > start.tilt, "{turned:?}");
    visual.simulate_mouse_up(middle, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(middle, None, Modifiers::default());
    assert_eq!(view_of(&view, &visual), turned, "it was let go of");
    still(&view, &mut visual);

    let wheel = |visual: &mut VisualTestContext, lines: f32| {
        visual.simulate_event(ScrollEvent {
            position: middle,
            delta: ScrollDelta::Lines(point(0., lines)),
            ..ScrollEvent::default()
        });
        visual.run_until_parked();
    };
    wheel(&mut visual, 3.);
    let larger = view_of(&view, &visual);
    assert!(larger.zoom > 1.1, "{larger:?}");
    wheel(&mut visual, -3.);
    assert!((view_of(&view, &visual).zoom - 1.).abs() < 0.01);

    assert!(view.update(&mut visual, |view, cx| view.zoom_with(ZoomCommand::In, cx)));
    assert!(view_of(&view, &visual).zoom > 1.4);
    view.update(&mut visual, |view, cx| view.zoom_with(ZoomCommand::Fit, cx));
    let fit = view_of(&view, &visual);
    assert!(
        (fit.zoom - 1.).abs() < 0.01 && (fit.turn - turned.turn).abs() < 1e-6,
        "{fit:?}"
    );
    still(&view, &mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("preview-model-reset", cx);
    });
    assert_eq!(view_of(&view, &visual), start);
    still(&view, &mut visual);
}

#[gpui_kit::test]
fn its_line_says_how_many_triangles_and_how_large(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (_, mut visual) = opened(cx);
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("preview-model-count").label(), Some("2 triangles"));
        assert_eq!(
            window.find("preview-model-size").label(),
            Some("Width, depth and height: 20 × 30 × 5 mm")
        );
    });
}

#[test]
fn a_size_has_as_many_digits_as_say_something() {
    let _guard = testing::lock();
    let size = |size: [f64; 3], unit| {
        let facts = Facts {
            triangles: 1,
            size,
            unit,
        };
        size_of(&facts).replace(',', ".")
    };
    assert_eq!(size([1200., 100., 10.4], None), "1200 × 100 × 10");
    assert_eq!(size([12.345, 1.5, 0.], Some(Unit::Meter)), "12.3 × 1.5 × 0 m");
    assert_eq!(size([0.001_234, 0.001, 0.], Some(Unit::Inch)), "0.00123 × 0.001 × 0 in");
    assert_eq!(size([0.; 3], None), "0 × 0 × 0");
    assert_eq!(size([220., 220., 0.4], None), "220 × 220 × 0.4");
}

/// What a file called a model is shown as when it reads as `answer`.
fn probed(
    cx: &mut TestAppContext,
    path: &str,
    answer: fn() -> Result<Arc<Model>, Unread>,
) -> (Entity<TextProbe>, VisualTestContext) {
    cx.update(testing::init);
    cx.update(|cx| fake::models(cx, answer));
    let mut entry = entry_of(path);
    entry.size = 10;
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TextProbe::new(&entry, As::Model, Some(Place::QuickLook), window, cx))
    });
    testing::settle(&mut visual, "the file is read", |cx| {
        view.read_with(cx, Previewer::is_ready)
    });
    (view, visual)
}

#[gpui_kit::test]
fn what_is_only_called_a_model_is_shown_as_what_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = probed(cx, "C:\\a\\wedge.obj", || Ok(Arc::new(wedge())));
    assert!(view.read_with(&visual, |view, _| matches!(view.state(), Probed::Text(_))));
    assert!(has(&mut visual, "3D model: wedge.obj"));
    assert!(view.update(&mut visual, |view, cx| view.zoom_with(ZoomCommand::In, cx)));

    let compiled = || Err(fake::wrong_model(fg_models::Trouble::NotOne));
    let (view, visual) = probed(cx, "C:\\a\\main.obj", compiled);
    assert!(view.read_with(&visual, |view, _| matches!(view.state(), Probed::Binary(_))));

    let missing = || Err(fake::wrong_model(fg_models::Trouble::Missing("a.bin".into())));
    let (view, visual) = probed(cx, "C:\\a\\a.gltf", missing);
    let why = view.read_with(&visual, |view, _| match view.state() {
        Probed::Failed(trouble) => trouble.why().to_string(),
        _ => String::new(),
    });
    assert_eq!(why, "This 3D model needs the file a.bin, which isn't in its folder.");
}

#[gpui_kit::test]
fn each_picture_goes_back_from_the_gpu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = opened(cx);
    let shown = |visual: &VisualTestContext| {
        let picture = view.read_with(visual, |view, _| {
            view.shown.as_ref().map(|(image, ..)| Arc::downgrade(image))
        });
        picture.expect("it is drawn")
    };
    let first = shown(&visual);
    view.update(&mut visual, |view, cx| view.zoom_with(ZoomCommand::In, cx));
    still(&view, &mut visual);
    visual.update(Window::render_frame);
    assert!(first.upgrade().is_none(), "the next one took its place");
    let last = shown(&visual);
    drop(view);
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
    // It waits for the next window that draws a preview, which lets go of it.
    assert!(is_retired(&last), "nothing lets go of its place on the GPU");
}

#[gpui_kit::test]
fn a_smooth_picture_that_isnt_whole_isnt_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = opened(cx);
    view.update(&mut visual, |view, _| {
        let (first, asked, _) = view.shown.clone().expect("it is drawn");
        let other = || image_of(wedge().draw(&asked.view, asked.size, PLAIN, false, || true).unwrap()).unwrap();
        view.shown = Some((first.clone(), asked, false));
        view.take(other(), asked, true, false);
        let (shown, _, is_last) = view.shown.clone().expect("it stays");
        assert!(shown.id == first.id && is_last, "and no other is asked for");
        // A coarse one that isn't whole is all there is.
        view.take(other(), asked, false, false);
        assert!(view.shown.as_ref().is_some_and(|(shown, ..)| shown.id != first.id));
    });
}

#[gpui_kit::test]
fn a_drag_doesnt_wait_for_smooth_edges(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (view, mut visual) = opened(cx);
    view.update(&mut visual, |view, cx| {
        let asked = view.shown.as_ref().map(|(_, asked, _)| *asked).expect("it is drawn");
        // A smooth picture is on its way that never comes.
        view.is_drawing = true;
        view.drawing_fine = Some(asked);
        view.view = view.view.turned(0.1, 0.);
        cx.notify();
    });
    still(&view, &mut visual);
}
