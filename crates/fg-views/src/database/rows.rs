//! The rows of one table, with the bar that filters them over it, and what page it is under it.

mod edit;

pub(super) use self::edit::Copied;
use super::cell::CellView;
use super::edits::{Edited, Edits};
use super::filter::{Changed, Filter};
use super::grid::{Grid, Wish};
use super::{Host, why};
use fg_database::{Asked, Page, Refused, RowId, Session, Table, Which};
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::kit::{TableEvent, TableSelection};
use glint_kit::{t, theme};
use glint_model::format::format_count;
use glint_views::clipboard;
use gpui_kit::component::menu::ContextMenuExt as _;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// Copying more rows than that at once would take all of the memory in a table of long texts.
const MOST_COPIED: usize = 100_000;
/// How wide what is in the cell begins, and how narrow it gets.
const CELL: Pixels = px(300.);
const CELL_LEAST: Pixels = px(180.);

/// How many rows there are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Count {
    Counting,
    Known(u64),
    /// They couldn't be counted. The rows say why, if they can't be read either.
    Unknown,
}

/// The view.
pub(crate) struct Rows {
    /// What reads the rows, and what counts them. A count can take long, and the rows don't wait for it.
    session: Session,
    counter: Session,
    table: Arc<Table>,
    edits: Entity<Edits>,
    asked: Asked,
    page: usize,
    count: Count,
    refused: Option<Refused>,
    /// Whether the page is still to be read.
    is_reading: bool,
    /// Whether it is the one shown already, whose place is kept.
    is_again: bool,
    grid: Entity<TableState<Grid>>,
    filter: Entity<Filter>,
    cell: Entity<CellView>,
    reading: Option<Task<()>>,
    counting: Option<Task<()>>,
    copying: Option<Task<()>>,
    /// Hears of the box in a cell, while there is one.
    editing: Option<Subscription>,
    /// How many added rows are shown.
    added: usize,
    /// The row that is to be shown once the page is read.
    wanted: Option<RowId>,
    _subscriptions: Vec<Subscription>,
}

impl Rows {
    pub(super) fn new(
        session: Session,
        counter: Session,
        table: Arc<Table>,
        edits: Entity<Edits>,
        host: Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let grid = cx.new(|cx| {
            TableState::new(Grid::new(session.clone(), table.clone(), edits.clone()), window, cx)
                .col_movable(false)
                .row_selectable(true)
                .cell_selectable(true)
                .loop_selection(false)
        });
        let filter = cx.new(|cx| Filter::new(table.clone(), window, cx));
        let cell = cx.new(|cx| CellView::new(session.clone(), table.clone(), edits.clone(), host, window, cx));
        let subscriptions = vec![
            cx.observe(&grid, |_, _, cx| cx.notify()),
            cx.subscribe_in(&grid, window, |this, _, event: &TableEvent, window, cx| {
                this.on_table(event, window, cx);
            }),
            cx.subscribe_in(&grid, window, |this, _, wish: &Wish, window, cx| match wish {
                Wish::Sort(sort) => {
                    this.asked.sort = *sort;
                    this.read(0, window, cx);
                }
                Wish::Copy(have_names) => this.copy(*have_names, window, cx),
                Wish::Filter(condition) => {
                    this.filter.update(cx, |filter, cx| filter.add(condition.clone(), cx));
                }
                Wish::Edit => {
                    if let TableSelection::Cell(row, column) = this.grid.read(cx).selection() {
                        this.start_edit(row, column, window, cx);
                    }
                }
                Wish::Fill(value) => this.fill(value, window, cx),
                Wish::Paste => this.paste(window, cx),
                Wish::Duplicate => this.duplicate(window, cx),
                Wish::Delete => this.delete(cx),
                Wish::Revert => this.revert(cx),
                Wish::Leave(how) => this.leave(*how, window, cx),
            }),
            cx.subscribe_in(&edits, window, |this, _, _: &Edited, window, cx| {
                this.edited(window, cx);
            }),
            cx.subscribe_in(&filter, window, |this, filter, _: &Changed, window, cx| {
                let conditions = filter.read(cx).conditions(cx);
                if conditions != this.asked.conditions {
                    this.asked.conditions = conditions;
                    this.count = Count::Counting;
                    this.read(0, window, cx);
                }
            }),
        ];
        let mut this = Self {
            session,
            counter,
            table,
            edits,
            asked: Asked::default(),
            page: 0,
            count: Count::Counting,
            refused: None,
            is_reading: false,
            is_again: false,
            grid,
            filter,
            cell,
            reading: None,
            counting: None,
            copying: None,
            editing: None,
            added: 0,
            wanted: None,
            _subscriptions: subscriptions,
        };
        this.read(0, window, cx);
        this
    }

