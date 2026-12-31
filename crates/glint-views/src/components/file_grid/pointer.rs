//! What the pointer does on the grid: a press on a tile and what it turns into, the rectangle that selects, and
//! zooming.

use super::{
    Arc, Context, DRAG_AFTER, FileEntry, FileGrid, FileGridEvent, Flow, Instant, MARQUEE_AFTER, MARQUEE_EDGE,
    MARQUEE_TICK, Marquee, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PathBuf, PinchEvent,
    Pixels, Point, Press, ScrollEvent, Window, is_archive_file, is_archived, is_recycled, scrub,
};
use crate::components::file_list::{HeadPart, press_on_head};

use crate::components::clicks::{self, SELECTS_AFTER, Spot};
use crate::kit::prelude::App;
use glint_model::habits::habits;

impl FileGrid {
    /// `item`, or the empty part, in what the grid shows now.
    fn spot(&self, item: Option<&Path>, cx: &App) -> Option<Spot> {
        Spot::in_pane(self.pane, item, self.explorer.read(cx))
    }

    /// The pointer has rested on `path` for a second. The grid doesn't take the keyboard for it.
    fn select_rested(&mut self, path: &Path, window: &Window, cx: &mut Context<Self>) {
        if self.press.is_none() && self.marquee.is_none() && self.dragging.is_none() {
            clicks::select_rested(self.pane, path, &self.explorer.clone(), window, cx);
        }
    }

