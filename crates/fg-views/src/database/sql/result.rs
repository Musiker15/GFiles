//! What a statement gave: its rows as a table, and what is in the cell that is looked at.

use super::super::Host;
use super::super::cell::{CellView, Look, Of};
use super::super::edits::{AsSeen, Edits};
use super::super::grid::{Grid, Wish};
use super::super::rows::Copied;
use fg_database::{Page, Rows, Session};
use glint_kit::kit::prelude::*;
use glint_kit::kit::{TableEvent, TableSelection};
use glint_kit::t;
use glint_views::clipboard;
use gpui_kit::component::menu::ContextMenuExt as _;
use std::rc::Rc;
use std::sync::Arc;

const CELL: Pixels = px(300.);
const CELL_LEAST: Pixels = px(180.);

/// The view.
pub(crate) struct ResultView {
    rows: Arc<Rows>,
    grid: Entity<TableState<Grid>>,
    cell: Entity<CellView>,
    copying: Option<Task<()>>,
    _subscriptions: [Subscription; 3],
}

impl ResultView {
    /// Shows `rows`, whose cells show what `page` says.
    pub(super) fn new(
        (rows, page): (Rows, Page),
        session: Session,
        edits: Entity<Edits>,
        host: Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let table = Arc::new(rows.table());
        let grid = cx.new(|cx| {
            let grid = Grid::of_result(session.clone(), table.clone(), edits.clone(), page);
            TableState::new(grid, window, cx)
                .col_movable(false)
                .row_selectable(true)
                .cell_selectable(true)
                .loop_selection(false)
        });
        let cell = cx.new(|cx| CellView::new(session, table, edits, host, window, cx));
        let subscriptions = [
            cx.observe(&grid, |_, _, cx| cx.notify()),
            cx.subscribe_in(&grid, window, |this, _, event: &TableEvent, window, cx| match *event {
                TableEvent::SelectCell(row, column) => this.look_at(row, column, window, cx),
                TableEvent::RightClickedCell(row, column) => this.clicked(row, column, cx),
                _ => {}
            }),
            cx.subscribe_in(&grid, window, |this, _, wish: &Wish, window, cx| {
                if let Wish::Copy(has_names) = wish {
                    this.copy(*has_names, window, cx);
                }
            }),
        ];
        Self {
            rows: Arc::new(rows),
            grid,
            cell,
            copying: None,
            _subscriptions: subscriptions,
        }
    }

    /// What it shows.
    pub(super) const fn rows(&self) -> &Arc<Rows> {
        &self.rows
    }

    fn look_at(&mut self, row: usize, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.rows.rows.get(row).and_then(|row| row.get(column));
        let look = value.map(|value| Look {
            of: Of::Value(value.clone()),
            column,
            row: None,
            can_change: false,
            seen: AsSeen::new(),
        });
        self.cell.update(cx, |cell, cx| cell.look(look, window, cx));
    }

    fn clicked(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        self.grid.update(cx, |grid, cx| {
            grid.delegate_mut().clicked = Some((row, column));
            let selected = grid.selected_range(cx);
            if !selected.is_some_and(|(rows, columns)| rows.contains(&row) && columns.contains(&column)) {
                grid.set_selection(TableSelection::Cell(row, column), cx);
            }
        });
    }

    /// Copies what is selected.
    fn copy(&mut self, has_names: bool, window: &mut Window, cx: &mut Context<Self>) {
        let grid = self.grid.read(cx);
        let Some((rows, columns)) = grid.selected_range(cx) else {
            return;
        };
        let has_names = has_names || matches!(grid.selection(), TableSelection::Column(_));
        let is_one = !has_names && rows.start() == rows.end() && columns.start() == columns.end();
        let places = *rows.start()..(*rows.end() + 1).min(self.rows.rows.len());
        let (columns, all) = (Vec::from_iter(columns), self.rows.clone());
        let text = cx.background_spawn(async move { all.text(places, &columns, has_names) });
        self.copying = Some(cx.spawn_in(window, async move |this, cx| {
            let text = text.await;
            this.update_in(cx, |this, window, cx| {
                this.copying = None;
                if clipboard::copy_text(cx, text.clone()).is_ok() {
                    cx.set_global(Copied { text, is_one });
                } else {
                    window.push_notification(clipboard::not_copied(t!("Couldn't copy the text")), cx);
                }
            })
            .ok();
        }));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Keystroke { modifiers, key, .. } = &event.keystroke;
        let is_control = modifiers.control && !modifiers.alt && !modifiers.shift;
        if !is_control || !self.grid.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        match key.as_str() {
            "c" => self.copy(false, window, cx),
            "a" => self.grid.update(cx, TableState::select_all),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// What it shows, for tests.
    #[cfg(test)]
    pub(crate) fn lines(&self, cx: &App) -> Vec<String> {
        let grid = self.grid.read(cx).delegate();
        let line = |row| {
            let cells = (0..self.rows.columns.len()).map(|column| grid.said(row, column, cx).to_string());
            cells.collect::<Vec<_>>().join("|")
        };
        (0..grid.length(cx)).map(line).collect()
    }

    /// Selects a cell and has the keyboard there.
    #[cfg(test)]
    pub(crate) fn select(&mut self, row: usize, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.update(cx, |grid, cx| {
            grid.set_selection(TableSelection::Cell(row, column), cx);
            grid.focus_handle(cx).focus(window, cx);
        });
        self.look_at(row, column, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn cell_text(&self, cx: &App) -> Option<String> {
        self.cell.read(cx).shown(cx)
    }
}

impl Render for ResultView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let grid = self.grid.clone();
        let table = DataTable::new(&self.grid)
            .bordered(false)
            .accessibility_label(t!("Result"));
        let rows = div()
            .id("fg-database-result-menu")
            .size_full()
            .min_w_0()
            .on_key_down(cx.listener(Self::on_key))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.button == MouseButton::Right {
                    // Unless a cell is hit there is no menu.
                    this.grid.update(cx, |grid, _| grid.delegate_mut().clicked = None);
                }
            }))
            .child(table)
            .context_menu(move |menu, _, cx| grid.read(cx).delegate().menu(&grid.downgrade(), menu, cx));
        h_resizable("fg-database-result")
            .child(resizable_panel().child(rows))
            .child(
                resizable_panel()
                    .size(CELL)
                    .size_range(CELL_LEAST..Pixels::MAX)
                    .child(self.cell.clone()),
            )
    }
}
