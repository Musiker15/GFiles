//! The rows of a table as the kit's `DataTable` asks for them, with what is to become of them. Only those in view are read, and those
//! that were added come after them.

use super::edits::{AsSeen, Edits};
use fg_database::{
    Answer, Cell, Condition, Content, Page, Refused, RowChange, RowId, Session, Table, TableChanges, Test, Value,
    text_of,
};
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Column, one_line};
use glint_kit::{t, theme};
use glint_model::format::{format_count, format_size};
use glint_model::num::nearest_f32;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::table::ColumnSort;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// So many rows are read at once.
const BLOCK: usize = 200;
/// So many blocks are kept, those nearest to what is in view.
const KEPT: usize = 24;
/// How wide a column begins, in rems: for numbers, and for the rest.
const NARROW: f32 = 7.;
const WIDE: f32 = 13.;

/// Rows that are read together.
enum Block {
    Reading(#[expect(dead_code, reason = "dropping it ends the reading")] Task<()>),
    /// `None` for a row that is gone.
    Read(Vec<Option<Vec<Cell>>>),
    Failed,
}

/// What a cell shows.
pub(super) enum Shown<'a> {
    Cell(&'a Cell),
    /// It isn't read yet.
    NotYet,
    /// The row was deleted since the page was read.
    Gone,
    /// It gets this, or has it as the row is new.
    Changed(&'a Value),
    /// The row is new, and the table gives this cell something by itself.
    ByItself,
}

/// What becomes of a row, as its number shows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    None,
    Changed,
    Added,
    Deleted,
}

/// The box that a cell is changed in.
pub(super) struct Editing {
    pub(super) at: (usize, usize),
    pub(super) row: RowId,
    /// What it had in it at first.
    pub(super) began_with: SharedString,
    /// The same as a value, if that is known, and the rest of the row. The rows may be read anew meanwhile.
    pub(super) before: Option<Value>,
    pub(super) seen: AsSeen,
    pub(super) input: Entity<InputState>,
}

/// A key in the box that a cell is changed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leaves {
    /// Nothing changes.
    Escape,
    /// It is taken, and so many rows and columns on is the next cell.
    To(isize, isize),
}

/// A page of a table.
pub(super) struct Grid {
    session: Session,
    table: Arc<Table>,
    edits: Entity<Edits>,
    /// Whether it is what a statement gave, which can't be sorted or filtered by the database.
    is_result: bool,
    pub(super) editing: Option<Editing>,
    page: Page,
    /// How many rows are on the pages before.
    before: usize,
    sort: Option<(usize, bool)>,
    blocks: BTreeMap<usize, Block>,
    heights: Option<(Pixels, Rc<Vec<Size<Pixels>>>)>,
    /// The cell that was clicked with the right button.
    pub(super) clicked: Option<(usize, usize)>,
    /// Why the last rows couldn't be read.
    pub(super) refused: Option<Refused>,
}

/// What is asked of the rows' view.
pub(super) enum Wish {
    /// Sort them by this column, and the largest first if it says so.
    Sort(Option<(usize, bool)>),
    /// Copy what is selected, with the names of the columns if it says so.
    Copy(bool),
    /// Show those that meet this one too.
    Filter(Condition),
    /// Change the cell that was clicked.
    Edit,
    /// Fill what is selected with this.
    Fill(Value),
    Paste,
    /// Add rows with what is in those that are selected.
    Duplicate,
    Delete,
    /// Leave the selected rows as they are in the database.
    Revert,
    /// The box in a cell is left.
    Leave(Leaves),
}

/// Whether rows of `table` can be doubled. Not all that is in them is known where it has more columns than are shown.
pub(super) fn can_double(table: &Table) -> bool {
    table.all_columns == table.columns.len()
}

impl EventEmitter<Wish> for TableState<Grid> {}

