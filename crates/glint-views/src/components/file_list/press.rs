//! A press on a row or on the empty part and what it opens or selects, and resting the pointer on a row.

use super::HeadPart;
use super::{FileList, FileListEvent};
use crate::components::clicks::{self, SELECTS_AFTER, Spot};
use crate::explorer::OpenHow;
use crate::kit::prelude::*;
use glint_model::entries::{is_archive_file, is_recycled};
use glint_model::habits::habits;
use glint_model::paths::in_archive_path;
use std::path::Path;
use std::time::{Duration, Instant};

impl FileList {
    /// This list takes the keyboard, and its pane becomes the one the keys and the toolbar act on.
    pub(super) fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
    }

    /// A button pressed on row `i`: Ctrl toggles, Shift selects from the anchor, a plain press selects only it (but
    /// keeps a selection of several until release, so it can be dragged), a double-click opens, the right button
    /// selects it if it isn't and asks for its menu, the middle button opens a folder in a new tab. The pointer came to
    /// the folder `path`, or left it. Its row says what the folder holds (read ahead) only while the pointer is on it,
    /// so the row is drawn again when there is something to say, and not otherwise: moving over the plain rows draws
    /// nothing.
    pub(super) fn hover_folder_row(&mut self, path: &Path, hovered: bool, cx: &mut Context<Self>) {
        let on = self.hovered_folder.as_deref() == Some(path);
        if hovered == on {
            return;
        }
        if hovered {
            self.hovered_folder = Some(path.to_path_buf());
        } else {
            self.hovered_folder = None;
        }
        if self.peeks.has(path) {
            cx.notify();
        }
    }

    /// The pointer came to row `i`, or left it: resting there finds out what isn't known about its item, so its
    /// menu opens knowing it. Leaving before the wait is over asks nothing.
    /// Where resting selects, the item is selected after a second.
    pub(super) fn rest_on_row(&mut self, i: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let entry = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .and_then(|tab| tab.rows.get(i).cloned());
        if let Some(entry) = entry
            && self.pointed.comes_to(&entry.path, hovered)
        {
            if habits().hover_selects {
                let path = entry.path.clone();
                self.pointed.selecting = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SELECTS_AFTER).await;
                    this.update_in(cx, |this, window, cx| this.select_rested(&path, window, cx))
                        .ok();
                }));
            }
            self.pointed.resting = crate::aware::rest_on(entry, cx);
        }
    }

    /// The pointer has rested on `path` for a second. The list doesn't take the keyboard for it.
    fn select_rested(&mut self, path: &Path, window: &Window, cx: &mut Context<Self>) {
        if self.press.is_none() && self.marquee.is_none() && self.dragging.is_empty() {
            clicks::select_rested(self.pane, path, &self.explorer.clone(), window, cx);
        }
    }

    /// `item`, or the empty part, in what the list shows now.
    fn spot(&self, item: Option<&Path>, cx: &App) -> Option<Spot> {
        Spot::in_pane(self.pane, item, self.explorer.read(cx))
    }

    /// A press on a line under a file's row (a line of it that matched the search): the file's row is pressed, and
    /// the file's preview shows the line (`spot`: the file and its line). Pressed twice, the line opens in the
    /// editor Settings names, at that line. The "more matching lines" line (`expands`: the file) lists the rest of
    /// them under the row instead.
    pub(super) fn hit_down(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        spot: Option<&(String, u64)>,
        expands: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let after_expanding = self
            .expanded_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(600));
        if let (MouseButton::Left, true, false, Some((path, line))) =
            (event.button, event.click_count >= 2, after_expanding, spot)
            && !in_archive_path(path)
        {
            cx.stop_propagation();
            self.take_focus(window, cx);
            self.open_at_line(path, *line, cx);
            return;
        }
        self.row_down(row, event, window, cx);
        if event.button != MouseButton::Left {
            return;
        }
        // One press on a line shows it, whatever one press on its file does.
        if let Some(press) = &mut self.press {
            press.opens = None;
        }
        if let Some((path, line)) = spot {
            crate::components::preview::spot(cx, path, *line);
        }
        if let Some(path) = expands {
            self.expanded_at = Some(Instant::now());
            let tab = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.id);
            if let Some(tab) = tab {
                self.explorer
                    .update(cx, |explorer, cx| explorer.expand_hits(tab, path, cx));
            }
        }
    }

    /// Opens `path` in the editor Settings names, at `line` (from 1); with none named, in the file's own app.
    fn open_at_line(&mut self, path: &str, line: u64, cx: &mut Context<Self>) {
        let how = match crate::state::editor(cx) {
            Some(editor) => OpenHow::EditorAt { editor, line },
            None => OpenHow::Default,
        };
        self.explorer.update(cx, |explorer, cx| {
            explorer.open_on_disk(Path::new(path), &how, cx).detach();
        });
    }

    pub(super) fn row_down(&mut self, i: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.take_focus(window, cx);
        let Some((rows, selection)) = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .map(|tab| (tab.rows.clone(), tab.selection.clone()))
        else {
            return;
        };
        let Some(entry) = rows.get(i).cloned() else { return };
        self.pointed.selecting = None;
        let additive = event.modifiers.control || event.modifiers.platform;
        match event.button {
            MouseButton::Middle => {
                let opens = ((entry.dir || is_archive_file(&entry)) && !is_recycled(&entry)).then_some(entry.path);
                self.middle_down(opens, event.position, window, cx);
            }
            MouseButton::Right => {
                if !selection.contains(&entry.path) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(entry.path.as_path()), cx));
                }
                cx.emit(FileListEvent::ContextMenu {
                    target: Some(entry.path),
                    at: Some(event.position),
                    shift: event.modifiers.shift,
                });
            }
            MouseButton::Left => {
                let spot = self.spot(Some(&entry.path), cx);
                if clicks::one_too_many(&self.pointed.last_press, spot.as_ref(), event) {
                    return;
                }
                // The first click of what may be a double-click reads a folder ahead.
                if entry.dir {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.prefetch_folder(&entry.path, cx));
                }
                let keep =
                    !event.modifiers.shift && !additive && selection.contains(&entry.path) && selection.len() > 1;
                self.explorer.update(cx, |explorer, cx| {
                    if event.modifiers.shift {
                        explorer.select_range(&rows, i, additive, cx);
                    } else if additive {
                        explorer.toggle_selected(&entry.path, cx);
                    } else if keep {
                        // The pressed item takes the focus and the anchor while the selection stays, so all of it can
                        // be dragged; it narrows on release.
                        explorer.set_focus(Some(entry.path.as_path()), Some(entry.path.as_path()), cx);
                    } else {
                        explorer.select_only(Some(entry.path.as_path()), cx);
                    }
                });
                let twice = self.pointed.last_press.again(spot, event);
                let explorer = self.explorer.read(cx);
                let one_click = clicks::one_click_opens(&entry, explorer);
                let opens = clicks::opens_when_let_go(&entry, event, explorer).then(|| entry.clone());
                self.begin_press(keep.then(|| entry.path.clone()), opens, event.position);
                if twice && !one_click {
                    self.press = None;
                    self.explorer
                        .update(cx, |explorer, cx| explorer.open_entry(&entry, cx).detach());
                }
            }
            MouseButton::Navigate(_) => {}
        }
    }

    /// A press on the check box of row `i`: it alone goes into the selection or out of it.
    pub(super) fn box_down(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        self.press = None;
        self.pointed.selecting = None;
        self.pointed.last_press.forget();
        let tab = self.explorer.read(cx).pane_tab(self.pane);
        if let Some(entry) = tab.and_then(|tab| tab.rows.get(i).cloned()) {
            self.explorer
                .update(cx, |explorer, cx| explorer.toggle_selected(&entry.path, cx));
        }
    }

    /// A button went down on a group's header: where every layout is offered, the left one selects the group (with Ctrl
    /// too), or closes and opens it on its arrow, and the right one opens its menu. Elsewhere a header is an empty part of the list.
    pub(super) fn head_down(
        &mut self,
        group: usize,
        part: HeadPart,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !habits().all_layouts {
            return;
        }
        cx.stop_propagation();
        self.take_focus(window, cx);
        if super::press_on_head(self.pane, group, part, event, window, cx) {
            return;
        }
        let add = event.modifiers.control || event.modifiers.platform;
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            if let Some(rows) = explorer.pane_tab(pane).map(|tab| tab.rows.clone()) {
                explorer.select_group(&rows, group, add, cx);
            }
        });
    }

    /// A press on the empty part of the list: without Ctrl or Shift it clears the selection, and dragging from here
    /// draws a rectangle that selects the rows it crosses (added to what was selected with Ctrl), the list scrolling
    /// while the pointer is held near its top or bottom. A double-click goes to the folder above where that is the
    /// habit.
    pub(super) fn background_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        match event.button {
            MouseButton::Left => {
                let spot = self.spot(None, cx);
                if self.pointed.last_press.again(spot, event) && clicks::goes_up(event, window) {
                    self.explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
                    return;
                }
                let additive = event.modifiers.control || event.modifiers.platform;
                if !additive && !event.modifiers.shift {
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
                self.begin_marquee(event.position, additive, cx);
            }
            MouseButton::Right => {
                self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                cx.emit(FileListEvent::ContextMenu {
                    target: None,
                    at: Some(event.position),
                    shift: false,
                });
            }
            MouseButton::Middle => self.middle_down(None, event.position, window, cx),
            MouseButton::Navigate(_) => {}
        }
    }

    /// The button is let go: a press kept on one item of a selection narrows to it, and one that opens its item does
    /// so now, if the list still shows the folder it was in.
    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if let Some(path) = press.narrow_to {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
        }
        if let Some(entry) = press.opens
            && self
                .pointed
                .last_press
                .was_on(self.spot(Some(&entry.path), cx).as_ref())
        {
            self.explorer
                .update(cx, |explorer, cx| explorer.open_entry(&entry, cx).detach());
        }
    }
}
