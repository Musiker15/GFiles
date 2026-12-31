//! 3D models, to be turned with the mouse and zoomed with the wheel (`fg_models` reads and draws them).
//!
//! While a model is turned it is drawn as fast as that goes, one picture after the other, and once it stands still once more
//! with smooth edges. What is on screen stays until the next picture is there.

use super::foot::{foot, quiet, word};
use super::picture::{measuring, release_retired, retire};
use super::previewer::Previewer;
use super::probe::NoText;
use super::states::{kind_picture, middle, sentence};
use super::toolbar::ZoomCommand;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::stage::{NOTCH, Notches};
use crate::{t, theme};
use fg_models::{Facts, Model, Picture, View};
use glint_model::entries::FileEntry;
use glint_model::format::{decimal, plural};
use glint_model::num::saturating_u32;
use gpui_kit::{MouseMoveEvent, ObjectFit, PinchEvent, RenderImage, ScrollEvent, Task, img};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// How much larger a notch of the wheel makes the model.
const WHEEL: f32 = 1.2;
/// How much larger a key makes it.
const STEP: f32 = 1.5;
/// The part of a whole turn that it makes when the pointer goes across all of its space.
const ACROSS: f32 = 0.5;
/// The color of what has none: a gray that stands out from a light and a dark theme.
const PLAIN: [u8; 3] = [176, 182, 192];

/// What a picture was drawn for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    view: View,
    /// In pixels of the screen.
    size: (u32, u32),
}

/// A 3D model in its space.
pub(super) struct ModelView {
    entry: FileEntry,
    model: Arc<Model>,
    view: View,
    /// Where the pointer was last, while it turns the model.
    drag: Option<Point<Pixels>>,
    /// Where the space for it is in the window, measured while drawing.
    space: Rc<Cell<Bounds<Pixels>>>,
    /// The picture on screen, what it was drawn for, and whether it is the last one for that, which has smooth edges.
    shown: Option<(Arc<RenderImage>, Asked, bool)>,
    /// The next one, while it is drawn.
    drawing: Keep<Task<()>>,
    is_drawing: bool,
    /// Whether that is one with smooth edges, and what it is drawn for.
    drawing_fine: Option<Asked>,
}

impl Drop for ModelView {
    fn drop(&mut self) {
        // It goes back from the GPU.
        if let Some((image, ..)) = self.shown.take() {
            retire(image);
        }
    }
}

/// It never has a text to show instead.
impl EventEmitter<NoText> for ModelView {}

impl ModelView {
    pub(super) fn new(entry: &FileEntry, model: Arc<Model>, _: &mut Context<Self>) -> Self {
        Self {
            entry: entry.clone(),
            model,
            view: View::default(),
            drag: None,
            space: Rc::default(),
            shown: None,
            drawing: Keep::default(),
            is_drawing: false,
            drawing_fine: None,
        }
    }