impl Grid {
    pub(super) fn new(session: Session, table: Arc<Table>, edits: Entity<Edits>) -> Self {
        Self {
            session,
            table,
            edits,
            is_result: false,
            editing: None,
            page: Page::Cells(Vec::new()),
            before: 0,
            sort: None,
            blocks: BTreeMap::new(),
            heights: None,
            clicked: None,
            refused: None,
        }
    }

    /// The grid for what a statement gave: `page`, all of it.
    pub(super) fn of_result(session: Session, table: Arc<Table>, edits: Entity<Edits>, page: Page) -> Self {
        Self {
            is_result: true,
            page,
            ..Self::new(session, table, edits)
        }
    }

    /// Shows `page`, which has so many rows `before` it.
    pub(super) fn show(&mut self, page: Page, before: usize) {
        self.page = page;
        self.before = before;
        self.blocks.clear();
        self.heights = None;
        self.clicked = None;
        self.refused = None;
    }

    /// Forgets what was read of the rows, as they were written to.
    pub(super) fn saved(&mut self) {
        self.blocks.clear();
        if let Some(editing) = &mut self.editing {
            editing.before = None;
            editing.seen.clear();
        }
    }

    pub(super) fn page(&self) -> &Page {
        &self.page
    }

    #[cfg(test)]
    pub(super) fn table(&self) -> &Arc<Table> {
        &self.table
    }