    /// A press on tile `index`, and the double-click that opens.
    pub(super) fn tile_down(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging = None;
        self.pointed.selecting = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index).cloned() else {
            return;
        };
        let additive = event.modifiers.control || event.modifiers.platform;
        match event.button {
            // The middle button scrolls; its click opens the folder (or archive) in a new tab.
            MouseButton::Middle => {
                let opens = ((entry.dir || is_archive_file(&entry)) && !is_recycled(&entry)).then_some(entry.path);
                self.middle_down(opens, event.position, window, cx);
            }
            // Right-click keeps a selection the item is in, else selects it alone.
            MouseButton::Right => {
                if !selection.contains(&entry.path) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(entry.path.as_path()), cx));
                }
                // It may drag the selection. Let go on the spot, it opens the menu.
                self.pointed.menu_waits = true;
                self.press = Some(Press {
                    at: event.position,
                    button: MouseButton::Right,
                    narrow_to: None,
                    opens: None,
                });
                self.sync_busy();
            }
            MouseButton::Left => {
                let spot = self.spot(Some(&entry.path), cx);
                if clicks::one_too_many(&self.pointed.last_press, spot.as_ref(), event) {
                    return;
                }
                let keep =
                    !event.modifiers.shift && !additive && selection.contains(&entry.path) && selection.len() > 1;
                self.explorer.update(cx, |explorer, cx| {
                    // The first click of what may be a double-click reads the folder ahead.
                    if entry.dir {
                        explorer.prefetch_folder(&entry.path, cx);
                    }
                    if event.modifiers.shift {
                        explorer.select_range(&rows, index, additive, cx);
                    } else if additive {
                        explorer.toggle_selected(&entry.path, cx);
                    } else if keep {
                        // The others stay selected until release (so all of them can be dragged); the focus and the
                        // anchor move to this one at once.
                        explorer.set_focus(Some(entry.path.as_path()), Some(entry.path.as_path()), cx);
                    } else {
                        explorer.select_only(Some(entry.path.as_path()), cx);
                    }
                });
                let twice = self.pointed.last_press.again(spot, event);
                let explorer = self.explorer.read(cx);
                let one_click = clicks::one_click_opens(&entry, explorer);
                self.press = Some(Press {
                    at: event.position,
                    button: MouseButton::Left,
                    narrow_to: keep.then(|| entry.path.clone()),
                    opens: clicks::opens_when_let_go(&entry, event, explorer).then(|| entry.clone()),
                });
                self.sync_busy();
                if twice && event.click_count == 2 && !one_click {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.open_entry(&entry, cx).detach());
                }
            }
            MouseButton::Navigate(_) => {}
        }
    }

    /// A press on the check box of tile `index`: it alone goes into the selection or out of it.
    pub(super) fn box_down(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        self.press = None;
        self.pointed.selecting = None;
        self.pointed.last_press.forget();
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        self.sync_busy();
        if let Some(entry) = self.snapshot(cx).and_then(|(rows, _)| rows.get(index).cloned()) {
            self.explorer
                .update(cx, |explorer, cx| explorer.toggle_selected(&entry.path, cx));
        }
    }

    /// The button went up on tile `index`: a right-click asks for the menu.
    pub(super) fn tile_context_menu(&mut self, index: usize, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.pointed.menu_waits) {
            return;
        }
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        if let Some(entry) = rows.get(index) {
            cx.emit(FileGridEvent::ContextMenu {
                path: entry.path.clone(),
                position: event.position,
                shift: event.modifiers.shift,
            });
        }
    }

    /// Resting on any tile finds out what isn't known about its item (`aware::rest_on`), and selects it where that is
    /// the habit. Hovering a folder tile reads
    /// it ahead; leaving it lets go. A video tile gets its scrub overlay while the pointer is on it, and only then.
    pub(super) fn tile_hover(&mut self, index: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index) else {
            return;
        };
        // Resting on a tile finds out what isn't known about its item, so its menu opens knowing it;
        // leaving before the wait is over asks nothing.
        let path = entry.path.clone();
        if self.pointed.comes_to(&path, hovered) {
            self.pointed.resting = crate::aware::rest_on(entry.clone(), cx);
            self.pointed.selecting = habits().hover_selects.then(|| {
                let path = path.clone();
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SELECTS_AFTER).await;
                    this.update_in(cx, |this, window, cx| this.select_rested(&path, window, cx))
                        .ok();
                })
            });
        }
        if scrub::scrubbable(entry) && self.layout.zooms() {
            if hovered {
                let photo = self.plan.as_ref().and_then(|plan| plan.square(index));
                let thumb = photo.unwrap_or(self.thumb);
                self.scrub.enter(entry, thumb, window.scale_factor(), cx);
                cx.notify();
            } else if self.scrub.leave(&path) {
                cx.notify();
            }
            return;
        }
        // The other files only rest (above): there is nothing to read ahead.
        if !entry.dir {
            return;
        }
        self.explorer.update(cx, |explorer, cx| {
            if hovered {
                explorer.hover_folder(&path, cx);
            } else {
                explorer.leave_folder();
            }
        });
    }

    /// A press on the empty part: without Ctrl or Shift it clears the selection, and dragging draws a marquee that
    /// selects what it covers, added to what was selected with Ctrl. A double-click goes to the folder above where that
    /// is the habit.
    pub(super) fn background_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        if event.button == MouseButton::Middle {
            self.middle_down(None, event.position, window, cx);
        }
        self.pointed.menu_waits = event.button == MouseButton::Right;
        if event.button != MouseButton::Left {
            return;
        }
        let spot = self.spot(None, cx);
        if self.pointed.last_press.again(spot, event) && clicks::goes_up(event, window) {
            self.explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
            return;
        }
        if !event.modifiers.control && !event.modifiers.shift {
            self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
        }
        let base = if event.modifiers.control {
            self.snapshot(cx)
                .map(|(_, selection)| selection.iter().map(Path::to_path_buf).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let Some(view) = self.view() else {
            return;
        };
        self.marquee = Some(Marquee {
            start: view.in_content(event.position),
            pointer: event.position,
            base,
            shown: false,
            last: None,
        });
        // Held near an edge the tiles scroll to, the body scrolls, and what comes into view is covered too.
        self.marquee_scroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MARQUEE_TICK).await;
                if this.update(cx, FileGrid::marquee_scroll_tick).is_err() {
                    break;
                }
            }
        }));
        self.sync_busy();
    }

    /// A button went down on a group's head: the left one selects the group (with Ctrl too), or closes and opens it on its
    /// arrow, and the right one opens its menu.
    pub(super) fn head_down(
        &mut self,
        group: usize,
        part: HeadPart,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        if press_on_head(self.pane, group, part, event, window, cx) {
            return;
        }
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        let add = event.modifiers.control || event.modifiers.platform;
        let pane = self.pane;
        // The keyboard goes to the group's first item, which can be far from here: the view stays.
        self.scrolled_to = self.explorer.update(cx, |explorer, cx| {
            explorer.select_group(&rows, group, add, cx);
            let tab = explorer.pane_tab(pane)?;
            tab.selection.focus().map(Path::to_path_buf)
        });
    }

    /// The pointer moved with a marquee under way.
    fn marquee_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.stop_pointer();
            cx.notify();
            return;
        }
        let here = self.view().map(|view| view.in_content(event.position));
        let (Some(here), Some(marquee)) = (here, &mut self.marquee) else {
            return;
        };
        marquee.pointer = event.position;
        // Small movements are a click on the empty part, not a marquee.
        let moved =
            (here.x - marquee.start.x).abs() >= MARQUEE_AFTER || (here.y - marquee.start.y).abs() >= MARQUEE_AFTER;
        if moved {
            marquee.shown = true;
        }
        if marquee.shown {
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// Selects what the marquee covers now: the tiles under its rectangle, with what was selected at the start when
    /// Ctrl was held. The first tile it covers is the anchor, the last the focus.
    fn marquee_apply(&mut self, cx: &mut Context<Self>) {
        let (Some(view), Some((rows, _))) = (self.view(), self.snapshot(cx)) else {
            return;
        };
        let Some(marquee) = &self.marquee else {
            return;
        };
        let hits = view.plan.hits(marquee.start, view.in_content(marquee.pointer));
        let (first, last) = (hits.first().copied(), hits.last().copied());
        let summary = (hits.len(), first, last);
        if marquee.last == Some(summary) {
            return;
        }
        let mut chosen = marquee.base.clone();
        chosen.extend(hits.iter().filter_map(|&i| rows.get(i)).map(|entry| entry.path.clone()));
        let path_of = |i: Option<usize>| i.and_then(|i| rows.get(i)).map(|entry| entry.path.clone());
        let (anchor, focus) = (path_of(first), path_of(last));
        if let Some(marquee) = &mut self.marquee {
            marquee.last = Some(summary);
        }
        self.explorer.update(cx, |explorer, cx| {
            explorer.set_selection(chosen, anchor.as_deref(), focus.as_deref(), cx);
        });
    }

    /// Every so often while a marquee is held near an edge the tiles scroll to: scroll that way by half a line.
    fn marquee_scroll_tick(&mut self, cx: &mut Context<Self>) {
        let (Some(view), Some(metrics), Some(marquee)) = (self.view(), self.metrics, &self.marquee) else {
            return;
        };
        if !marquee.shown {
            return;
        }
        let pointer = view.in_content(marquee.pointer);
        let at = match view.plan.flow() {
            Flow::Across => pointer.y,
            Flow::Down => pointer.x,
        } - view.along;
        let edge = metrics.rem * MARQUEE_EDGE;
        let step = if at < edge {
            -1.0
        } else if at > view.screen() - edge {
            1.0
        } else {
            return;
        };
        let most = (view.plan.length() - view.screen()).max(0.0);
        let to = (view.along + step * metrics.row_height / 2.0).clamp(0.0, most);
        if (to - view.along).abs() > f32::EPSILON {
            self.set_scroll_top(to);
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// The pointer moved with a press, a marquee or a drag out under way: far enough, and a press is a drag.
    pub(super) fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.marquee.is_some() {
            self.marquee_moved(event, cx);
            return;
        }
        // The drag out is over once the pointer moves with the button up (nothing moves while Windows has it).
        if self.press.is_none() && self.dragging.is_some() {
            if event.pressed_button.is_none() {
                self.end_drag(cx);
            }
            return;
        }
        let Some(press) = &self.press else {
            self.sync_busy();
            return;
        };
        if event.pressed_button != Some(press.button) {
            self.press = None;
            self.sync_busy();
            return;
        }
        let (dx, dy) = (
            f32::from(event.position.x - press.at.x),
            f32::from(event.position.y - press.at.y),
        );
        if dx.hypot(dy) < DRAG_AFTER {
            return;
        }
        self.press = None;
        self.pointed.menu_waits = false;
        self.pointed.last_press.forget();
        self.sync_busy();
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let chosen: Vec<&FileEntry> = rows.iter().filter(|entry| selection.contains(&entry.path)).collect();
        if chosen.is_empty() {
            return;
        }
        let paths: Vec<PathBuf> = chosen.iter().map(|entry| entry.path.clone()).collect();
        let from_archive = chosen.iter().any(|entry| is_archived(entry));
        // The dragged items show dim (`dragging`) until the drag is over; out of an archive they are extracted
        // first, so those wait for their copies and aren't dimmed.
        if !from_archive {
            self.dragging = Some(Arc::new(chosen.iter().map(|entry| entry.path.clone()).collect()));
            self.sync_busy();
            cx.notify();
        }
        cx.emit(FileGridEvent::DragStart { paths, from_archive });
    }

    /// A button went up anywhere: a press on a multi-selection that wasn't a drag narrows to its item, and a
    /// marquee ends. A press that opens its item does so now.
    pub(super) fn pointer_released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Right && self.press.take_if(|press| press.button == event.button).is_some() {
            self.sync_busy();
        }
        if event.button != MouseButton::Left {
            return;
        }
        if self.marquee.as_ref().is_some_and(|marquee| marquee.shown) {
            self.pointed.last_press.forget();
            self.marquee_apply(cx);
        }
        let pressed = self.press.is_some();
        let (narrow, opens) = self
            .press
            .take()
            .map_or((None, None), |press| (press.narrow_to, press.opens));
        if pressed {
            let opens = opens.is_some();
            self.name_click.update(cx, |click, cx| click.release(opens, window, cx));
        }
        let had_marquee = self.marquee.is_some();
        self.marquee = None;
        self.marquee_scroll = None;
        self.sync_busy();
        if had_marquee {
            cx.notify();
        }
        if let Some(path) = narrow {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
        }
        // One click opens it, if the grid still shows the folder it was in.
        if let Some(entry) = opens
            && self
                .pointed
                .last_press
                .was_on(self.spot(Some(&entry.path), cx).as_ref())
        {
            self.explorer
                .update(cx, |explorer, cx| explorer.open_entry(&entry, cx).detach());
        }
    }

    /// Ctrl+wheel over the grid: bigger tiles (wheel up, away from you, as in Explorer) or smaller ones, and out
    /// to the list past the smallest ([`Self::zoom_by`]).
    pub(super) fn ctrl_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_wheel(&event.delta), event.position, cx);
    }

    /// A touchpad's pinch over the grid: the fingers apart for bigger tiles, as the wheel.
    pub(super) fn pinched(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_pinch(event.delta), event.position, cx);
    }

    /// This pane's tiles `steps` sizes bigger (smaller below zero), or medium again for 0. The other pane's stay. Names
    /// and cards have sizes the app keeps, so there the key goes on to it.
    pub(super) fn zoom_tiles(&mut self, steps: i64, cx: &mut Context<Self>) {
        if !self.layout.zooms() {
            cx.propagate();
            return;
        }
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            let tab = explorer.pane_tab_id(pane);
            explorer.zoom_grid(steps, Some(tab), cx);
        });
    }

    /// The zoom, by the wheel or a pinch: `delta` in the wheel's measure (above zero for bigger), the pointer at
    /// `at`. It changes how the folder is laid out, never which folder it is: tiles go a size bigger or smaller
    /// a notch, and a notch out past the smallest is the list ([`FileGridEvent::ZoomOut`]), with the item under
    /// the pointer where it was. At the biggest the pane's stage gives a little, once a spin
    /// ([`FileGridEvent::Limit`]).
    fn zoom_by(&mut self, delta: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        // Tiles move to other rows as they zoom, which would make the rename box anew. Names have no zoom.
        if self.is_renaming() || !self.layout.zooms() {
            return;
        }
        let turn = self.wheel.turn(delta, Instant::now());
        if turn.steps == 0 {
            return;
        }
        let explorer = self.explorer.read(cx);
        let tab = Some(explorer.pane_tab_id(self.pane));
        let inward = turn.steps > 0;
        if explorer.zoomed_size(turn.steps, tab, cx) != explorer.tile_size(tab, cx) {
            self.zoom_tiles(turn.steps, cx);
        } else if !inward {
            let anchor = self.anchor_at(Some(at));
            cx.emit(FileGridEvent::ZoomOut { anchor });
        } else if self.wheel.first_bump() {
            cx.emit(FileGridEvent::Limit { inward });
        }
    }
}