    /// Draws the model as it is looked at now, unless that is on screen, or another picture is being drawn: this is asked
    /// again when that is done.
    fn draw(&mut self, scale: f32, cx: &mut Context<Self>) {
        let space = self.space.get().size;
        let pixels = |side: Pixels| saturating_u32((f32::from(side) * scale).round());
        let asked = Asked {
            view: self.view,
            size: (pixels(space.width), pixels(space.height)),
        };
        if self.drawing_fine.is_some_and(|drawn_for| drawn_for != asked) {
            // It takes a while, and nobody is to see it any more.
            self.drawing = Keep::default();
            self.is_drawing = false;
            self.drawing_fine = None;
        }
        if self.is_drawing || asked.size.0 == 0 || asked.size.1 == 0 || !self.model.is_drawn() {
            return;
        }
        let fine = match &self.shown {
            Some((_, shown, true)) if *shown == asked => return,
            // It stands still.
            Some((_, shown, false)) => *shown == asked && self.drag.is_none(),
            // Soon something to see is better than something smooth.
            Some(_) | None => false,
        };
        if !fine && self.shown.as_ref().is_some_and(|(_, shown, _)| *shown == asked) {
            return;
        }
        self.is_drawing = true;
        self.drawing_fine = fine.then_some(asked);
        // It goes with the view.
        let waiting = Arc::new(());
        let waited_for = Arc::downgrade(&waiting);
        let model = self.model.clone();
        let drawing = cx.background_executor().spawn(async move {
            let goes_on = || waited_for.strong_count() > 0;
            model
                .draw(&asked.view, asked.size, PLAIN, fine, goes_on)
                .and_then(|picture| Some((picture.is_whole, image_of(picture)?)))
        });
        self.drawing.hold(cx.spawn(async move |this, cx| {
            let drawn = drawing.await;
            drop(waiting);
            this.update(cx, |this, cx| {
                this.is_drawing = false;
                this.drawing_fine = None;
                if let Some((is_whole, image)) = drawn {
                    this.take(image, asked, fine, is_whole);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Shows `image`, which was drawn for `asked`. A smooth one that isn't whole has less to see than the one before, which
    /// stays then.
    fn take(&mut self, image: Arc<RenderImage>, asked: Asked, fine: bool, is_whole: bool) {
        if fine
            && !is_whole
            && let Some((_, shown, is_last)) = &mut self.shown
            && *shown == asked
        {
            *is_last = true;
        } else if let Some((old, ..)) = self.shown.replace((image, asked, fine)) {
            retire(old);
        }
    }

    /// So many times as large. What is at `at` in the window stays there, or what is in the middle.
    fn zoom(&mut self, times: f32, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let space = self.space.get();
        let short = space.size.width.min(space.size.height).max(px(1.));
        let from = at.map_or_else(Point::default, |at| at - space.center());
        self.view = self.view.zoomed(times, [from.x / short, from.y / short]);
        cx.notify();
    }

    fn on_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.zoom(
            WHEEL.powf(Notches::of_wheel(&event.delta) / NOTCH),
            Some(event.position),
            cx,
        );
        cx.stop_propagation();
    }

    /// Takes hold of the model. A second press shows it as at the start.
    fn on_pointer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard stays in the files, whose arrow keys go on to the next one.
        window.prevent_default();
        if event.click_count == 2 {
            self.view = View::default();
        } else {
            self.drag = Some(event.position);
        }
        cx.notify();
    }

    fn on_pointer_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(from) = self.drag else { return };
        if !event.dragging() {
            return self.let_go(cx);
        }
        self.drag = Some(event.position);
        let (by, space) = (event.position - from, self.space.get().size);
        let short = space.width.min(space.height).max(px(1.));
        self.view = self.view.turned(by.x / short * ACROSS, by.y / short * ACROSS);
        cx.notify();
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    /// The space with the model in it.
    fn stage(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let image = self
            .shown
            .as_ref()
            .map(|(image, ..)| img(image.clone()).object_fit(ObjectFit::Fill).absolute().size_full());
        div()
            .id("preview-model")
            .role(Role::Image)
            .aria_label(t!("3D model: {name}", name = self.entry.name.clone()))
            .aria_description(t!("Drag to turn it, and use the mouse wheel to zoom."))
            .test_support()
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_hidden()
            .map(|stage| {
                if self.drag.is_some() {
                    stage.cursor_grabbing()
                } else {
                    stage.cursor_grab()
                }
            })
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.on_wheel(event, cx)))
            .on_pinch(cx.listener(|this, event: &PinchEvent, _, cx| {
                this.zoom((1. + event.delta).max(0.1), Some(event.position), cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_pointer_down))
            .on_mouse_down(MouseButton::Right, |_, window, _| window.prevent_default())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.on_pointer_move(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .child(measuring(self.space.clone(), cx.entity_id()))
            .children(image)
    }
}

impl Previewer for ModelView {
    fn zoom_with(&mut self, command: ZoomCommand, cx: &mut Context<Self>) -> bool {
        match command {
            ZoomCommand::In => self.zoom(STEP, None, cx),
            ZoomCommand::Out => self.zoom(1. / STEP, None, cx),
            // A model has no size of its own on a screen.
            ZoomCommand::Fit | ZoomCommand::Actual => {
                self.view = View {
                    zoom: 1.,
                    middle: [0.; 2],
                    ..self.view
                };
                cx.notify();
            }
        }
        self.model.is_drawn()
    }
}

impl Render for ModelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_retired(window);
        self.draw(window.scale_factor(), cx);
        let t = theme::tokens(cx).clone();
        let facts = &self.model.facts;
        let count = triangles(facts);
        let size = size_of(facts);
        let line = foot("preview-model-foot", &t)
            .child(
                row_start()
                    .child(word("preview-model-count", Role::Label, count.clone(), count.clone()))
                    .child(word(
                        "preview-model-size",
                        Role::Label,
                        size.clone(),
                        t!("Width, depth and height: {size}", size = size),
                    )),
            )
            .children(self.model.is_drawn().then(|| {
                quiet("preview-model-reset", t!("Reset view"), &t)
                    .tooltip(t!("Drag to turn it, and use the mouse wheel to zoom."))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view = View::default();
                        cx.notify();
                    }))
            }));
        let above = if self.model.is_drawn() {
            self.stage(cx).into_any_element()
        } else {
            let why = t!("This 3D model has too many triangles to be drawn here.");
            let middle = middle("preview-model-too-big", Role::Status, why.clone(), cx);
            let middle = middle.child(kind_picture(&self.entry, cx)).child(sentence(why));
            div().flex_1().min_h_0().child(middle).into_any_element()
        };
        col().size_full().min_h_0().child(above).child(line)
    }
}

/// How many triangles it has, in words.
fn triangles(facts: &Facts) -> SharedString {
    plural(usize::try_from(facts.triangles).unwrap_or(usize::MAX), "triangle").into()
}

/// How wide, deep and high it is.
fn size_of(facts: &Facts) -> SharedString {
    let longest = facts.size.iter().copied().fold(0., f64::max);
    // Three digits of the longest side are enough for all of them, and at least the whole ones are there. Of a flat thing's
    // height there are two, or it would have none.
    let digits_of = |side: f64, enough: f64| (0..6).find(|&digits| side * 10_f64.powi(digits) >= enough).unwrap_or(6);
    let of_longest = digits_of(longest, 100.);
    let [width, depth, height] = facts.size.map(|side| {
        let digits = if side > 0. {
            of_longest.max(digits_of(side, 10.))
        } else {
            of_longest
        };
        let text = decimal(side, usize::try_from(digits).unwrap_or(0));
        // Zeros at the end say nothing.
        let short = text.trim_end_matches('0').trim_end_matches(['.', ',', '٫']);
        if digits > 0 { short.to_owned() } else { text }
    });
    let unit = facts.unit.map(|unit| format!(" {}", unit.sign())).unwrap_or_default();
    format!("{width} × {depth} × {height}{unit}").into()
}

/// A drawn model as GPUI's picture.
fn image_of(picture: Picture) -> Option<Arc<RenderImage>> {
    let Picture {
        width, height, pixels, ..
    } = picture;
    let buffer = image::RgbaImage::from_raw(width, height, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests;