    /// What becomes of the table's rows.
    fn changes<'a>(&self, cx: &'a App) -> Option<&'a TableChanges> {
        self.edits.read(cx).changes().of(&self.table.name)
    }

    /// The row at the place `row`: one of the page, or one of those that were added.
    pub(super) fn row_id(&self, row: usize, cx: &App) -> Option<RowId> {
        if let Some(on) = row.checked_sub(self.page.len()) {
            return self.changes(cx)?.added_at(on);
        }
        match &self.page {
            Page::Keys(keys) => keys.get(row).map(RowId::There),
            Page::Cells(_) => None,
        }
    }

    /// The place of `row`, if it is on the page or was added.
    pub(super) fn place_of(&self, row: &RowId, cx: &App) -> Option<usize> {
        match (row, &self.page) {
            (RowId::New(_), _) => {
                let at = self.changes(cx)?.added().position(|added| added == *row)?;
                Some(self.page.len() + at)
            }
            (RowId::There(key), Page::Keys(keys)) => (0..keys.len()).find(|at| keys.get(*at).as_ref() == Some(key)),
            (RowId::There(_), Page::Cells(_)) => None,
        }
    }

    /// What the cell at `row` and `column` shows.
    pub(super) fn cell<'a>(&'a self, row: usize, column: usize, cx: &'a App) -> Shown<'a> {
        if let Some(changes) = self.changes(cx)
            && let Some(change) = self.row_id(row, cx).and_then(|row| changes.of(&row))
        {
            match change {
                RowChange::Added(cells) => return cells.get(&column).map_or(Shown::ByItself, Shown::Changed),
                RowChange::Cells(cells) => {
                    if let Some(change) = cells.get(&column) {
                        return Shown::Changed(&change.now);
                    }
                }
                RowChange::Deleted(_) => {}
            }
        }
        self.read_cell(row, column)
    }

    /// What was read of the cell at `row` and `column` of the page.
    pub(super) fn read_cell(&self, row: usize, column: usize) -> Shown<'_> {
        let cells = match &self.page {
            Page::Cells(rows) => rows.get(row),
            Page::Keys(_) => match self.blocks.get(&(row / BLOCK)) {
                Some(Block::Read(rows)) => match rows.get(row % BLOCK) {
                    Some(None) => return Shown::Gone,
                    Some(Some(cells)) => Some(cells),
                    None => None,
                },
                _ => None,
            },
        };
        cells
            .and_then(|cells| cells.get(column))
            .map_or(Shown::NotYet, Shown::Cell)
    }

    /// What was read of the rows at `places`.
    pub(super) fn seen(&self, places: impl IntoIterator<Item = usize>) -> AsSeen {
        let Page::Keys(keys) = &self.page else {
            return AsSeen::new();
        };
        let seen = places.into_iter().filter_map(|row| {
            let Some(Block::Read(rows)) = self.blocks.get(&(row / BLOCK)) else {
                return None;
            };
            let cells = rows.get(row % BLOCK)?.clone()?;
            Some((keys.get(row)?, cells))
        });
        seen.collect()
    }

    /// How many rows there are, with those that were added.
    pub(super) fn length(&self, cx: &App) -> usize {
        self.page.len() + self.changes(cx).map_or(0, TableChanges::count_added)
    }

    /// Whether anything becomes of the rows at `rows`.
    pub(super) fn has_changes(&self, rows: Range<usize>, cx: &App) -> bool {
        rows.end > self.page.len()
            || self.changes(cx).is_some_and(|changes| changes.rows().next().is_some())
                && rows.into_iter().any(|row| self.mark(row, cx) != Mark::None)
    }

    /// Whether the row at the place `row` is to be deleted.
    pub(super) fn is_deleted(&self, row: usize, cx: &App) -> bool {
        self.mark(row, cx) == Mark::Deleted
    }

    /// What becomes of the row at the place `row`.
    fn mark(&self, row: usize, cx: &App) -> Mark {
        let change = self.changes(cx).and_then(|changes| changes.of(&self.row_id(row, cx)?));
        match change {
            None => Mark::None,
            Some(RowChange::Cells(_)) => Mark::Changed,
            Some(RowChange::Added(_)) => Mark::Added,
            Some(RowChange::Deleted(_)) => Mark::Deleted,
        }
    }

    /// Reads the rows in `view` that aren't read yet, and lets go of those far from it.
    fn read(&mut self, view: &Range<usize>, cx: &mut Context<TableState<Self>>) {
        let Page::Keys(keys) = &self.page else { return };
        // Those that were added have nothing to be read.
        let end = view.end.min(keys.len());
        if view.start >= end {
            return;
        }
        let wanted = view.start / BLOCK..=(end - 1) / BLOCK;
        // What was scrolled past isn't waited for any more.
        self.blocks
            .retain(|at, block| wanted.contains(at) || !matches!(block, Block::Reading(_)));
        for at in wanted.clone() {
            if self.blocks.contains_key(&at) {
                continue;
            }
            let part = keys.part(at * BLOCK..((at + 1) * BLOCK).min(keys.len()));
            let table = self.table.clone();
            let answer: Answer<_> = self.session.ask(move |open| open.cells(&table, &part));
            let reading = cx.spawn(async move |grid, cx| {
                let read = answer.await;
                grid.update(cx, |grid, cx| {
                    let grid = grid.delegate_mut();
                    let block = match read {
                        Ok(rows) => Block::Read(rows),
                        Err(refused) => {
                            grid.refused = Some(refused);
                            Block::Failed
                        }
                    };
                    grid.blocks.insert(at, block);
                    cx.notify();
                })
                .ok();
            });
            self.blocks.insert(at, Block::Reading(reading));
        }
        while self.blocks.len() > KEPT.max(wanted.clone().count()) {
            let middle = usize::midpoint(*wanted.start(), *wanted.end());
            let (first, last) = (self.blocks.first_key_value(), self.blocks.last_key_value());
            let (Some((first, _)), Some((last, _))) = (first, last) else {
                break;
            };
            let far = if middle.abs_diff(*first) > middle.abs_diff(*last) {
                *first
            } else {
                *last
            };
            self.blocks.remove(&far);
        }
    }

    /// What can be done with the cell that was clicked with the right button.
    pub(super) fn menu(&self, grid: &WeakEntity<TableState<Self>>, menu: PopupMenu, cx: &App) -> PopupMenu {
        let Some((row, column)) = self.clicked else {
            return menu;
        };
        let item = |words: SharedString, sign: IconName, wish: Box<dyn Fn() -> Wish>| {
            let grid = grid.clone();
            PopupMenuItem::new(words).icon(sign).on_click(move |_, _, cx| {
                grid.update(cx, |_, cx| cx.emit(wish())).ok();
            })
        };
        let menu = menu
            .item(item(t!("Copy"), IconName::Copy, Box::new(|| Wish::Copy(false))))
            .item(item(
                t!("Copy with the names of the columns"),
                IconName::Copy,
                Box::new(|| Wish::Copy(true)),
            ));
        let menu = if self.edits.read(cx).can_change(&self.table) {
            self.changing(menu, &item, (row, column), cx)
        } else {
            menu
        };
        let Some((same, other)) = self.like(row, column, cx) else {
            return menu;
        };
        menu.separator()
            .item(item(
                t!("Show only rows with this value"),
                IconName::ListFilter,
                Box::new(move || Wish::Filter(same.clone())),
            ))
            .item(item(
                t!("Hide rows with this value"),
                IconName::ListFilter,
                Box::new(move || Wish::Filter(other.clone())),
            ))
    }

    /// Adds what changes the cell at `row` and `column`, and the rows that are selected.
    fn changing(
        &self,
        menu: PopupMenu,
        item: &dyn Fn(SharedString, IconName, Box<dyn Fn() -> Wish>) -> PopupMenuItem,
        (row, column): (usize, usize),
        cx: &App,
    ) -> PopupMenu {
        let mark = self.mark(row, cx);
        let column = &self.table.columns[column];
        let menu = menu.item(item(t!("Paste"), IconName::ClipboardPaste, Box::new(|| Wish::Paste)));
        let menu = if column.is_generated || mark == Mark::Deleted {
            menu
        } else {
            let null = || Wish::Fill(Value::Null);
            let empty = || Wish::Fill(Value::Text(String::new()));
            menu.separator()
                .item(item(t!("Edit cell"), IconName::Pencil, Box::new(|| Wish::Edit)))
                .item(item(t!("Set to NULL"), IconName::Eraser, Box::new(null)))
                .item(item(
                    t!("Set to an empty text"),
                    IconName::TextCursorInput,
                    Box::new(empty),
                ))
        };
        let menu = menu.separator();
        let menu = if can_double(&self.table) {
            menu.item(item(
                t!("Duplicate rows"),
                IconName::CopyPlus,
                Box::new(|| Wish::Duplicate),
            ))
        } else {
            menu
        };
        let menu = menu.item(item(t!("Delete rows"), IconName::Trash, Box::new(|| Wish::Delete)));
        if mark == Mark::None {
            menu
        } else {
            menu.item(item(
                t!("Take back the changes to these rows"),
                IconName::Undo2,
                Box::new(|| Wish::Revert),
            ))
        }
    }

    /// The conditions that rows with the same value there meet, and those without it. None for one that isn't read whole.
    fn like(&self, row: usize, column: usize, cx: &App) -> Option<(Condition, Condition)> {
        let Shown::Cell(cell) = self.cell(row, column, cx) else {
            return None;
        };
        if self.is_result {
            return None;
        }
        let (value, same, other) = match (&cell.content, cell.text()) {
            (Content::Null, _) => (String::new(), Test::IsNull, Test::IsNotNull),
            (_, Some(text)) if cell.is_whole => (text.into_owned(), Test::Is, Test::IsNot),
            _ => return None,
        };
        let of = |test| Condition {
            column: Some(column),
            test,
            value: value.clone(),
        };
        Some((of(same), of(other)))
    }

    /// What is in a cell as it is said.
    pub(super) fn said(&self, row: usize, column: usize, cx: &App) -> SharedString {
        match self.cell(row, column, cx) {
            Shown::NotYet => t!("Not read yet"),
            Shown::Gone => t!("Deleted"),
            Shown::Cell(cell) => match &cell.content {
                Content::Null => "NULL".into(),
                Content::Blob(length) => bytes(*length),
                _ => cell.text().unwrap_or_default().into_owned().into(),
            },
            Shown::Changed(Value::Null) => "NULL".into(),
            Shown::Changed(Value::Blob(_, length)) => bytes(*length),
            Shown::Changed(value) => text_of(value).into(),
            Shown::ByItself => self.by_itself(column),
        }
    }

    /// What a new row has in `column` when nothing is written there.
    fn by_itself(&self, column: usize) -> SharedString {
        let of = &self.table.columns[column];
        match &of.default {
            _ if of.is_generated || self.table.number_column() == Some(column) => t!("Automatic"),
            Some(default) => default.clone().into(),
            None => "NULL".into(),
        }
    }
}

