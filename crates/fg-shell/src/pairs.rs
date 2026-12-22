//! The panes of a tab. In Files a tab has one or two of its own (`Views/ShellPanesPage.xaml.cs`); Glint tiles any number
//! of folders in one (`glint_explorer`'s `explorer/sets.rs`), of which GFiles has two. This says which are drawn, and
//! does what the commands for them do.
//!
//! A pane has a number while it is on screen, which says nothing about where it is: with the first one closed, number 1
//! is the only one. What needs the first and the second asks [`shown`].

use fg_views::split::SplitEvent;
use glint_explorer::explorer::{self, Explorer};
use glint_kit::kit::prelude::*;
use glint_model::mosaic::{self, Arrangement, Mosaic, Rect, Room, Side, Spot};

/// Up to this width a window has room for one pane (`Constants.cs:81`, `MultiplePaneWidthThreshold`).
const ONE_PANE_UP_TO: Pixels = px(750.);

/// Whether the window has room for two panes.
pub(crate) fn has_room(window: &Window) -> bool {
    window.viewport_size().width > ONE_PANE_UP_TO
}

/// The panes that are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shown {
    /// The first one's number and the second one's, in reading order.
    pub(crate) panes: [Option<usize>; 2],
    /// Which of them has the keyboard.
    pub(crate) active: usize,
    /// Side by side ([`Axis::Horizontal`]; Files calls it split vertically), or one over the other.
    pub(crate) axis: Axis,
    /// How much of the room the first one has, 0 to 1.
    pub(crate) share: f32,
}

/// The active tab's panes: both, or only the one with the keyboard where there is no room (`wide`), or it was given the
/// whole room.
pub(crate) fn shown(wide: bool, cx: &App) -> Shown {
    let e = explorer::explorer(cx).read(cx);
    let (here, mosaic) = (e.active_pane(), e.mosaic());
    let order = mosaic.panes();
    let [first, second, ..] = order[..] else {
        return only(here);
    };
    if !wide || mosaic.zoomed().is_some() {
        return only(here);
    }
    Shown {
        panes: [Some(first), Some(second)],
        active: usize::from(here != first),
        axis: axis_of(mosaic, first),
        share: mosaic.share_of(first).unwrap_or(0.5),
    }
}

fn only(pane: usize) -> Shown {
    Shown {
        panes: [Some(pane), None],
        active: 0,
        axis: Axis::Horizontal,
        share: 0.5,
    }
}

fn axis_of(mosaic: &Mosaic<usize>, first: usize) -> Axis {
    match mosaic.along(first).map(Side::axis) {
        Some(mosaic::Axis::Column) => Axis::Vertical,
        _ => Axis::Horizontal,
    }
}

/// Tells the explorer how many panes the window has room for: what is opened beside a folder where there is room for one
/// gets a tab.
pub(crate) fn make_room(wide: bool, cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, _| e.set_most_panes(if wide { 2 } else { 1 }));
}

/// Two panes in the active tab, arranged along `axis`; with two there already, only arranged so.
pub(crate) fn split(axis: Axis, window: &Window, cx: &mut App) {
    if !has_room(window) {
        return;
    }
    explorer::explorer(cx).update(cx, |e, cx| {
        let here = e.active_pane();
        if !e.is_split() {
            let side = match axis {
                Axis::Horizontal => Side::End,
                Axis::Vertical => Side::Bottom,
            };
            e.tile_folder(e.current_location().clone(), &Spot::Beside(here, side), cx);
            return;
        }
        let mut mosaic = e.mosaic().clone();
        let Some(&first) = mosaic.panes().first() else { return };
        if axis_of(&mosaic, first) == axis {
            return;
        }
        let share = mosaic.share_of(first).unwrap_or(0.5);
        let how = match axis {
            Axis::Horizontal => Arrangement::Columns,
            Axis::Vertical => Arrangement::Rows,
        };
        mosaic.arrange(how, None);
        mosaic.set_share_of(first, share);
        e.set_mosaic(mosaic, cx);
    });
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

/// The seam between the active tab's panes was moved.
pub(crate) fn on_seam(event: SplitEvent, cx: &mut App) {
    /// A room to say the share in.
    const ROOM: Room = Room {
        rect: Rect {
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
        },
        gap: 0.,
        least: 0.,
        rtl: false,
    };
    explorer::explorer(cx).update(cx, |e, cx| {
        let Some(seam) = e.mosaic().laid(&ROOM).seams.first().map(|at| at.seam.clone()) else {
            return;
        };
        match event {
            SplitEvent::Dragged(share) => e.drag_seam(&seam, share, &ROOM, cx),
            SplitEvent::Evened => e.even_out_seam(&seam, cx),
            SplitEvent::Released => e.seam_released(cx),
        }
    });
}

/// Closes the pane with the keyboard, or the other one. The one that stays is the tab's.
pub(crate) fn close(active: bool, cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, cx| {
        let here = e.active_pane();
        let Some(other) = e.other_pane(here) else { return };
        e.close_pane(if active { here } else { other }, cx);
    });
}
