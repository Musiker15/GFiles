//! The info pane beside the page (`Views/MainPage.xaml:243-268`): Glint's preview of what is selected, in Files' card,
//! with an edge that moves. Glint's other place for it, the foot of the sidebar, isn't one here.

use crate::pairs;
use crate::window::FilesWindow;
use fg_theme::palette;
use fg_views::split::{NoGhost, SEAM, seam, step};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::num::nearest_f32;
use glint_views::components::preview::{MIN_WIDTH, PreviewPane};
use glint_views::components::wallpaper;
use std::cell::Cell;
use std::rc::Rc;

/// How wide it is until someone moves its edge: Files has 250 px, Glint's previewers need [`MIN_WIDTH`].
const WIDTH: Pixels = px(MIN_WIDTH);
/// How narrow it gets where the files need the room (`MainPage.xaml:441`, `InfoPane.xaml`'s `MinWidth`).
const NARROWEST: Pixels = px(90.);
/// What the files keep beside it (`MainPage.xaml:188`).
const FILES: Pixels = px(208.);
const RADIUS: Pixels = px(8.);

/// Whether a window of this size shows the pane where it is on (`Views/MainPage.xaml.cs:486-493`): not on the `home`
/// page, unless there are two panes (`dual`), and not in a small window.
pub(crate) fn fits(window: Size<Pixels>, home: bool, dual: bool) -> bool {
    let (wide, high) = (window.width, window.height);
    let big_enough = (wide > px(450.) && high > px(450.)) || (wide > px(700.) && high > px(360.));
    (!home || dual) && big_enough
}

/// The width kept for the pane when its edge is put where it would be `wide`, in a row of `room`.
fn width_in(wide: Pixels, room: Pixels) -> Pixels {
    wide.min(room - FILES - SEAM).max(px(MIN_WIDTH))
}

fn width(cx: &App) -> Pixels {
    state::settings(cx)
        .preview_width
        .map_or(WIDTH, |kept| px(nearest_f32(kept)))
}

fn keep_width(width: Option<Pixels>, cx: &mut App) {
    let width = width.map(|width| f64::from(f32::from(width)));
    if state::settings(cx).preview_width != width {
        state::update(cx, |settings| settings.preview_width = width);
    }
}

impl FilesWindow {
    /// Makes the pane when it is wanted and has room, and lets go of it when not: Windows' previewers are windows of
    /// their own, which close with it. Until it is first wanted there is none, so that the start doesn't wait for it.
    pub(crate) fn follow_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dual = pairs::shown(pairs::has_room(window, cx), cx).count() > 1;
        let room = size(pairs::width_of(window, cx), window.viewport_size().height);
        let fits = fits(room, Self::shows_a_page(cx), dual);
        self.commands.update(cx, |bar, cx| bar.set_info_fits(fits, cx));
        let shows = fits && state::settings(cx).preview.show_preview_pane;
        if shows != self.info.is_some() {
            self.info = shows.then(|| cx.new(|cx| PreviewPane::new(window, cx)));
            cx.notify();
        }
    }
}

/// The pane's edge is dragged.
struct EdgeDrag;

/// `page` with the info pane after it: at its right, or at its left where the text runs from the right.
#[derive(IntoElement)]
pub(crate) struct WithInfo {
    pub(crate) page: AnyElement,
    pub(crate) pane: Entity<PreviewPane>,
}

impl RenderOnce for WithInfo {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        // The keys need the room there is, which only the layout knows.
        let room: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let probe = room.clone();
        let edge = seam(
            "fg-info-edge".into(),
            t!("Resize the info pane"),
            Axis::Horizontal,
            window,
            cx,
        )
        .on_drag(EdgeDrag, |_, _, _, cx| cx.new(|_| NoGhost))
        .on_click(|event, _, cx| {
            if event.click_count() == 2 {
                keep_width(None, cx);
            }
        })
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let by = step(&event.keystroke.key, Axis::Horizontal);
            let Some(by) = by.filter(|_| !event.keystroke.modifiers.modified()) else {
                return;
            };
            cx.stop_propagation();
            let room = room.get().size.width;
            keep_width(Some(width_in(width_in(width(cx), room) - by, room)), cx);
        });
        row_start()
            .items_stretch()
            .id("fg-with-info")
            .relative()
            .size_full()
            .on_drag_move(|event: &DragMoveEvent<EdgeDrag>, _, cx| {
                let (at, row) = (event.event.position.x, event.bounds);
                let from_end = if i18n::is_rtl() {
                    at - row.left()
                } else {
                    row.right() - at
                };
                keep_width(Some(width_in(from_end - SEAM / 2., row.size.width)), cx);
            })
            .child(
                canvas(move |bounds, _, _| probe.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(div().flex_1().min_w(FILES).h_full().child(self.page))
            .child(edge)
            .child(
                div()
                    .id("fg-info")
                    .test_support()
                    .flex_basis(width(cx))
                    .flex_grow(0.)
                    .flex_shrink_1()
                    .min_w(NARROWEST)
                    .h_full()
                    .rounded(RADIUS)
                    .border_1()
                    .border_color(p.card_stroke)
                    .relative()
                    .bg(p.info_pane)
                    .children(wallpaper::pane(cx))
                    .overflow_hidden()
                    .child(self.pane),
            )
    }
}
