//! What the view of the rows does to change them. All of it only is gathered in [`Edits`].

use super::super::cell::{Look, Of};
use super::super::edits::{Cell, Edits, Put, put};
use super::super::grid::{Editing, Leaves, Shown};
use super::super::why;
use super::Rows;
use fg_database::{Line, RowChange, RowId, Value, cells_of, text_of};
use glint_kit::kit::TableSelection;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::format_count;
use std::collections::BTreeMap;
use std::ops::{Range, RangeInclusive};

/// So many cells are filled at once.
const MOST_FILLED: usize = 200_000;
/// So many rows are doubled at once.
const MOST_DOUBLED: usize = 10_000;
/// A longer text is changed beside the table, where there is room for it.
const MOST_IN_CELL: usize = 300;

/// The places of the rows and the columns that are selected.
type Selected = (RangeInclusive<usize>, RangeInclusive<usize>);

/// How the text of a cell can be changed.
enum Way {
    /// In a box in the cell, which begins with this.
    Here(String),
    /// Beside the table.
    Beside,
    Not,
}

/// Where `text` can be changed. A box in a cell has only one line.
fn way_of(text: String) -> Way {
    if text.len() > MOST_IN_CELL || text.contains(['\n', '\r']) {
        Way::Beside
    } else {
        Way::Here(text)
    }
}

impl Rows {
    pub(in crate::database) fn can_change(&self, cx: &App) -> bool {
        self.edits.read(cx).can_change(&self.table)
    }

    fn selected(&self, cx: &App) -> Option<Selected> {
        self.grid.read(cx).selected_range(cx)
    }

    /// The rows at `places`.
    fn ids(&self, places: impl IntoIterator<Item = usize>, cx: &App) -> Vec<RowId> {
        let grid = self.grid.read(cx).delegate();
        places.into_iter().filter_map(|row| grid.row_id(row, cx)).collect()
    }

    /// The cell at `row` and `column`, to get `put`. What it had in it is what is seen, if all of that is.
    fn cell_with(&self, row: usize, column: usize, put: Put, cx: &App) -> Option<Cell> {
        let grid = self.grid.read(cx).delegate();
        let before = match grid.read_cell(row, column) {
            Shown::Cell(cell) => cell.value(),
            _ => None,
        };
        Some(Cell {
            row: grid.row_id(row, cx)?,
            column,
            before,
            put,
        })
    }

    fn edit(&self, cells: Vec<Cell>, added: Vec<BTreeMap<usize, Value>>, cx: &mut Context<Self>) {
        self.edits.update(cx, |edits, cx| {
            edits.edit(&self.session, &self.table, cells, added, cx);
        });
    }

    /// Selects the cell at `row` and `column`, and sees to it that it is in view.
    pub(super) fn select_cell(&mut self, row: usize, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.update(cx, |grid, cx| {
            grid.set_selection(TableSelection::Cell(row, column), cx);
            if !grid.visible_range().rows().contains(&row) {
                grid.scroll_to_row(row, cx);
            }
            if !grid.visible_range().cols().contains(&column) {
                grid.scroll_to_col(column, cx);
            }
        });
        self.look_at(row, column, window, cx);
    }

