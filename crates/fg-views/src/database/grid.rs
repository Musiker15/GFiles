//! The rows of a table as the kit's `DataTable` asks for them. Only those in view are read.

use fg_database::{Answer, Cell, Condition, Content, Page, Refused, Session, Table, Test};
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
}

/// A page of a table.
pub(super) struct Grid {
    session: Session,
    table: Arc<Table>,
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
}

impl EventEmitter<Wish> for TableState<Grid> {}

impl Grid {
    pub(super) fn new(session: Session, table: Arc<Table>) -> Self {
        Self {
            session,
            table,
            page: Page::Cells(Vec::new()),
            before: 0,
            sort: None,
            blocks: BTreeMap::new(),
            heights: None,
            clicked: None,
            refused: None,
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

    pub(super) fn page(&self) -> &Page {
        &self.page
    }

    #[cfg(test)]
    pub(super) fn table(&self) -> &Arc<Table> {
        &self.table
    }

    /// What the cell at `row` and `column` of the page shows.
    pub(super) fn cell(&self, row: usize, column: usize) -> Shown<'_> {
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

    /// Reads the rows in `view` that aren't read yet, and lets go of those far from it.
    fn read(&mut self, view: &Range<usize>, cx: &mut Context<TableState<Self>>) {
        let Page::Keys(keys) = &self.page else { return };
        if view.is_empty() {
            return;
        }
        let wanted = view.start / BLOCK..=(view.end - 1) / BLOCK;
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
    pub(super) fn menu(&self, grid: &WeakEntity<TableState<Self>>, menu: PopupMenu) -> PopupMenu {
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
        let Some((same, other)) = self.like(row, column) else {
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

    /// The conditions that rows with the same value there meet, and those without it. None for one that isn't read whole.
    fn like(&self, row: usize, column: usize) -> Option<(Condition, Condition)> {
        let Shown::Cell(cell) = self.cell(row, column) else {
            return None;
        };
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
    fn said(&self, row: usize, column: usize) -> SharedString {
        match self.cell(row, column) {
            Shown::NotYet => t!("Not read yet"),
            Shown::Gone => t!("Deleted"),
            Shown::Cell(cell) => match &cell.content {
                Content::Null => "NULL".into(),
                Content::Blob(length) => bytes(*length),
                _ => cell.text().unwrap_or_default().into_owned().into(),
            },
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

    fn rows_count(&self, _: &App) -> usize {
        self.page.len()
    }

    fn row_sizes(
        &mut self,
        height: Pixels,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Rc<Vec<Size<Pixels>>> {
        let count = self.page.len();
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
            .sort(sort)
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
        let digits = format_count(self.before + self.page.len()).chars().count();
        theme::rem_size(cx) * (nearest_f32(digits) * 0.45 + 1.25).max(2.75)
    }

    fn render_row_header(
        &mut self,
        row: Option<usize>,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let head = div()
            .w_full()
            .text_right()
            .text_size(theme::size::XXS)
            .text_color(theme::tokens(cx).muted_foreground);
        let Some(row) = row else {
            return head.child("#").into_any_element();
        };
        let number = SharedString::from(format_count(self.before + row + 1));
        head.id("number")
            .role(Role::RowHeader)
            .aria_label(number.clone())
            .test_support()
            .child(number)
            .into_any_element()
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
        let p = palette(cx);
        let is_quiet = match self.cell(row, ix) {
            Shown::Cell(cell) => matches!(cell.content, Content::Null | Content::Blob(_)),
            Shown::NotYet | Shown::Gone => true,
        };
        let text = match self.cell(row, ix) {
            Shown::NotYet => "…".into(),
            _ => self.said(row, ix),
        };
        div()
            .w_full()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .when(is_quiet, |cell| cell.text_color(p.text_tertiary).italic())
            .child(one_line("text", text))
    }

    fn cell_label(&self, row: usize, ix: usize, _: &App) -> Option<SharedString> {
        Some(self.said(row, ix))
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
