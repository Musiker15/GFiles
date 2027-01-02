//! The heads of the columns, dragged to another place: the column goes where its head is let go.
//!
//! Only where an app offers every column ([`Habits::all_columns`](glint_model::habits::Habits::all_columns)): Glint's
//! stand in one order.

use super::header::{ROOM, Way};
use super::pointer::DRAG_AFTER;
use super::sideways::Across;
use super::{FileList, Frame, Track, layout};
use crate::i18n;
use crate::kit::prelude::*;
use crate::theme::Tokens;
use glint_model::columns::ColumnId;

/// A head that is held.
pub(super) struct Moving {
    id: ColumnId,
    /// Where the pointer was when it went down.
    from: Point<Pixels>,
    /// Where it would land, once it is dragged. Until then this is a click.
    to: Option<Landing>,
}

/// Where a head lands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Landing {
    Before(ColumnId),
    Last,
}

/// The column a track is.
fn column_of(track: Track) -> Option<ColumnId> {
    match track {
        Track::Column { id, .. } => Some(id),
        Track::Name | Track::Where => None,
    }
}

impl FileList {
    /// The head of the column `id`, which can be dragged. While it is away, it is faint.
    pub(super) fn movable(&self, head: Stateful<Div>, id: ColumnId, cx: &mut Context<Self>) -> Stateful<Div> {
        let away = self
            .moving
            .as_ref()
            .is_some_and(|moving| moving.id == id && moving.to.is_some());
        head.when(away, |head| head.opacity(0.4)).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.moving = Some(Moving {
                    id,
                    from: event.position,
                    to: None,
                });
                cx.notify();
            }),
        )
    }

    /// The line that says where the head being dragged would land, for the head of `id` when that is beside it. None
    /// where the column would stay.
    pub(super) fn landing_line(&self, frame: &Frame, id: ColumnId, t: &Tokens) -> Option<impl IntoElement + use<>> {
        let moving = self.moving.as_ref()?;
        let to = moving.to?;
        let mut columns = frame.tracks.iter().copied().filter_map(column_of);
        let last = columns.clone().next_back() == Some(id);
        columns.find(|id| *id == moving.id);
        let stays = match to {
            Landing::Before(next) => next == moving.id || columns.next() == Some(next),
            Landing::Last => columns.next().is_none(),
        };
        let behind = to == Landing::Last;
        if stays || (to != Landing::Before(id) && !(behind && last)) {
            return None;
        }
        // In the middle of the gap. Where the columns scroll there is none behind the last, which ends where they do.
        let out = if behind && frame.across.is_some() { 0. } else { -1.75 };
        let line = div()
            .id("file-list-landing")
            .absolute()
            .top_0()
            .h_full()
            .w(px(2.))
            .rounded_full()
            .bg(t.primary);
        let line = if behind == i18n::is_rtl() {
            line.left(space(out))
        } else {
            line.right(space(out))
        };
        Some(line.test_support())
    }

    /// While a head is held, a layer over the whole list takes the pointer, as for an edge.
    pub(super) fn moving_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let moving = self.moving.as_ref()?;
        let dropped = |this: &mut Self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>| {
            this.drop_head(event.position, window, cx);
        };
        let layer = div()
            .id("file-list-moving")
            .absolute()
            .inset_0()
            // A click on the head is still one: it sorts.
            .when(moving.to.is_some(), |layer| layer.occlude().cursor_grabbing())
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    // It was let go before this layer was there to hear it.
                    this.moving = None;
                    cx.notify();
                    return;
                }
                this.drag_head(event.position, window, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(dropped))
            .on_mouse_up_out(MouseButton::Left, cx.listener(dropped));
        Some(layer)
    }

    /// The pointer moved while a head is held: past the usual way, it is on its way to where the pointer is.
    pub(super) fn drag_head(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let area = self.area.get();
        let Some(moving) = self.moving.as_mut() else { return };
        let gone = at - moving.from;
        if moving.to.is_none() && f32::from(gone.x).hypot(f32::from(gone.y)) < DRAG_AFTER {
            return;
        }
        let width_of = |track: &Track| match *track {
            Track::Column { id, width } => Some((id, f32::from(width))),
            Track::Name | Track::Where => None,
        };
        let columns: Vec<_> = self.frame.tracks.iter().filter_map(width_of).collect();
        let from_end = if i18n::is_rtl() {
            at.x - area.left()
        } else {
            area.right() - at.x
        };
        // The header's gap and its padding are the same.
        let gap = f32::from(space(ROOM).to_pixels(window.rem_size()));
        // Where not all have room, some are past the end, and some behind the names. What is dropped on the names is first.
        let past_the_end = self.frame.across.map_or(px(0.), Across::to_come);
        let on_the_names = self
            .frame
            .across
            .is_some_and(|across| from_end > across.shown + px(gap));
        let before = if on_the_names {
            columns.first().map(|(id, _)| *id)
        } else {
            layout::lands_before(&columns, gap, gap, f32::from(from_end + past_the_end))
        };
        let to = before.map_or(Landing::Last, Landing::Before);
        if moving.to != Some(to) {
            moving.to = Some(to);
            cx.notify();
        }
        self.bring_columns(at, window, cx);
    }

    /// The head is let go: its column stands there from now on.
    fn drop_head(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // A quick pointer leaves the list without a move that says so.
        self.drag_head(at, window, cx);
        let Some(moving) = self.moving.take() else { return };
        cx.notify();
        let before = match moving.to {
            None => return,
            Some(Landing::Before(id)) => Some(id),
            Some(Landing::Last) => None,
        };
        self.put_column(moving.id, before, cx);
    }

    /// Puts the column `id` before `before`, or behind the others.
    pub(super) fn put_column(&self, id: ColumnId, before: Option<ColumnId>, cx: &mut Context<Self>) {
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            // As a sort does: it acts on the pane the keyboard is in.
            explorer.focus_pane(pane, cx);
            explorer.move_column(id, before, cx);
        });
    }

    /// Where the column `id` can go by one place among those in sight, to the left first. `columns` are all that were
    /// chosen: one that a narrow list leaves out is gone past with the one before it.
    pub(super) fn moves_of(&self, id: ColumnId, columns: &[ColumnId]) -> Vec<Way> {
        let in_sight: Vec<ColumnId> = self.frame.tracks.iter().copied().filter_map(column_of).collect();
        let Some(at) = in_sight.iter().position(|one| *one == id) else {
            return Vec::new();
        };
        let mirrored = i18n::is_rtl();
        let back = at.checked_sub(1).and_then(|at| in_sight.get(at)).map(|before| Way {
            left: !mirrored,
            id,
            before: Some(*before),
        });
        let on = in_sight.get(at + 1).map(|next| {
            let mut after = columns.iter().skip_while(|one| *one != next).skip(1);
            Way {
                left: mirrored,
                id,
                before: after.find(|one| **one != id).copied(),
            }
        });
        let mut ways: Vec<Way> = back.into_iter().chain(on).collect();
        ways.sort_by_key(|way| !way.left);
        ways
    }
}