    /// Opens the box in the cell at `row` and `column`, or goes to the text beside the table.
    pub(super) fn start_edit(&mut self, row: usize, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let grid = self.grid.read(cx).delegate();
        let is_fixed = self.table.columns.get(column).is_none_or(|column| column.is_generated);
        if !self.can_change(cx) || is_fixed || grid.is_deleted(row, cx) {
            return;
        }
        let way = match grid.cell(row, column, cx) {
            Shown::NotYet | Shown::Gone | Shown::Changed(Value::Blob(..)) => Way::Not,
            Shown::ByItself => Way::Here(String::new()),
            Shown::Changed(value) => way_of(text_of(value)),
            Shown::Cell(cell) => match cell.value() {
                Some(value) => way_of(text_of(&value)),
                None if cell.text().is_some() => Way::Beside,
                None => Way::Not,
            },
        };
        let Some(id) = grid.row_id(row, cx) else { return };
        match way {
            Way::Not => {}
            Way::Beside => {
                self.look_at(row, column, window, cx);
                self.cell.update(cx, |cell, cx| cell.edit(window, cx));
            }
            Way::Here(text) => {
                let began_with = SharedString::from(text);
                let input = cx.new(|cx| InputState::new(window, cx).default_value(began_with.clone()));
                self.editing = Some(
                    cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
                        InputEvent::PressEnter { .. } => this.leave(Leaves::To(1, 0), window, cx),
                        InputEvent::Blur => this.commit(window, cx),
                        _ => {}
                    }),
                );
                input.update(cx, |input, cx| {
                    input.focus(window, cx);
                    input.select_all(window, cx);
                });
                self.grid.update(cx, |grid, cx| {
                    grid.delegate_mut().editing = Some(Editing {
                        at: (row, column),
                        row: id,
                        began_with,
                        input,
                    });
                    cx.notify();
                });
            }
        }
    }

    /// Takes what is written in the box of a cell, or beside the table, if something is.
    pub(in crate::database) fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(true, cx);
        self.cell.update(cx, |cell, cx| cell.commit(window, cx));
    }

    /// Closes the box in a cell, and takes what is in it if that `is_wanted`. Gives where it was.
    fn close_box(&mut self, is_wanted: bool, cx: &mut Context<Self>) -> Option<(usize, usize)> {
        let editing = self.grid.update(cx, |grid, cx| {
            cx.notify();
            grid.delegate_mut().editing.take()
        })?;
        self.editing = None;
        let text = editing.input.read(cx).value();
        let (_, column) = editing.at;
        // What was NULL and is still empty stays NULL.
        if is_wanted && text != editing.began_with {
            // The rows may have been read anew meanwhile.
            let row = self.grid.read(cx).delegate().place_of(&editing.row, cx);
            let put = Put::Typed(text.to_string());
            let cell = row.and_then(|row| self.cell_with(row, column, put, cx));
            self.edit(Vec::from_iter(cell), Vec::new(), cx);
        }
        Some(editing.at)
    }

    /// Leaves the box in a cell as `how` says. The keyboard goes back to the table.
    pub(super) fn leave(&mut self, how: Leaves, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, column)) = self.close_box(how != Leaves::Escape, cx) else {
            return;
        };
        self.focus_grid(window, cx);
        let Leaves::To(rows, columns) = how else { return };
        if columns == 0 {
            let last = self.grid.read(cx).delegate().length(cx).saturating_sub(1);
            let row = row.saturating_add_signed(rows).min(last);
            self.select_cell(row, column, window, cx);
            return;
        }
        // The next column that can be changed.
        let mut to = column.checked_add_signed(columns);
        while let Some(at) = to
            && let Some(column) = self.table.columns.get(at)
        {
            if !column.is_generated {
                self.select_cell(row, at, window, cx);
                self.start_edit(row, at, window, cx);
                return;
            }
            to = at.checked_add_signed(columns);
        }
    }

    fn focus_grid(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// Whether the keyboard is in the table itself, and not in a box in it.
    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let grid = self.grid.read(cx);
        grid.delegate().editing.is_none() && grid.focus_handle(cx).is_focused(window)
    }

    /// Does what `key` means for the cells, and says whether it means anything.
    pub(super) fn on_edit_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.has_keyboard(window, cx) || !self.can_change(cx) {
            return false;
        }
        let selection = self.grid.read(cx).selection();
        match (key, selection) {
            ("f2" | "enter", TableSelection::Cell(row, column)) => self.start_edit(row, column, window, cx),
            ("delete", TableSelection::Row(_)) => self.delete(cx),
            ("delete", TableSelection::Cell(..)) => self.fill(&Value::Null, window, cx),
            _ => return false,
        }
        true
    }

    /// Fills the cells that are selected with `value`.
    pub(super) fn fill(&mut self, value: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rows, columns)) = self.selected(cx) else {
            return;
        };
        self.fill_with(rows, columns, &Put::Value(value.clone()), window, cx);
    }

    fn fill_with(
        &mut self,
        rows: RangeInclusive<usize>,
        columns: RangeInclusive<usize>,
        with: &Put,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if rows.clone().count().saturating_mul(columns.clone().count()) > MOST_FILLED {
            too_many(window, cx);
            return;
        }
        let cells = rows
            .flat_map(|row| columns.clone().map(move |column| (row, column)))
            .filter_map(|(row, column)| self.cell_with(row, column, with.clone(), cx))
            .collect();
        self.edit(cells, Vec::new(), cx);
    }

    /// Adds an empty row.
    pub(in crate::database) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.focus_grid(window, cx);
        self.edit(Vec::new(), vec![BTreeMap::new()], cx);
    }

    /// Deletes the rows that are selected.
    pub(super) fn delete(&mut self, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.selected(cx) else { return };
        let rows = self.ids(rows, cx);
        self.edits.update(cx, |edits, cx| {
            edits.delete(&self.session, &self.table, rows, cx);
        });
    }

    /// Leaves the rows that are selected as they are in the database.
    pub(super) fn revert(&mut self, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.selected(cx) else { return };
        let rows = self.ids(rows, cx);
        self.edits
            .update(cx, |edits, cx| edits.revert(&self.table.name, rows, cx));
    }

    /// The rows at `places` with what is to become of them.
    pub(super) fn lines(&self, places: Range<usize>, cx: &App) -> Vec<Line> {
        let edits = self.edits.read(cx);
        let line = |row: RowId| {
            let change = edits.of(&self.table.name, &row);
            match (row, change) {
                (RowId::There(key), Some(RowChange::Cells(cells))) => {
                    let cells = cells.iter().map(|(at, change)| (*at, change.now.clone()));
                    Line::There(key, cells.collect())
                }
                (RowId::There(key), _) => Line::There(key, BTreeMap::new()),
                (RowId::New(_), Some(RowChange::Added(cells))) => Line::New(cells.clone()),
                (RowId::New(_), _) => Line::New(BTreeMap::new()),
            }
        };
        self.ids(places, cx).into_iter().map(line).collect()
    }

    /// Adds rows with all that is in those that are selected, but for their numbers.
    pub(super) fn duplicate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.selected(cx) else { return };
        if rows.clone().count() > MOST_DOUBLED {
            too_many(window, cx);
            return;
        }
        let lines = self.lines(*rows.start()..rows.end() + 1, cx);
        let number = self.table.number_column();
        let columns: Vec<usize> = (0..self.table.columns.len())
            .filter(|at| Some(*at) != number && !self.table.columns[*at].is_generated)
            .collect();
        let (table, of) = (self.table.clone(), columns.clone());
        let answer = self.session.ask(move |open| open.lines(&table, &lines, &of));
        self.copying = Some(cx.spawn_in(window, async move |this, cx| {
            let read = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.copying = None;
                match read {
                    Ok(rows) => {
                        let row = |row: Vec<Option<Value>>| {
                            let cells = columns.iter().copied().zip(row);
                            cells.filter_map(|(at, value)| Some((at, value?))).collect()
                        };
                        this.edit(Vec::new(), rows.into_iter().map(row).collect(), cx);
                    }
                    Err(refused) => {
                        let notice = Notification::error(why(&refused)).title(t!("Couldn't duplicate the rows"));
                        window.push_notification(notice, cx);
                    }
                }
            })
            .ok();
        }));
    }

    /// Writes what is in the clipboard into the cells from the first one selected on. What goes past the last row becomes new rows.
    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        self.write_from(&text, window, cx);
    }

    /// Writes `text`, a table with tabs between its cells, as [`paste`](Self::paste) does.
    pub(super) fn write_from(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rows, columns)) = self.selected(cx) else {
            return;
        };
        let mut pasted = cells_of(text);
        if let [row] = pasted.as_mut_slice()
            && let [one] = row.as_mut_slice()
        {
            // One value goes into all that is selected.
            let put = Put::Typed(std::mem::take(one));
            self.fill_with(rows, columns, &put, window, cx);
            return;
        }
        if pasted.iter().map(Vec::len).sum::<usize>() > MOST_FILLED {
            too_many(window, cx);
            return;
        }
        let (first, start) = (*rows.start(), *columns.start());
        let length = self.grid.read(cx).delegate().length(cx);
        let (mut cells, mut added, mut is_cut) = (Vec::new(), Vec::new(), false);
        for (row, texts) in (first..).zip(pasted) {
            is_cut |= start + texts.len() > self.table.columns.len();
            let texts = (start..self.table.columns.len()).zip(texts);
            let texts = texts.map(|(at, text)| (at, self.pasted(at, text)));
            if row < length {
                cells.extend(texts.filter_map(|(at, put)| self.cell_with(row, at, put, cx)));
            } else {
                let values = texts.filter_map(|(at, with)| Some((at, put(with, &self.table, at, &Value::Null)?)));
                added.push(values.collect());
            }
        }
        self.edit(cells, added, cx);
        if is_cut {
            let says = t!("What was copied has more columns than there are from here on. The rest was left out.");
            window.push_notification(Notification::warning(says), cx);
        }
    }

    /// What a pasted `text` is in the column `at`. A spreadsheet has no NULL, so an empty cell stands for it.
    fn pasted(&self, at: usize, text: String) -> Put {
        if text.is_empty() && !self.table.columns[at].is_required {
            Put::Value(Value::Null)
        } else {
            Put::Typed(text)
        }
    }

    /// Something else is to become of the rows. The first of those that were added is shown.
    pub(super) fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let grid = self.grid.read(cx).delegate();
        let (length, there) = (grid.length(cx), grid.page().len());
        let was = std::mem::replace(&mut self.added, length - there);
        self.grid.update(cx, |_, cx| cx.notify());
        if self.added > was {
            let first = self.table.number_column().map_or(0, |at| usize::from(at == 0));
            let column = first.min(self.table.columns.len().saturating_sub(1));
            self.select_cell(there + was, column, window, cx);
            return;
        }
        match self.grid.read(cx).selection() {
            TableSelection::Cell(row, column) if row < length => self.look_at(row, column, window, cx),
            TableSelection::None => {}
            _ if self.selected(cx).is_some() => {}
            // What was selected is gone.
            _ => {
                self.grid.update(cx, TableState::clear_selection);
                self.cell.update(cx, |cell, cx| cell.look(None, window, cx));
            }
        }
        cx.notify();
    }

    /// What there is to be seen of the cell at `row` and `column`.
    pub(super) fn look_of(&self, row: usize, column: usize, cx: &App) -> Option<Look> {
        let grid = self.grid.read(cx).delegate();
        let of = match grid.cell(row, column, cx) {
            Shown::Changed(value) => Of::Value(value.clone()),
            Shown::ByItself => Of::Value(Value::Null),
            _ => Of::Read(self.which(row..row + 1, cx)?),
        };
        let is_fixed = self.table.columns[column].is_generated || grid.is_deleted(row, cx);
        Some(Look {
            of,
            column,
            row: grid.row_id(row, cx),
            can_change: !is_fixed && self.can_change(cx),
        })
    }

    /// Shows `row`, whose filter may hide it.
    pub(in crate::database) fn go_to(&mut self, row: RowId, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted = Some(row);
        if !self.is_reading {
            self.go_to_wanted(window, cx);
        }
    }

    pub(super) fn go_to_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = &self.wanted else { return };
        if let Some(at) = self.grid.read(cx).delegate().place_of(row, cx) {
            self.wanted = None;
            self.select_cell(at, 0, window, cx);
        } else if self.asked.conditions.is_empty() {
            // It is on another page, and what is said of it names it.
            self.wanted = None;
        } else {
            self.filter.update(cx, |filter, cx| filter.clear(window, cx));
        }
    }
}

/// Says that this is too much for one step.
fn too_many(window: &mut Window, cx: &mut App) {
    let says = t!(
        "That is too much at once. Up to {n} cells can be changed in one step.",
        n = format_count(MOST_FILLED)
    );
    window.push_notification(Notification::warning(says), cx);
}

impl Edits {
    /// The key of `row` in words, to name it where it can't be shown.
    pub(in crate::database) fn name_of(row: &RowId) -> SharedString {
        match row {
            RowId::There(key) => {
                let values: Vec<String> = key.values().iter().map(text_of).collect();
                values.join(", ").into()
            }
            RowId::New(_) => t!("a new row"),
        }
    }
}
