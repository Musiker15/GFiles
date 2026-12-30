//! What was changed in the window and isn't written yet, as its views share it.

use fg_database::{Changes, RowChange, RowId, Session, Set, Table, TableKind, Value, typed};
use glint_kit::kit::prelude::*;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;

/// Something happened to the changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Edited {
    /// Something else is to become of the rows, or it was written.
    Changed,
    /// A step in this table was taken back, or again.
    Stepped(String),
}

/// A change that waits for the one before it.
type Later = Box<dyn FnOnce(&mut Edits, &mut Context<Edits>)>;

/// What a cell is to get.
#[derive(Clone, Debug)]
pub(super) enum Put {
    /// What someone typed, which may be a number.
    Typed(String),
    Value(Value),
}

/// A cell that gets something else.
#[derive(Clone, Debug)]
pub(super) struct Cell {
    pub(super) row: RowId,
    pub(super) column: usize,
    /// What is in it in the database, if all of that is known.
    pub(super) before: Option<Value>,
    pub(super) put: Put,
}

impl Cell {
    /// What `before` becomes.
    fn into_set(self, table: &Table, before: Value) -> Option<Set> {
        let now = put(self.put, table, self.column, &before)?;
        Some(Set {
            row: self.row,
            column: self.column,
            before,
            now,
        })
    }
}

/// The value that `put` is in the column `at` of `table`. `None` if there is no such column, or it can't be written.
pub(super) fn put(put: Put, table: &Table, at: usize, before: &Value) -> Option<Value> {
    let column = table.columns.get(at).filter(|column| !column.is_generated)?;
    Some(match put {
        Put::Typed(text) => typed(&text, column, before),
        Put::Value(value) => value,
    })
}

/// The changes.
#[derive(Default)]
pub(super) struct Edits {
    changes: Changes,
    /// Something is read that a change needs to know.
    waiting: Option<Task<()>>,
    /// What came meanwhile, the first of it first.
    queue: VecDeque<Later>,
    /// They are being written, so nothing can be changed.
    is_writing: bool,
    /// Nothing can be changed in the database at all.
    is_read_only: bool,
    id: Option<EntityId>,
}

impl EventEmitter<Edited> for Edits {}

/// The windows with something that isn't written yet.
#[derive(Default)]
struct Unsaved(HashSet<EntityId>);

impl Global for Unsaved {}

/// Whether a database's window has changes that would be lost with it.
#[must_use]
pub fn has_unsaved(cx: &App) -> bool {
    cx.try_global::<Unsaved>().is_some_and(|unsaved| !unsaved.0.is_empty())
}

