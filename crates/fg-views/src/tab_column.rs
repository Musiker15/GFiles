//! The tabs below each other at the side of the window, for those who want them there: the tabs of [`crate::tab_bar`],
//! which does everything with them, in a column that can be made wider and narrower.

use crate::choices::choices;
use crate::sidebar;
use crate::split::{seam, step};
use crate::tab_bar::TabBar;
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};

/// How wide it is at first, and how narrow and wide it gets with the tabs' names.
const WIDTH: Pixels = px(220.);
const NARROWEST: Pixels = px(120.);
const WIDEST: Pixels = px(480.);
/// With their pictures alone.
const PICTURES: Pixels = px(52.);
/// What it leaves the page of the window.
const LEAST_PAGE: Pixels = px(300.);
/// Dragged to less than this, it shows only those.
const FOLDS_BELOW: Pixels = px(88.);
/// The strip at its edge that is dragged.
const HANDLE: Pixels = px(6.);

/// How wide it is, in every window of the app.
pub struct Width(Pixels);

impl Global for Width {}

/// How wide it is.
#[must_use]
pub fn width(cx: &App) -> Pixels {
    cx.try_global::<Width>().map_or(WIDTH, |width| width.0)
}

/// Says when a window of this app has its tabs at the top whatever is chosen, as a small one in front.
struct Never(fn(&App) -> bool);

impl Global for Never {}

/// Has the tabs at the top in every window while `when` is true.
pub fn never_while(cx: &mut App, when: fn(&App) -> bool) {
    cx.set_global(Never(when));
}

/// How wide it is in `window`, where the page and the sidebar have room beside it: as wide as it was made, less where that is
/// too much, down to the pictures alone. None where the tabs stand at the top.
#[must_use]
pub fn width_in(window: &Window, cx: &App) -> Option<Pixels> {
    if !choices(cx).side_tabs || cx.try_global::<Never>().is_some_and(|never| (never.0)(cx)) {
        return None;
    }
    fitted(
        width(cx),
        window.viewport_size().width - sidebar::taken(cx) - LEAST_PAGE,
    )
}

/// How wide the sidebar may get in `window` without taking room from the tabs. None where they stand at the top.
pub(crate) fn room_beside(window: &Window, cx: &App) -> Option<Pixels> {
    width_in(window, cx).map(|width| window.viewport_size().width - width - LEAST_PAGE)
}

/// How much of the width `wanted` there is in `room`.
fn fitted(wanted: Pixels, room: Pixels) -> Option<Pixels> {
    if room >= NARROWEST {
        Some(wanted.min(room))
    } else {
        (room >= PICTURES).then_some(PICTURES)
    }
}

/// Whether a column as wide as this has room for the pictures of the tabs alone.
pub(crate) fn is_narrow(width: Pixels) -> bool {
    width < NARROWEST
}

/// Makes it this wide, or as wide as it gets, or only wide enough for pictures.
pub fn set_width(cx: &mut App, width: Pixels) {
    let width = if width < FOLDS_BELOW {
        PICTURES
    } else {
        width.clamp(NARROWEST, WIDEST)
    };
    if width != self::width(cx) {
        cx.set_global(Width(width));
        cx.refresh_windows();
    }
}

/// How wide it is after a key that moves its edge `by` this much. Between the pictures and the narrowest names there is
/// nothing.
fn moved(now: Pixels, by: Pixels) -> Pixels {
    if now < NARROWEST {
        if by > px(0.) { NARROWEST } else { now }
    } else if now == NARROWEST && by < px(0.) {
        PICTURES
    } else {
        (now + by).max(NARROWEST)
    }
}

/// The drag of its edge.
struct ResizeDrag;

/// Drawn under the pointer while the edge is dragged: nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The column, in a window whose tabs are `bar`'s. It is nothing while they are above.
pub struct TabColumn {
    bar: Entity<TabBar>,
    _bar_changed: Subscription,
}

impl TabColumn {
    /// The column for the tabs of `bar`.
    pub fn new(bar: Entity<TabBar>, cx: &mut Context<Self>) -> Self {
        Self {
            _bar_changed: cx.observe(&bar, |_, _, cx| cx.notify()),
            bar,
        }
    }

    /// The strip that is dragged to make it wider or narrower, or moved with the arrow keys. A double click gives it its
    /// own width back.
    fn handle(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let bar = seam(
            "fg-tabs-handle".into(),
            t!("Resize the tabs"),
            Axis::Horizontal,
            window,
            cx,
        );
        let strip = div().absolute().top_0().bottom_0().w(HANDLE).child(
            bar.on_drag(ResizeDrag, |_, _, _, cx| cx.new(|_| NoGhost))
                .on_click(|event, _, cx| {
                    if event.click_count() == 2 {
                        set_width(cx, WIDTH);
                    }
                })
                .on_key_down(|event: &KeyDownEvent, window, cx| {
                    let by = step(&event.keystroke.key, Axis::Horizontal);
                    if let Some(by) = by.filter(|_| !event.keystroke.modifiers.modified()) {
                        cx.stop_propagation();
                        let now = width_in(window, cx).unwrap_or_else(|| width(cx));
                        set_width(cx, moved(now, by));
                    }
                }),
        );
        if i18n::is_rtl() {
            strip.left_0()
        } else {
            strip.right_0()
        }
    }
}

impl Render for TabColumn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(width) = width_in(window, cx) else {
            return Empty.into_any_element();
        };
        let p = palette(cx);
        let tabs = self.bar.update(cx, |bar, cx| bar.column(window, cx));
        div()
            .id("fg-tab-column")
            .test_support()
            .relative()
            .flex_none()
            .w(width)
            .h_full()
            .px(px(8.))
            .pb(px(8.))
            .text_color(p.text)
            .on_drag_move(|event: &DragMoveEvent<ResizeDrag>, _, cx| {
                let to = event.event.position.x;
                let width = if i18n::is_rtl() {
                    event.bounds.right() - to
                } else {
                    to - event.bounds.left()
                };
                set_width(cx, width);
            })
            .child(tabs)
            .child(Self::handle(window, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_get_past_the_widths_there_are_none_of() {
        let by = px(10.);
        assert_eq!(moved(px(200.), -by), px(190.));
        assert_eq!(moved(px(125.), -by), NARROWEST);
        assert_eq!(moved(NARROWEST, -by), PICTURES);
        assert_eq!(moved(PICTURES, -by), PICTURES);
        assert_eq!(moved(PICTURES, by), NARROWEST);
        assert_eq!(moved(NARROWEST, by), px(130.));
    }

    #[test]
    fn it_gives_way_where_there_is_little_room() {
        assert_eq!(fitted(px(220.), px(500.)), Some(px(220.)));
        assert_eq!(fitted(px(220.), px(150.)), Some(px(150.)));
        assert_eq!(fitted(px(220.), px(119.)), Some(PICTURES));
        assert_eq!(fitted(PICTURES, px(500.)), Some(PICTURES));
        assert_eq!(fitted(px(220.), px(51.)), None);
    }
}
