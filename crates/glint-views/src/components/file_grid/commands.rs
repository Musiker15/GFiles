//! What the keyboard does on the grid: a key no binding took, Enter, Ctrl+Enter and the menu key.

use super::{
    Context, FileGrid, FileGridEvent, Instant, KeyDownEvent, Path, Window, i18n, inset, is_archive_file, is_recycled,
    point, theme,
};
use crate::components::cursor::cursor_move;
use glint_model::location::Location;

impl FileGrid {
    /// A key that no binding took: the keys the grid and the list share.
    pub(super) fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // The rename box has its keys: the arrows and letters typed there move no tile.
        if self.is_renaming() {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };

        // The arrows, the pages, Home and End.
        if !modifiers.alt
            && let Some(step) = cursor_move(&keystroke.key, i18n::is_rtl())
        {
            let Some(view) = self.view() else {
                return;
            };
            let at = Self::focus_index(&rows, &selection);
            let aside = self
                .aside
                .take()
                .filter(|(path, _)| Some(path.as_path()) == selection.focus());
            let aside = aside.map(|(_, aside)| aside);
            if let Some((to, aside)) = view.plan.step_aside(step, at, view.screen(), aside) {
                cx.stop_propagation();
                let Some(path) = rows.get(to).map(|entry| entry.path.clone()) else {
                    return;
                };
                self.aside = aside.map(|aside| (path.clone(), aside));
                // Arrows select; with Shift they extend from the anchor; with Ctrl they only move the cursor.
                if modifiers.shift {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_range(&rows, to, ctrl, cx));
                } else if ctrl {
                    // Only the cursor moves; the view follows it when it is drawn.
                    self.explorer
                        .update(cx, |explorer, cx| explorer.set_focus(Some(path.as_path()), None, cx));
                } else {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
                }
            }
            return;
        }

        match (keystroke.key.as_str(), ctrl, modifiers.alt) {
            // Ctrl+Space: the focused item in or out of the selection.
            ("space", true, false) => {
                if let Some(focus) = selection.focus().map(Path::to_path_buf) {
                    cx.stop_propagation();
                    self.explorer
                        .update(cx, |explorer, cx| explorer.toggle_selected(&focus, cx));
                }
            }
            // Escape clears the filter, else the selection, which is the answer in a program's dialog and stays there.
            ("escape", false, false) => {
                let searching = self
                    .explorer
                    .read(cx)
                    .pane_tab(self.pane)
                    .filter(|tab| tab.find.is_some() || !tab.filter.is_empty())
                    .map(|tab| tab.id);
                if let Some(tab) = searching {
                    cx.stop_propagation();
                    // The filter goes, and a search's results end with it.
                    self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
                } else if !selection.is_empty() && self.explorer.read(cx).choosing().is_none() {
                    cx.stop_propagation();
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
            }
            // Type-ahead: jump to the next name starting with what was typed; one letter repeated cycles.
            _ if !ctrl && !modifiers.alt => {
                let typed = keystroke
                    .key_char
                    .as_deref()
                    .filter(|text| text.chars().count() == 1 && *text != " ");
                if let Some(typed) = typed {
                    let at = Self::focus_index(&rows, &selection);
                    if let Some(found) = self.type_ahead.find(typed, Instant::now(), at, &rows) {
                        cx.stop_propagation();
                        if let Some(path) = rows.get(found).map(|entry| entry.path.clone()) {
                            self.explorer
                                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Enter: opens what is selected.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_selection(self.pane, cx));
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    pub(super) fn open_selected_in_tabs(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let folders: Vec<Location> = rows
            .iter()
            .filter(|entry| selection.contains(&entry.path))
            .filter(|entry| (entry.dir || is_archive_file(entry)) && !is_recycled(entry))
            .map(|entry| Location::from_path(entry.path.clone()))
            .collect();
        self.explorer.update(cx, |explorer, cx| {
            for folder in folders {
                explorer.open_in_new_tab(folder, cx);
            }
        });
    }

    /// Shift+F10 or the menu key: the menu of what is selected, at the focused tile's bottom-start corner (the
    /// bottom left in English, the bottom right in Arabic), kept inside the body. With no tile focused, at the first one
    /// selected; with nothing selected, the folder's.
    pub(super) fn keyboard_menu(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let first = || rows.iter().position(|entry| selection.contains(&entry.path));
        let Some(at) = Self::focus_index(&rows, &selection).or_else(first) else {
            // The folder's own menu, near the top of the tiles.
            let (body, rem) = (self.body.get(), theme::rem_size(cx));
            let start = if i18n::is_rtl() {
                body.right() - rem * 1.5
            } else {
                body.left() + rem * 1.5
            };
            let position = point(start, body.top() + rem * 0.5);
            cx.emit(FileGridEvent::BackgroundContextMenu { position, shift: false });
            return;
        };
        let (Some(entry), Some(view), Some(metrics)) = (rows.get(at), self.view(), self.metrics) else {
            return;
        };
        let tile = view.on_screen(inset(view.plan.slot(at), metrics.inset));
        let corner = if i18n::is_rtl() {
            tile.bottom_right()
        } else {
            tile.bottom_left()
        };
        let body = view.body;
        let at = point(
            corner.x.clamp(body.left(), body.right()),
            corner.y.clamp(body.top(), body.bottom()),
        );
        cx.emit(FileGridEvent::ContextMenu {
            path: entry.path.clone(),
            position: at,
            shift: false,
        });
    }
}
