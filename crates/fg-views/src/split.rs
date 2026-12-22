//! Two panes with a seam between them that moves (`Views/ShellPanesPage.xaml.cs:475-560`). Files' `GridSplitter` has no
//! picture of its own: it is the gap between the two cards, and the pointer over it says that it moves.

use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use std::cell::Cell;
use std::rc::Rc;

/// The gap (`ShellPanesPage.xaml.cs:492`).
pub const SEAM: Pixels = px(4.);
/// The least a pane has (`ShellPanesPage.xaml.cs:513`, `MinWidth`).
pub const LEAST: Pixels = px(100.);
/// How far an arrow key moves the seam.
const STEP: Pixels = px(16.);

/// What a person did to the seam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SplitEvent {
    /// It moved: the first pane has this share of the room now.
    Dragged(f32),
    /// Half and half again.
    Evened,
    /// It was let go of, or a key moved it: where it is now is where it stays.
    Released,
}

/// The seam is dragged.
#[derive(Clone)]
struct SeamDrag;

/// Drawn under the pointer while the seam is dragged: nothing.
pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

type Tell = Rc<dyn Fn(SplitEvent, &mut Window, &mut App)>;

/// See [`split`].
#[derive(IntoElement)]
pub struct Split {
    axis: Axis,
    share: f32,
    first: AnyElement,
    second: AnyElement,
    on: Tell,
}

/// `first` and `second` side by side along [`Axis::Horizontal`], or one over the other, the first with `share` of the
/// room; each keeps [`LEAST`]. `on` hears where the seam is put.
pub fn split(
    axis: Axis,
    share: f32,
    first: impl IntoElement,
    second: impl IntoElement,
    on: impl Fn(SplitEvent, &mut Window, &mut App) + 'static,
) -> Split {
    Split {
        axis,
        share,
        first: first.into_any_element(),
        second: second.into_any_element(),
        on: Rc::new(on),
    }
}

/// The share of the first pane when it is `first` long in `room`, the seam's part included.
fn share_of(first: Pixels, room: Pixels) -> f32 {
    let room = room - SEAM;
    if room <= LEAST * 2. {
        return 0.5;
    }
    first.max(LEAST).min(room - LEAST) / room
}

/// How long the first pane would be with the pointer at `at`, in the middle of the seam.
fn length_to(at: Point<Pixels>, room: Bounds<Pixels>, axis: Axis) -> Pixels {
    let to = match axis {
        Axis::Vertical => at.y - room.top(),
        Axis::Horizontal if i18n::is_rtl() => room.right() - at.x,
        Axis::Horizontal => at.x - room.left(),
    };
    to - SEAM / 2.
}

/// How far `key` moves the seam away from the first pane's edge.
#[must_use]
pub fn step(key: &str, axis: Axis) -> Option<Pixels> {
    let on = match (key, axis) {
        ("right", Axis::Horizontal) => !i18n::is_rtl(),
        ("left", Axis::Horizontal) => i18n::is_rtl(),
        ("down", Axis::Vertical) => true,
        ("up", Axis::Vertical) => false,
        _ => return None,
    };
    Some(if on { STEP } else { -STEP })
}

/// The gap between two things side by side ([`Axis::Horizontal`]) or one over the other, which moves when dragged and
/// can be reached with the keyboard.
pub fn seam(
    id: &'static str,
    label: SharedString,
    axis: Axis,
    window: &mut Window,
    cx: &mut App,
) -> impl ParentElement + StatefulInteractiveElement + IntoElement + use<> {
    let focus = window
        .use_keyed_state(id, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let ring = glint_kit::theme::tokens(cx).ring;
    div()
        .id(id)
        .role(Role::Splitter)
        .aria_label(label)
        .aria_orientation(match axis {
            Axis::Horizontal => Orientation::Vertical,
            Axis::Vertical => Orientation::Horizontal,
        })
        .test_support()
        .track_focus(&focus.tab_stop(true))
        .flex_none()
        .map(|seam| match axis {
            Axis::Horizontal => seam.w(SEAM).h_full().cursor_col_resize(),
            Axis::Vertical => seam.h(SEAM).w_full().cursor_row_resize(),
        })
        .rounded_full()
        .focus_visible(move |seam| seam.bg(ring))
}

impl RenderOnce for Split {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            axis,
            share,
            first,
            second,
            on,
        } = self;
        let long = move |bounds: Bounds<Pixels>| bounds.size.along(axis);
        // The keys need the room there is, which only the layout knows.
        let room: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let (probe, keys_room) = (room.clone(), room);
        let (dragged, released, keyed, evened) = (on.clone(), on.clone(), on.clone(), on);
        let pane = |share: f32, shows: AnyElement| {
            let pane = div().flex_basis(px(0.)).flex_grow(share).flex_shrink_1().child(shows);
            match axis {
                Axis::Horizontal => pane.min_w(LEAST).h_full(),
                Axis::Vertical => pane.min_h(LEAST).w_full(),
            }
        };
        let seam = seam("fg-seam", t!("Resize the panes"), axis, window, cx)
            .on_drag(SeamDrag, |_, _, _, cx| cx.new(|_| NoGhost))
            .on_click(move |event, window, cx| {
                if event.click_count() == 2 {
                    evened(SplitEvent::Evened, window, cx);
                }
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let Some(by) = step(&event.keystroke.key, axis).filter(|_| !event.keystroke.modifiers.modified())
                else {
                    return;
                };
                cx.stop_propagation();
                let room = long(keys_room.get());
                // From where it is drawn, which the least a pane has may have moved.
                let first = share_of((room - SEAM) * share, room) * (room - SEAM);
                keyed(SplitEvent::Dragged(share_of(first + by, room)), window, cx);
                keyed(SplitEvent::Released, window, cx);
            });
        let along = match axis {
            Axis::Horizontal => row_start().items_stretch(),
            Axis::Vertical => col(),
        };
        along
            .id("fg-split")
            .relative()
            .size_full()
            .on_drag_move(move |event: &DragMoveEvent<SeamDrag>, window, cx| {
                let room = event.bounds;
                let share = share_of(length_to(event.event.position, room, axis), long(room));
                dragged(SplitEvent::Dragged(share), window, cx);
            })
            .on_drop(move |_: &SeamDrag, window, cx| released(SplitEvent::Released, window, cx))
            .child(
                canvas(move |bounds, _, _| probe.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(pane(share, first))
            .child(seam)
            .child(pane(1. - share, second))
    }
}
