//! The panes of a tab. In Files a tab has one or two of its own (`Views/ShellPanesPage.xaml.cs`); Glint tiles any number
//! of folders in one (`glint_explorer`'s `explorer/sets.rs`), of which GFiles has up to [`MOST`]. This says which are
//! drawn, and does what the commands for them do.
//!
//! A pane has a number while it is on screen, which says nothing about where it is: with the first one closed, number 1
//! is the only one. What needs them in order asks [`shown`].

use fg_views::split::{SEAM, SeamEvent};
use glint_explorer::explorer::{self, Explorer};
use glint_kit::kit::prelude::*;
use glint_model::mosaic::{self, Arrangement, Mosaic, Rect, Room, Side, Spot};

/// Up to this width a window has room for one pane (`Constants.cs:81`, `MultiplePaneWidthThreshold`).
const ONE_PANE_UP_TO: Pixels = px(750.);
/// More in one tab are too small to work in, even on a big screen.
pub(crate) const MOST: usize = 6;

/// Narrower or lower than this nobody can work in a pane, so none is made that small.
const LEAST: (f32, f32) = (160., 140.);

/// Whether the window has room for more than one pane.
pub(crate) fn has_room(window: &Window) -> bool {
    window.viewport_size().width > ONE_PANE_UP_TO
}

/// The active tab's panes as they are drawn: all, or only the one with the keyboard where there is no room (`wide`), or
/// it was given the whole room.
pub(crate) fn shown(wide: bool, cx: &App) -> Mosaic<usize> {
    let e = explorer::explorer(cx).read(cx);
    let mosaic = e.mosaic();
    if wide && mosaic.zoomed().is_none() && mosaic.count() > 1 {
        mosaic.clone()
    } else {
        Mosaic::of(e.active_pane())
    }
}

/// Tells the explorer how many panes the window has room for: what is opened beside a folder where there is none for
/// another one gets a tab.
pub(crate) fn make_room(wide: bool, cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, _| e.set_most_panes(if wide { MOST } else { 1 }));
}

/// One pane more, beside the one with the keyboard along `axis`. As in Files, two panes that are arranged the other way
/// are only arranged this way first.
pub(crate) fn split(axis: Axis, window: &Window, cx: &mut App) {
    if !has_room(window) {
        return;
    }
    let size = window.viewport_size();
    explorer::explorer(cx).update(cx, |e, cx| {
        let (way, how, side) = match axis {
            Axis::Horizontal => (mosaic::Axis::Row, Arrangement::Columns, Side::End),
            Axis::Vertical => (mosaic::Axis::Column, Arrangement::Rows, Side::Bottom),
        };
        let mut mosaic = e.mosaic().clone();
        let panes = mosaic.panes();
        if let [first, _] = panes[..]
            && mosaic.along(first).map(Side::axis) != Some(way)
        {
            let share = mosaic.share_of(first).unwrap_or(0.5);
            mosaic.arrange(how, None);
            mosaic.set_share_of(first, share);
            e.set_mosaic(mosaic, cx);
            return;
        }
        let spot = Spot::Beside(e.active_pane(), side);
        // One more than there is room for would be a tab of its own, which nobody asked for.
        if panes.len() < MOST && has_room_for(mosaic, &spot, size) {
            e.tile_folder(e.current_location().clone(), &spot, cx);
        }
    });
}

/// Whether every pane is big enough with one more at `spot`, in a window as big as `size`.
fn has_room_for(mut mosaic: Mosaic<usize>, spot: &Spot<usize>, size: Size<Pixels>) -> bool {
    // A number that no pane has.
    mosaic.place(usize::MAX, spot);
    let room = Room {
        rect: Rect {
            x: 0.,
            y: 0.,
            w: size.width.into(),
            h: size.height.into(),
        },
        gap: SEAM.into(),
        least: 0.,
        rtl: false,
    };
    let laid = mosaic.laid(&room);
    laid.panes
        .iter()
        .all(|(_, pane)| pane.w >= LEAST.0 && pane.h >= LEAST.1)
}

/// Two panes in the active tab, or only the one with the keyboard.
pub(crate) fn toggle(window: &Window, cx: &mut App) {
    if !has_room(window) {
        return;
    }
    if explorer::explorer(cx).read(cx).is_split() {
        close(false, cx);
    } else {
        split(Axis::Horizontal, window, cx);
    }
}

/// Compares the two panes, or stops; in a tab with one, a second is opened for it.
pub(crate) fn compare(window: &Window, cx: &mut App) {
    let model = explorer::explorer(cx);
    // One that is on can still be ended where only one pane is drawn.
    if !has_room(window) && model.read(cx).compared_panes().is_none() {
        return;
    }
    if !model.read(cx).is_split() {
        split(Axis::Horizontal, window, cx);
    }
    if model.read(cx).is_split() {
        model.update(cx, Explorer::toggle_compare_panes);
    }
}

/// A seam between the active tab's panes was moved.
pub(crate) fn on_seam(event: SeamEvent, cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, cx| match event {
        SeamEvent::Dragged { seam, to, room } => e.drag_seam(&seam, to, &room, cx),
        SeamEvent::Evened(seam) => e.even_out_seam(&seam, cx),
        SeamEvent::Released => e.seam_released(cx),
    });
}

/// Closes the pane with the keyboard, or all the others. The one that stays last is the tab's.
pub(crate) fn close(active: bool, cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, cx| {
        let here = e.active_pane();
        let gone = if active { vec![here] } else { e.on_screen() };
        for pane in gone.into_iter().filter(|pane| active || *pane != here) {
            // The last one is the tab.
            if e.is_split() {
                e.close_pane(pane, cx);
            }
        }
    });
}