    /// Reads the page `page` of what is asked for, and shows it once it is there.
    fn read(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        // What is being written belongs to a row that may not be shown any more.
        self.commit(window, cx);
        self.is_again = false;
        self.start_reading(page, window, cx);
    }

    fn start_reading(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.is_reading = true;
        let (table, asked) = (self.table.clone(), self.asked.clone());
        let answer = self.session.ask(move |open| open.page(&table, &asked, page));
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.is_reading = false;
                match read {
                    Ok(rows) => {
                        this.show(page, rows, window, cx);
                        this.go_to_wanted(window, cx);
                    }
                    Err(refused) => this.refused = Some(refused),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn show(&mut self, page: usize, rows: Page, window: &mut Window, cx: &mut Context<Self>) {
        let (size, length) = (self.table.page_size(), rows.len());
        self.refused = None;
        self.page = page;
        let is_same = std::mem::take(&mut self.is_again);
        let mut selection = self.grid.read(cx).selection();
        let selected = match selection {
            TableSelection::Cell(row, _) => self.grid.read(cx).delegate().row_id(row, cx),
            _ => None,
        };
        let editing = self.grid.update(cx, |grid, _| grid.delegate_mut().editing.take());
        self.grid.update(cx, |grid, cx| {
            grid.delegate_mut().show(rows, page * size);
            grid.clear_selection(cx);
            grid.refresh(cx);
            if length > 0 && !is_same {
                grid.scroll_to_row(0, cx);
            }
            cx.notify();
        });
        if let Some(editing) = editing {
            self.keep_box(editing, window, cx);
        }
        // Someone who is writing beside the table goes on with it.
        let is_writing = is_same && self.cell.read(cx).has_keyboard(window, cx);
        if !is_writing {
            self.cell.update(cx, |cell, cx| cell.look(None, window, cx));
        }
        // The row may be in another place now.
        if let TableSelection::Cell(row, _) = &mut selection
            && let Some(place) = selected.and_then(|id| self.grid.read(cx).delegate().place_of(&id, cx))
        {
            *row = place;
        }
        let shown = self.grid.read(cx).delegate().length(cx);
        self.added = shown - length;
        if let TableSelection::Cell(row, column) = selection
            && is_same
            && row < shown
        {
            self.grid
                .update(cx, |grid, cx| grid.set_selection(TableSelection::Cell(row, column), cx));
            if !is_writing {
                self.look_at(row, column, window, cx);
            }
        }
        if length < size && (length > 0 || page == 0) {
            // It is the last page, so they are counted.
            self.counting = None;
            self.count = Count::Known(u64::try_from(page * size + length).unwrap_or(u64::MAX));
        } else if self.count == Count::Counting {
            self.start_counting(cx);
        }
    }

    fn start_counting(&mut self, cx: &mut Context<Self>) {
        let (table, conditions) = (self.table.clone(), self.asked.conditions.clone());
        let answer = self.counter.ask(move |open| open.count(&table, &conditions));
        self.counting = Some(cx.spawn(async move |this, cx| {
            let counted = answer.await;
            this.update(cx, |this, cx| {
                this.count = counted.map_or(Count::Unknown, Count::Known);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the page shown again, as the database was changed. What is being written in a box goes on.
    pub(crate) fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.count = Count::Counting;
        self.is_again = true;
        self.start_reading(self.page, window, cx);
    }

    /// Stops the counting, which has the database locked against writing as long as it goes on.
    pub(super) fn stop_counting(&mut self) {
        self.counting = None;
    }

    fn on_table(&mut self, event: &TableEvent, window: &mut Window, cx: &mut Context<Self>) {
        match *event {
            TableEvent::SelectCell(row, column) => self.look_at(row, column, window, cx),
            TableEvent::RightClickedCell(row, column) => {
                self.grid.update(cx, |grid, cx| {
                    grid.delegate_mut().clicked = Some((row, column));
                    let is_selected = grid
                        .selected_range(cx)
                        .is_some_and(|(rows, columns)| rows.contains(&row) && columns.contains(&column));
                    if !is_selected {
                        grid.set_selection(TableSelection::Cell(row, column), cx);
                    }
                });
            }
            TableEvent::DoubleClickedCell(row, column) => self.start_edit(row, column, window, cx),
            _ => {}
        }
    }

    fn look_at(&mut self, row: usize, column: usize, window: &mut Window, cx: &mut Context<Self>) {
        let look = self.look_of(row, column, cx);
        self.cell.update(cx, |cell, cx| cell.look(look, window, cx));
    }

    /// The rows at the places `rows` of the page.
    fn which(&self, rows: Range<usize>, cx: &App) -> Option<Which> {
        let page = self.grid.read(cx).delegate().page();
        if rows.end > page.len() {
            return None;
        }
        Some(match page {
            Page::Keys(keys) => Which::Keys(keys.part(rows)),
            Page::Cells(_) => {
                let before = self.page * self.table.page_size();
                Which::Places {
                    asked: self.asked.clone(),
                    places: before + rows.start..before + rows.end,
                }
            }
        })
    }

    /// Copies what is selected.
    pub(crate) fn copy(&mut self, have_names: bool, window: &mut Window, cx: &mut Context<Self>) {
        let grid = self.grid.read(cx);
        let Some((rows, columns)) = grid.selected_range(cx) else {
            return;
        };
        let have_names = have_names || matches!(grid.selection(), TableSelection::Column(_));
        let is_one = !have_names && rows.start() == rows.end() && columns.start() == columns.end();
        let end = (*rows.end() + 1).min(rows.start() + MOST_COPIED);
        let places = *rows.start()..end;
        let (table, columns) = (self.table.clone(), Vec::from_iter(columns));
        let answer = if self.grid.read(cx).delegate().has_changes(places.clone(), cx) {
            let lines = self.lines(places, cx);
            self.session
                .ask(move |open| open.copied_lines(&table, &lines, &columns, have_names))
        } else if let Some(which) = self.which(places, cx) {
            self.session
                .ask(move |open| open.copied(&table, &which, &columns, have_names))
        } else {
            return;
        };
        self.copying = Some(cx.spawn_in(window, async move |this, cx| {
            let copied = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.copying = None;
                let title = t!("Couldn't copy the text");
                let ours = copied.as_ref().ok().cloned();
                let notice = match copied.map(|text| clipboard::copy_text(cx, text)) {
                    Ok(Ok(())) => {
                        if let Some(text) = ours {
                            cx.set_global(Copied { text, is_one });
                        }
                        return;
                    }
                    Ok(Err(_)) => clipboard::not_copied(title),
                    Err(refused) => Notification::error(why(&refused)).title(title),
                };
                window.push_notification(notice, cx);
            })
            .ok();
        }));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Keystroke { modifiers, key, .. } = &event.keystroke;
        if !modifiers.modified() {
            if self.on_edit_key(key, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if !modifiers.control || modifiers.alt || modifiers.shift {
            return;
        }
        match key.as_str() {
            "delete" if self.on_edit_key("ctrl-delete", window, cx) => {}
            "d" if self.on_edit_key("ctrl-d", window, cx) => {}
            "c" => self.copy(false, window, cx),
            "v" if self.has_keyboard(window, cx) && self.can_change(cx) => self.paste(window, cx),
            "a" => self.grid.update(cx, TableState::select_all),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Puts the keyboard into the box that filters the rows.
    pub(super) fn find(&self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.filter.read(cx).value().clone();
        value.update(cx, |value, cx| value.focus(window, cx));
    }

    /// How many rows there are, once that is known, if nothing is filtered.
    /// Which rows are shown, and in which order.
    pub(super) const fn asked(&self) -> &Asked {
        &self.asked
    }

    pub(super) fn all(&self) -> Option<u64> {
        match self.count {
            Count::Known(count) if self.asked.conditions.is_empty() => Some(count),
            _ => None,
        }
    }

    /// What page it is of how many rows.
    fn foot(&self, cx: &Context<Self>) -> AnyElement {
        let p = palette(cx);
        let size = self.table.page_size();
        let length = self.grid.read(cx).delegate().page().len();
        let before = self.page * size;
        let count = match self.count {
            Count::Known(count) => Some(usize::try_from(count).unwrap_or(usize::MAX)),
            Count::Counting | Count::Unknown => None,
        };
        let (first, last) = (format_count(before + 1), format_count(before + length));
        let says = match count {
            _ if self.is_reading => t!("Loading…"),
            Some(0) => t!("No rows"),
            Some(count) if self.page == 0 && count == length => glint_model::format::plural(count, "row").into(),
            Some(count) => t!(
                "Rows {first} to {last} of {count}",
                first = first,
                last = last,
                count = format_count(count)
            ),
            None => t!("Rows {first} to {last}", first = first, last = last),
        };
        let has_more = length == size && count.is_none_or(|count| count > before + length);
        let turn = |id: &'static str, sign: IconName, words: SharedString, to: Option<usize>| {
            Button::new(id)
                .ghost()
                .small()
                .icon(sign)
                .accessibility_label(words.clone())
                .tooltip(words)
                .disabled(to.is_none() || self.is_reading)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(to) = to {
                        this.read(to, window, cx);
                    }
                }))
        };
        let more_columns = self.table.all_columns.saturating_sub(self.table.columns.len());
        row_start()
            .flex_none()
            .h(px(36.))
            .px(px(8.))
            .gap(px(4.))
            .border_t_1()
            .border_color(p.divider)
            .text_size(theme::size::XS)
            .text_color(p.text_secondary)
            .when(self.page > 0 || has_more, |foot| {
                foot.child(turn(
                    "fg-database-before",
                    back_icon(),
                    t!("Rows before"),
                    self.page.checked_sub(1),
                ))
                .child(turn(
                    "fg-database-after",
                    forward_icon(),
                    t!("Rows after"),
                    has_more.then_some(self.page + 1),
                ))
            })
            .child(
                div()
                    .id("fg-database-count")
                    .role(Role::Status)
                    .aria_label(says.clone())
                    .test_support()
                    .px(px(4.))
                    .child(says),
            )
            .when(more_columns > 0, |foot| {
                foot.child(t!("Columns that aren't shown: {n}", n = format_count(more_columns)))
            })
            .into_any_element()
    }

    /// What is in the cells as it is shown, for tests.
    #[cfg(test)]
    pub(crate) fn texts(&self, cx: &App) -> Vec<Vec<String>> {
        let grid = self.grid.read(cx).delegate();
        let columns = grid.table().columns.len();
        (0..grid.length(cx).min(50))
            .map(|row| {
                (0..columns)
                    .map(|column| grid.said(row, column, cx).to_string())
                    .collect()
            })
            .collect()
    }

    /// Sorts by the column `column`, as a click on its name does.
    #[cfg(test)]
    pub(crate) fn sort(&self, column: usize, is_down: bool, cx: &mut App) {
        self.grid
            .update(cx, |_, cx| cx.emit(Wish::Sort(Some((column, is_down)))));
    }

    /// Selects the cells from one to another, and looks at the first.
    #[cfg(test)]
    pub(crate) fn select(
        &mut self,
        from: (usize, usize),
        to: (usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.grid.update(cx, |grid, cx| {
            grid.set_selection(TableSelection::Cell(from.0, from.1), cx);
            grid.extend_selection(TableSelection::Cell(to.0, to.1), cx);
        });
        self.look_at(from.0, from.1, window, cx);
    }

    /// Has the keyboard in the table.
    #[cfg(test)]
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// Writes `text` as if it came from the clipboard.
    #[cfg(test)]
    pub(crate) fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.write_from(text, edit::From::Elsewhere, window, cx);
    }

    #[cfg(test)]
    pub(crate) fn filter(&self) -> Entity<Filter> {
        self.filter.clone()
    }

    /// Writes `text` into the box beside the table.
    #[cfg(test)]
    pub(crate) fn type_in_cell(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.cell.update(cx, |cell, cx| cell.type_in(text, window, cx));
    }

    /// As after what was changed was written.
    #[cfg(test)]
    pub(crate) fn was_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.saved(window, cx);
    }

    #[cfg(test)]
    pub(crate) fn is_editing(&self, cx: &App) -> bool {
        self.grid.read(cx).delegate().editing.is_some()
    }

    #[cfg(test)]
    pub(crate) fn cell_text(&self, cx: &App) -> Option<String> {
        self.cell.read(cx).shown(cx)
    }
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let refused = self
            .refused
            .clone()
            .or_else(|| self.grid.read(cx).delegate().refused.clone());
        let trouble = refused.map(|refused| {
            let says = why(&refused);
            row_start()
                .id("fg-database-refused")
                .role(Role::Alert)
                .aria_label(says.clone())
                .test_support()
                .flex_none()
                .px(px(12.))
                .py(px(6.))
                .gap(px(8.))
                .text_size(theme::size::SM)
                .text_color(t.destructive)
                .child(div().flex_1().min_w_0().text_start().child(says))
                .child(
                    Button::new("fg-database-again")
                        .small()
                        .label(t!("Try again"))
                        .on_click(cx.listener(|this, _, window, cx| this.again(window, cx))),
                )
        });
        let grid = self.grid.clone();
        let table = DataTable::new(&self.grid)
            .bordered(false)
            .accessibility_label(t!("Rows of {name}", name = self.table.name.clone()));
        let rows = col()
            .size_full()
            .min_w_0()
            .on_key_down(cx.listener(Self::on_key))
            .child(self.filter.clone())
            .children(trouble)
            .child(
                div()
                    .id("fg-database-rows-menu")
                    .flex_1()
                    .min_h_0()
                    .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        if event.button == MouseButton::Right {
                            // Unless a cell is hit there is no menu.
                            this.grid.update(cx, |grid, _| grid.delegate_mut().clicked = None);
                        }
                    }))
                    .child(table)
                    .context_menu(move |menu, _, cx| grid.read(cx).delegate().menu(&grid.downgrade(), menu, cx)),
            )
            .child(self.foot(cx));
        h_resizable("fg-database-rows")
            .child(resizable_panel().child(rows))
            .child(
                resizable_panel()
                    .size(CELL)
                    .size_range(CELL_LEAST..Pixels::MAX)
                    .child(self.cell.clone()),
            )
    }
}
