//! The panes of a tab with the seams between them, which move (`Views/ShellPanesPage.xaml.cs:475-560`). Where each is
//! comes from [`Mosaic`]. Files' `GridSplitter` has no picture of its own: it is the gap between two cards, and the
//! pointer over it says that it moves.

use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::mosaic::{self, Mosaic, Rect, Room, Seam, SeamAt, Spot};
use std::cell::Cell;
use std::rc::Rc;

/// The gap (`ShellPanesPage.xaml.cs:492`).
pub const SEAM: Pixels = px(4.);
/// The least a pane has (`ShellPanesPage.xaml.cs:513`, `MinWidth`).
pub const LEAST: Pixels = px(100.);
/// Narrower or lower than this nobody can work in a pane, so none is made that small. A seam can still be moved further.
const WORKABLE: (f32, f32) = (160., 140.);
/// How far an arrow key moves the seam.
const STEP: Pixels = px(16.);

/// What a person did to a seam.
#[derive(Clone, Debug, PartialEq)]
pub enum SeamEvent {
    /// It moved: its middle is wanted at `to` in `room` ([`Mosaic::drag_seam`]).
    Dragged {
        /// Which one.
        seam: Seam,
        /// Where along the way the panes beside it go.
        to: f32,
        /// What all the panes are in.
        room: Room,
    },
    /// The panes beside it get as much room as each other.
    Evened(Seam),
    /// It was let go of, or a key moved it: where it is now is where it stays.
    Released,
}

/// A seam that is dragged.
#[derive(Clone)]
struct SeamDrag(SeamAt);

/// Drawn under the pointer while a seam is dragged: nothing.
pub struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The room the panes were last drawn in.
#[derive(Default)]
struct Drawn(Cell<Option<Size<Pixels>>>);

impl Global for Drawn {}

/// Whether every pane is big enough to work in with one more at `spot`, in the room the panes have now.
#[must_use]
pub fn fits(mut mosaic: Mosaic<usize>, spot: &Spot<usize>, cx: &App) -> bool {
    let Some(size) = cx.try_global::<Drawn>().and_then(|drawn| drawn.0.get()) else {
        return true;
    };
    // A number that no pane has.
    mosaic.place(usize::MAX, spot);
    let laid = mosaic.laid(&Room {
        rect: rect_of(Bounds::new(Point::default(), size)),
        gap: SEAM.into(),
        least: 0.,
        rtl: false,
    });
    let mut panes = laid.panes.iter();
    panes.all(|(_, pane)| pane.w >= WORKABLE.0 && pane.h >= WORKABLE.1)
}

type Tell = Rc<dyn Fn(SeamEvent, &mut Window, &mut App)>;

/// The `cards` where `mosaic` has their panes, in all the room this gets. `on` hears what is done to the seams.
pub fn panes(
    mosaic: &Mosaic<usize>,
    cards: Vec<(usize, AnyElement)>,
    on: impl Fn(SeamEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let (mosaic, on): (_, Tell) = (mosaic.clone(), Rc::new(on));
    div()
        .size_full()
        .child(fitted(move |bounds, window, cx| laid(&mosaic, cards, bounds, &on, window, cx)).size_full())
        .into_any_element()
}

fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: bounds.left().into(),
        y: bounds.top().into(),
        w: bounds.size.width.into(),
        h: bounds.size.height.into(),
    }
}

fn laid(
    mosaic: &Mosaic<usize>,
    cards: Vec<(usize, AnyElement)>,
    bounds: Bounds<Pixels>,
    on: &Tell,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // Kept in a cell: a change of the global would be told to everyone with each frame.
    if !cx.has_global::<Drawn>() {
        cx.set_global(Drawn::default());
    }
    cx.global::<Drawn>().0.set(Some(bounds.size));
    let room = Room {
        rect: rect_of(bounds),
        gap: SEAM.into(),
        least: LEAST.into(),
        rtl: i18n::is_rtl(),
    };
    let laid = mosaic.laid(&room);
    let at = |rect: Rect| {
        div()
            .absolute()
            .left(px(rect.x) - bounds.left())
            .top(px(rect.y) - bounds.top())
            .w(px(rect.w))
            .h(px(rect.h))
    };
    let cards = cards
        .into_iter()
        .filter_map(|(pane, card)| Some(at(laid.rect_of(pane)?).child(card)))
        .collect::<Vec<_>>();
    let mut seams = Vec::new();
    for (nth, seam_at) in laid.seams.iter().enumerate() {
        seams.push(at(seam_at.rect).child(one_seam(nth, seam_at, &room, on, window, cx)));
    }
    let (dragged, released) = (on.clone(), on.clone());
    let moved = room;
    div()
        .id("fg-split")
        .relative()
        .size_full()
        .on_drag_move(move |event: &DragMoveEvent<SeamDrag>, window, cx| {
            let SeamAt { seam, axis, .. } = event.drag(cx).0.clone();
            let to = match axis {
                mosaic::Axis::Row => event.event.position.x,
                mosaic::Axis::Column => event.event.position.y,
            };
            let (to, room) = (to.into(), moved);
            dragged(SeamEvent::Dragged { seam, to, room }, window, cx);
        })
        .on_drop(move |_: &SeamDrag, window, cx| released(SeamEvent::Released, window, cx))
        .children(cards)
        .children(seams)
        .into_any_element()
}

fn one_seam(
    nth: usize,
    at: &SeamAt,
    room: &Room,
    on: &Tell,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let axis = match at.axis {
        mosaic::Axis::Row => Axis::Horizontal,
        mosaic::Axis::Column => Axis::Vertical,
    };
    let id: ElementId = if nth == 0 {
        "fg-seam".into()
    } else {
        ("fg-seam", nth).into()
    };
    let (keyed, evened) = (on.clone(), on.clone());
    let (at, room, even) = (at.clone(), *room, at.seam.clone());
    seam(id, t!("Resize the panes"), axis, window, cx)
        .on_drag(SeamDrag(at.clone()), |_, _, _, cx| cx.new(|_| NoGhost))
        .on_click(move |event, window, cx| {
            if event.click_count() == 2 {
                evened(SeamEvent::Evened(even.clone()), window, cx);
            }
        })
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let plain = !event.keystroke.modifiers.modified();
            let Some(by) = step(&event.keystroke.key, axis).filter(|_| plain) else {
                return;
            };
            cx.stop_propagation();
            // Away from the first pane is to the left where the text runs from the right.
            let by = if room.rtl && axis == Axis::Horizontal { -by } else { by };
            let (seam, room) = (at.seam.clone(), room);
            let to = at.middle() + f32::from(by);
            keyed(SeamEvent::Dragged { seam, to, room }, window, cx);
            keyed(SeamEvent::Released, window, cx);
        })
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
    id: ElementId,
    label: SharedString,
    axis: Axis,
    window: &mut Window,
    cx: &mut App,
) -> impl ParentElement + StatefulInteractiveElement + IntoElement + use<> {
    let focus = window
        .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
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
