//! The body of the grid: the tiles in their places, the pointer listeners over them and the marquee.

use super::{
    AnyElement, App, Axis, Context, DispatchPhase, FileGrid, FileGridEvent, Flow, HitboxBehavior, InteractiveElement,
    IntoElement, Measured, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuf, PinchEvent, Pixels,
    Point, Rc, Role, Scroll, ScrollEvent, ScrollHandle, ScrollableElement, Size, Slot, SortScope,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, autoscroll, canvas, div, empty, fitted, pane, px,
    settle, size, t, theme, tile,
};
use crate::components::file_list::gone;
use crate::components::file_list::name_click::NameClick;
use crate::i18n;

/// The tiles in a view of `room`, in what scrolls them. Made when the room is known, so what is scrolled into view, and
/// which tiles are, is told by the frame it is drawn in.
fn content(
    frame: &Rc<tile::Frame>,
    scroll: &Scroll,
    room: Size<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let flow = frame.plan.flow();
    let screen = f32::from(match flow {
        Flow::Across => room.height,
        Flow::Down => room.width,
    });
    let along = scroll.lay(&frame.plan, screen);
    let length = frame.plan.length();
    let whole = match flow {
        Flow::Across => size(px(frame.edge), px(length)),
        // Columns that don't fill the view begin at its start all the same.
        Flow::Down => size(px(length.max(screen)), room.height),
    };
    let tiles = tile::drawn(frame, (along, along + screen), f32::from(whole.width), window, cx);
    let content = div()
        .relative()
        .flex_none()
        .w(whole.width)
        .h(whole.height)
        .children(tiles);
    let rows = div()
        .id("file-grid-rows")
        .size_full()
        .track_scroll(&scroll.handle)
        .child(content);
    match flow {
        Flow::Across => rows.overflow_y_scroll(),
        Flow::Down => rows.overflow_x_scroll().wheel_from_end(i18n::is_rtl()),
    }
    .into_any_element()
}