/// So many bytes, as a cell shows them.
pub(super) fn bytes(length: usize) -> SharedString {
    format_size(u64::try_from(length).unwrap_or(u64::MAX)).into()
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        self.table.columns.len()
    }

    fn rows_count(&self, cx: &App) -> usize {
        self.length(cx)
    }

    fn row_sizes(
        &mut self,
        height: Pixels,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Rc<Vec<Size<Pixels>>> {
        let count = self.length(cx);
        match &self.heights {
            Some((of, sizes)) if *of == height && sizes.len() == count => sizes.clone(),
            _ => {
                let sizes = Rc::new(vec![size(px(0.), height); count]);
                self.heights = Some((height, sizes.clone()));
                sizes
            }
        }
    }

    fn column(&self, ix: usize, cx: &App) -> Column {
        let column = &self.table.columns[ix];
        let sort = match self.sort {
            Some((at, true)) if at == ix => ColumnSort::Descending,
            Some((at, false)) if at == ix => ColumnSort::Ascending,
            _ => ColumnSort::Default,
        };
        let name = nearest_f32(column.name.chars().count().min(30)) * 0.55 + 3.5;
        let least = if column.is_for_numbers() { NARROW } else { WIDE };
        Column::new(format!("column-{ix}"), column.name.clone())
            .width(theme::rem_size(cx) * name.max(least))
            .movable(false)
            .when(!self.is_result, |column| column.sort(sort))
            .when(column.is_for_numbers(), Column::text_right)
    }

    fn perform_sort(&mut self, ix: usize, sort: ColumnSort, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((ix, false)),
            ColumnSort::Descending => Some((ix, true)),
        };
        cx.emit(Wish::Sort(self.sort));
    }

    fn render_th(&mut self, ix: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let column = &self.table.columns[ix];
        let sign = column.key.map(|_| {
            icon(IconName::KeyRound)
                .size_3()
                .flex_none()
                .text_color(theme::tokens(cx).muted_foreground)
        });
        row_start()
            .w_full()
            .min_w_0()
            .gap(space(1.5))
            .font_weight(FontWeight::SEMIBOLD)
            .children(sign)
            .child(one_line("name", isolate(column.name.clone())))
    }

    /// Room for the number of the last row.
    fn row_header_width(&self, cx: &App) -> Pixels {
        let digits = format_count(self.before + self.length(cx)).chars().count();
        theme::rem_size(cx) * (nearest_f32(digits) * 0.45 + 1.25).max(2.75)
    }

    fn render_row_header(
        &mut self,
        row: Option<usize>,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let t = theme::tokens(cx);
        let head = div()
            .w_full()
            .text_right()
            .text_size(theme::size::XXS)
            .text_color(t.muted_foreground);
        let Some(row) = row else {
            return head.child("#").into_any_element();
        };
        let number = SharedString::from(format_count(self.before + row + 1));
        let (color, said) = match self.mark(row, cx) {
            Mark::None => (None, number.clone()),
            Mark::Changed => (Some(t.warning), t!("{row}, changed", row = number.clone())),
            Mark::Added => (Some(t.success), t!("{row}, new", row = number.clone())),
            Mark::Deleted => (Some(t.destructive), t!("{row}, to be deleted", row = number.clone())),
        };
        head.id("number")
            .role(Role::RowHeader)
            .aria_label(said)
            .test_support()
            .when_some(color, |head, color| {
                head.text_color(color).font_weight(FontWeight::BOLD)
            })
            .child(number)
            .into_any_element()
    }

    fn render_tr(&mut self, row: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> Stateful<Div> {
        let t = theme::tokens(cx);
        let color = match self.mark(row, cx) {
            Mark::None | Mark::Changed => None,
            Mark::Added => Some(t.success),
            Mark::Deleted => Some(t.destructive),
        };
        div()
            .id(("row", row))
            .when_some(color, |tr, color| tr.bg(color.opacity(0.12)))
    }

    /// The kit only asks for a menu where a row was clicked, and here it is a cell. [`Grid::menu`] has it.
    fn has_context_menu(&self, _: &App) -> bool {
        false
    }

    fn visible_rows_changed(&mut self, view: Range<usize>, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.read(&view, cx);
    }

    fn render_td(
        &mut self,
        row: usize,
        ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if let Some(editing) = self.editing.as_ref().filter(|editing| editing.at == (row, ix)) {
            return edit_box(editing, &self.table.columns[ix].name, cx);
        }
        let p = palette(cx);
        let shown = self.cell(row, ix, cx);
        let is_quiet = match &shown {
            Shown::Cell(cell) => matches!(cell.content, Content::Null | Content::Blob(_)),
            Shown::Changed(value) => matches!(value, Value::Null | Value::Blob(..)),
            Shown::NotYet | Shown::Gone | Shown::ByItself => true,
        };
        let mark = self.mark(row, cx);
        let is_changed = mark == Mark::Changed && matches!(shown, Shown::Changed(_));
        let text = match shown {
            Shown::NotYet => "…".into(),
            _ => self.said(row, ix, cx),
        };
        div()
            .w_full()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .when(is_quiet, |cell| cell.text_color(p.text_tertiary).italic())
            .when(is_changed, |cell| {
                cell.rounded(px(2.)).bg(theme::tokens(cx).warning.opacity(0.22))
            })
            .when(mark == Mark::Deleted, Styled::line_through)
            .child(one_line("text", text))
            .into_any_element()
    }

    fn cell_label(&self, row: usize, ix: usize, cx: &App) -> Option<SharedString> {
        let said = self.said(row, ix, cx);
        let is_changed = self.mark(row, cx) == Mark::Changed && matches!(self.cell(row, ix, cx), Shown::Changed(_));
        Some(if is_changed {
            t!("{value}, changed", value = said)
        } else {
            said
        })
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let why = t!("No rows");
        div()
            .id("fg-database-no-rows")
            .role(Role::Status)
            .aria_label(why.clone())
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme::size::SM)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(why)
    }
}