impl Edits {
    pub(super) fn new(is_read_only: bool, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| this.tell(false, cx)).detach();
        Self {
            is_read_only,
            id: Some(cx.entity_id()),
            ..Self::default()
        }
    }

    pub(super) fn changes(&self) -> &Changes {
        &self.changes
    }

    /// Tells whether the window has something that isn't written yet.
    fn tell(&self, has_some: bool, cx: &mut App) {
        let Some(id) = self.id else { return };
        let unsaved = &mut cx.default_global::<Unsaved>().0;
        if has_some {
            unsaved.insert(id);
        } else {
            unsaved.remove(&id);
        }
    }

    /// What becomes of `row` of `table`, if anything does.
    pub(super) fn of(&self, table: &str, row: &RowId) -> Option<&RowChange> {
        self.changes.of(table)?.of(row)
    }

    /// Whether the rows of `table` can be changed at all.
    pub(super) fn can_ever_change(&self, table: &Table) -> bool {
        !self.is_read_only && table.has_keys() && table.kind != TableKind::View
    }

    /// Whether the rows of `table` can be changed now.
    pub(super) fn can_change(&self, table: &Table) -> bool {
        !self.is_writing && self.can_ever_change(table)
    }

    /// Whether a change waits for something that is read.
    pub(super) fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub(super) fn is_writing(&self) -> bool {
        self.is_writing
    }

    pub(super) fn set_writing(&mut self, is_writing: bool, cx: &mut Context<Self>) {
        self.is_writing = is_writing;
        self.edited(cx);
    }

    /// Fills `cells` of `table` and adds the rows `added` to it, as one step. What isn't known of the cells is read first.
    pub(super) fn edit(
        &mut self,
        session: &Session,
        table: &Arc<Table>,
        cells: Vec<Cell>,
        added: Vec<BTreeMap<usize, Value>>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_change(table) {
            return;
        }
        if self.is_waiting() {
            let (session, table) = (session.clone(), table.clone());
            self.queue
                .push_back(Box::new(move |this, cx| this.edit(&session, &table, cells, added, cx)));
            return;
        }
        let is_known = |cell: &Cell| cell.before.is_some() || matches!(cell.row, RowId::New(_));
        if cells.iter().all(is_known) {
            let sets = cells.into_iter().filter_map(|mut cell| {
                let before = cell.before.take().unwrap_or(Value::Null);
                cell.into_set(table, before)
            });
            self.changes.edit(&table.name, sets.collect(), added);
            self.edited(cx);
            return;
        }
        let of = table.clone();
        let answer = session.ask(move |open| {
            let mut sets = Vec::with_capacity(cells.len());
            for mut cell in cells {
                let before = match (cell.before.take(), &cell.row) {
                    (Some(before), _) => Some(before),
                    (None, RowId::New(_)) => Some(Value::Null),
                    (None, RowId::There(key)) => open.row(&of, key, &[cell.column])?.and_then(|mut row| row.pop()),
                };
                // Of a row that is gone nothing can be changed.
                sets.extend(before.and_then(|before| cell.into_set(&of, before)));
            }
            Ok(sets)
        });
        let name = table.name.clone();
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                if let Ok(sets) = read {
                    this.changes.edit(&name, sets, added);
                }
                this.go_on(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Deletes `rows` of `table`.
    pub(super) fn delete(&mut self, session: &Session, table: &Arc<Table>, rows: Vec<RowId>, cx: &mut Context<Self>) {
        if !self.can_change(table) {
            return;
        }
        if self.is_waiting() {
            let (session, table) = (session.clone(), table.clone());
            self.queue
                .push_back(Box::new(move |this, cx| this.delete(&session, &table, rows, cx)));
            return;
        }
        let (of, name) = (table.clone(), table.name.clone());
        let answer = session.ask(move |open| {
            let mut told = Vec::with_capacity(rows.len());
            for row in rows {
                let digest = match &row {
                    RowId::New(_) => Some(0),
                    RowId::There(key) => open.digests(&of, std::slice::from_ref(key))?.pop().flatten(),
                };
                told.extend(digest.map(|digest| (row, digest)));
            }
            Ok(told)
        });
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                if let Ok(rows) = read {
                    // One that is to be deleted already stays so.
                    let rows = rows.into_iter().filter(|(row, _)| {
                        let change = this.changes.of(&name).and_then(|changes| changes.of(row));
                        !matches!(change, Some(RowChange::Deleted(_)))
                    });
                    let rows = rows.collect();
                    this.changes.delete(&name, rows);
                }
                this.go_on(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Leaves `rows` of `table` as they are in the database.
    pub(super) fn revert(&mut self, table: &str, rows: Vec<RowId>, cx: &mut Context<Self>) {
        if !self.is_writing {
            self.changes.revert(table, rows);
            self.edited(cx);
        }
    }

    /// Takes the last step back, or again if it `is_redo`.
    pub(super) fn step(&mut self, is_redo: bool, cx: &mut Context<Self>) {
        if self.is_writing {
            return;
        }
        if self.is_waiting() {
            self.queue.push_back(Box::new(move |this, cx| this.step(is_redo, cx)));
            return;
        }
        let table = if is_redo {
            self.changes.redo()
        } else {
            self.changes.undo()
        };
        if let Some(table) = table {
            cx.emit(Edited::Stepped(table));
            self.edited(cx);
        }
    }

    /// Forgets all of it.
    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        self.queue.clear();
        self.changes.clear();
        self.edited(cx);
    }

    /// What was waited for is there: the next one, or all is known.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.waiting.is_none()
            && let Some(next) = self.queue.pop_front()
        {
            next(self, cx);
        }
        self.edited(cx);
    }

    fn edited(&mut self, cx: &mut Context<Self>) {
        self.tell(!self.changes.is_empty() || self.is_waiting() || self.is_writing, cx);
        cx.emit(Edited::Changed);
        cx.notify();
    }
}