impl FileGrid {
    /// The tiles, and over them what a folder with none says, the marquee and the pointer taps.
    pub(super) fn body(
        &self,
        frame: &Rc<tile::Frame>,
        scope: SortScope,
        empty: Option<empty::Empty>,
        m: &Measured,
        tokens: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let list = fitted({
            let (frame, scroll) = (frame.clone(), self.scroll.clone());
            move |bounds, window, cx| content(&frame, &scroll, bounds.size, window, cx)
        })
        .size_full();
        // How a folder's tiles arrive is the pane's stage's to say (`crate::stage`): into a folder, out of one. A
        // change of their size is the grid's own: only the tiles zoom, under a header that stays.
        let list = div().size_full().relative().child(self.gone(frame)).child(list);
        let list = crate::stage::stage(&self.zooming, self.zoom_cue.clone(), list);

        let name = if scope.in_search {
            t!("Search results")
        } else if scope.recycled() {
            t!("Recycle Bin")
        } else {
            t!("Files")
        };
        let body = div()
            .id("file-grid-body")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("file-grid")
                    .role(Role::ListBox)
                    .aria_label(name)
                    .test_support()
                    .size_full()
                    .on_mouse_down(MouseButton::Left, cx.listener(FileGrid::background_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(FileGrid::background_down))
                    .on_mouse_down(MouseButton::Middle, cx.listener(FileGrid::background_down))
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, event: &MouseUpEvent, _, cx| {
                            if std::mem::take(&mut this.pointed.menu_waits) {
                                cx.emit(FileGridEvent::BackgroundContextMenu {
                                    position: event.position,
                                    shift: event.modifiers.shift,
                                });
                            }
                        }),
                    )
                    .child(list),
            );
        let body = match frame.plan.flow() {
            Flow::Across => body.vertical_scrollbar(&self.scroll.handle),
            Flow::Down => body.horizontal_scrollbar(&self.scroll.handle),
        };
        body.children(empty.map(|empty| {
            let tab = self.explorer.read(cx).pane_tab_id(self.pane);
            div().absolute().inset_0().child(empty::view(&empty, tab, cx))
        }))
        .children(self.marquee_rect(tokens))
        .child(self.taps(m.width, m.body_height, cx))
        // The middle button's scrolling: its mark, and the window's pointer while it lasts.
        .children(
            self.autoscroll
                .as_ref()
                .map(|scroll| autoscroll::layer(scroll, cx.weak_entity(), cx)),
        )
    }

    /// The layer under the tiles that draws the ones that went.
    fn gone(&self, frame: &tile::Frame) -> impl IntoElement + use<> {
        let (gone, along) = frame.settle.as_ref().map_or((Vec::new(), (1., 0.)), |(settle, along)| {
            (settle.gone().to_vec(), (*along, settle.down(*along)))
        });
        let (rtl, flow) = (i18n::is_rtl(), frame.plan.flow());
        gone::layer(&self.settle.painted, &self.scroll.handle, gone, move |gone, place| {
            settle::going(gone, along, place, flow, rtl)
        })
    }

    /// The middle button went down at `at`, on a tile of `opens` (the folder or archive its click opens in a new
    /// tab) or of nothing to open, or on the empty part: the body scrolls with it.
    pub(super) fn middle_down(
        &mut self,
        opens: Option<PathBuf>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        autoscroll::press(self, at, opens, self.scrolls(), window, cx);
    }

    /// What scrolls the tiles, and which way.
    pub(super) fn scrolls(&self) -> (ScrollHandle, Axis) {
        let axis = match pane::flow_of(self.layout) {
            Flow::Across => Axis::Vertical,
            Flow::Down => Axis::Horizontal,
        };
        (self.scroll.handle.clone(), axis)
    }

    /// The marquee being dragged, as a rectangle over the body (clipped to it): from where it started in the
    /// content, so it stays with the tiles as the body scrolls, to the pointer.
    fn marquee_rect(&self, tokens: &theme::Tokens) -> Option<impl IntoElement> {
        let marquee = self.marquee.as_ref().filter(|marquee| marquee.shown)?;
        let view = self.view()?;
        let (start, end) = (marquee.start, view.in_content(marquee.pointer));
        let covered = view.on_screen(Slot {
            x: start.x.min(end.x),
            y: start.y.min(end.y),
            width: (end.x - start.x).abs(),
            height: (end.y - start.y).abs(),
        });
        // Kept to the body, so it neither draws over the header nor grows past the window.
        let shown = covered.intersect(&view.body);
        let at = shown.origin - view.body.origin;
        // An accent outline over a faint accent fill.
        let mark = div()
            .id("file-grid-marquee")
            .test_support()
            .absolute()
            .left(at.x)
            .top(at.y)
            .w(shown.size.width)
            .h(shown.size.height)
            .rounded(theme::size::RADIUS_SM)
            .border_1()
            .border_color(tokens.primary.opacity(0.8))
            .bg(tokens.primary.opacity(0.15));
        Some(div().absolute().inset_0().overflow_hidden().child(mark))
    }

    /// An invisible element over the body that measures it and listens to the window's pointer: the width and
    /// height for the layout, the Ctrl+wheel (which must be taken before the list scrolls with it) and the pinch
    /// where nothing drawn in front of the grid takes them, and the button going up anywhere after a press.
    fn taps(&self, drawn_width: f32, drawn_height: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let body = self.body.clone();
        let busy = self.busy.clone();
        let name_click = self.name_click.clone();
        canvas(
            // Where the zoom is the grid's: not under what is drawn in front of it (Quick Look, a menu).
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, cx| {
                let was = body.replace(bounds);
                let size_changed = (f32::from(bounds.size.width) - drawn_width).abs() > 0.5
                    || (f32::from(bounds.size.height) - drawn_height).abs() > 0.5;
                if size_changed || was.origin != bounds.origin {
                    // The grid was laid out for another size: draw it again for this one.
                    let view = view.clone();
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
                NameClick::hear_presses(&name_click, window);
                let moved = view.clone();
                let moving = busy.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && moving.get() {
                        moved.update(cx, |this, cx| this.pointer_moved(event, cx)).ok();
                    }
                });
                let released = view.clone();
                let pressing = busy.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && pressing.get() {
                        released
                            .update(cx, |this, cx| this.pointer_released(event, window, cx))
                            .ok();
                    }
                });
                let (wheeled, grid) = (view.clone(), hitbox.id);
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    // Only an active listener can stop the list scrolling too: the capture phase comes first.
                    if phase == DispatchPhase::Capture && event.modifiers.control && grid.should_handle_scroll(window) {
                        wheeled.update(cx, |this, cx| this.ctrl_wheel(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
                let pinched = view;
                // Tested as the wheel is: hover would say no while the keyboard was used last.
                window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture && grid.should_handle_scroll(window) {
                        pinched.update(cx, |this, cx| this.pinched(event, cx)).ok();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