gpui_kit::actions!(database, [EditNext, EditBefore, EditCancel]);

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds Tab, Shift+Tab and Escape in the box that a cell is changed in. There they outrank those of the window and the table.
pub(super) fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("tab", EditNext, Some("DatabaseCell > Input")),
        KeyBinding::new("shift-tab", EditBefore, Some("DatabaseCell > Input")),
        KeyBinding::new("escape", EditCancel, Some("DatabaseCell > Input")),
    ]);
}

/// The box in a cell of `column`.
fn edit_box(editing: &Editing, column: &str, cx: &Context<TableState<Grid>>) -> AnyElement {
    let leaves = |how| move |cx: &mut Context<TableState<Grid>>| cx.emit(Wish::Leave(how));
    let (next, before, escape) = (
        leaves(Leaves::To(0, 1)),
        leaves(Leaves::To(0, -1)),
        leaves(Leaves::Escape),
    );
    div()
        .key_context("DatabaseCell")
        .w_full()
        .font_family(theme::mono_font(cx))
        // The cell under it takes presses to select and to edit it.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_action(cx.listener(move |_, _: &EditNext, _, cx| next(cx)))
        .on_action(cx.listener(move |_, _: &EditBefore, _, cx| before(cx)))
        .on_action(cx.listener(move |_, _: &EditCancel, _, cx| escape(cx)))
        .child(
            Input::new(&editing.input)
                .appearance(false)
                .xsmall()
                .aria_label(column.to_owned()),
        )
        .into_any_element()
}
