//! What was changed in the window and isn't written yet, as its views share it.

use super::why;
use fg_database::{
    Cell as Seen, Changes, Conflict, Key, Kind, Line, Refused, RowChange, RowId, Session, Set, Table, TableChanges,
    TableKind, Value, pasted, typed,
};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Something happened to the changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Edited {
    /// Something else is to become of the rows, or it was written.
    Changed,
    /// A step in this table was taken back, or again.
    Stepped(String),
    /// Something couldn't be changed: what that was, and why.
    Failed(SharedString, SharedString),
}

/// What someone saw in the rows that they change, as far as it was read.
pub(super) type AsSeen = HashMap<Key, Vec<Seen>>;

/// A change that waits for the one before it.
type Later = Box<dyn FnOnce(&mut Edits, &mut Context<Edits>)>;

/// What a cell is to get.
#[derive(Clone, Debug)]
pub(super) enum Put {
    /// What someone typed, which may be a number.
    Typed(String),
    /// What was copied from a table.
    Pasted {
        text: String,
        /// Whether that was another program's.
        is_foreign: bool,
    },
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
        Put::Pasted { text, is_foreign } => pasted(&text, column, before, is_foreign),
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

/// Whether `value` is a text of which something was lost when it was read, as it isn't valid UTF-8.
pub(super) fn is_broken(value: &Value) -> bool {
    matches!(value, Value::Text(text) if text.contains(char::REPLACEMENT_CHARACTER))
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
        // What a search for words finds isn't what is in it, so writing there may leave it with both.
        !self.is_read_only && table.has_keys() && table.kind == TableKind::Table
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

    /// Fills `cells` of `table` and adds the rows `added` to it, as one step. What isn't known of the cells is read first. Rows that
    /// aren't as they were `seen` any more are asked about when they are written.
    pub(super) fn edit(
        &mut self,
        session: &Session,
        table: &Arc<Table>,
        mut cells: Vec<Cell>,
        added: Vec<BTreeMap<usize, Value>>,
        seen: AsSeen,
        cx: &mut Context<Self>,
    ) {
        if !self.can_change(table) {
            return;
        }
        if self.is_waiting() {
            let (session, table) = (session.clone(), table.clone());
            self.queue.push_back(Box::new(move |this, cx| {
                this.edit(&session, &table, cells, added, seen, cx);
            }));
            return;
        }
        for cell in cells.iter_mut().filter(|cell| cell.before.is_none()) {
            if let Some(RowChange::Cells(changed)) = self.of(&table.name, &cell.row) {
                cell.before = changed.get(&cell.column).map(|change| change.before.clone());
            }
        }
        let is_known = |cell: &Cell| cell.before.is_some() || matches!(cell.row, RowId::New(_));
        if cells.iter().all(is_known) {
            let sets = cells.into_iter().filter_map(|mut cell| {
                let before = cell.before.take().unwrap_or(Value::Null);
                cell.into_set(table, before)
            });
            self.changes.edit(&table.name, sets.collect(), added);
            self.look_up(session, table, seen, cx);
            self.edited(cx);
            return;
        }
        let of = table.clone();
        let answer = session.ask(move |open| {
            let mut sets = Vec::with_capacity(cells.len());
            let mut is_gone = false;
            for mut cell in cells {
                let before = match (cell.before.take(), &cell.row) {
                    (Some(before), _) => Some(before),
                    (None, RowId::New(_)) => Some(Value::Null),
                    (None, RowId::There(key)) => open.row(&of, key, &[cell.column])?.and_then(|mut row| row.pop()),
                };
                // Of a row that is gone nothing can be changed.
                is_gone |= before.is_none();
                sets.extend(before.and_then(|before| cell.into_set(&of, before)));
            }
            Ok((sets, is_gone))
        });
        let (session, table) = (session.clone(), table.clone());
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                let title = || t!("Couldn't change the cells");
                match read {
                    Ok((sets, is_gone)) => {
                        if is_gone {
                            cx.emit(Edited::Failed(title(), t!("The row was deleted.")));
                        }
                        this.changes.edit(&table.name, sets, added);
                        this.look_up(&session, &table, seen, cx);
                    }
                    Err(refused) => cx.emit(Edited::Failed(title(), why(&refused))),
                }
                this.go_on(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Finds out what there is in the rows of `table` that were changed just now, to know them again when they are written.
    fn look_up(&mut self, session: &Session, table: &Arc<Table>, mut seen: AsSeen, cx: &mut Context<Self>) {
        let unseen = self
            .changes
            .of(&table.name)
            .map(TableChanges::unseen)
            .unwrap_or_default();
        if unseen.is_empty() {
            return;
        }
        let rows = unseen.into_iter().map(|key| {
            let cells = seen.remove(&key);
            (key, cells)
        });
        let rows: Vec<_> = rows.collect();
        let of = table.clone();
        let answer = session.ask(move |open| {
            let digests = open.digests_as_seen(&of, &rows)?;
            let keys = rows.into_iter().map(|(key, _)| key);
            // One that is gone may come back as another one.
            Ok(Vec::from_iter(
                keys.zip(digests.into_iter().map(Option::unwrap_or_default)),
            ))
        });
        let name = table.name.clone();
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                match read {
                    Ok(rows) => this.changes.saw(&name, rows),
                    Err(refused) => {
                        // Without that number another row could be written over, so what was just changed isn't kept.
                        this.changes.take_back();
                        cx.emit(Edited::Failed(t!("Couldn't change the cells"), why(&refused)));
                    }
                }
                this.go_on(cx);
            })
            .ok();
        }));
    }

    /// Adds rows to `table` with what is in the `columns` of its `lines`.
    pub(super) fn double(
        &mut self,
        session: &Session,
        table: &Arc<Table>,
        lines: Vec<Line>,
        columns: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_change(table) {
            return;
        }
        if self.is_waiting() {
            let (session, table) = (session.clone(), table.clone());
            self.queue.push_back(Box::new(move |this, cx| {
                this.double(&session, &table, lines, columns, cx);
            }));
            return;
        }
        let of = table.clone();
        let answer = session.ask(move |open| {
            let rows = open.lines(&of, &lines, &columns)?;
            if rows.iter().flatten().flatten().any(is_broken) {
                return Err(Refused {
                    kind: Kind::Other,
                    says: t!(
                        "There is a text in them that isn't valid UTF-8, and it wouldn't be the same in the new rows."
                    )
                    .into(),
                });
            }
            let row = |row: Vec<Option<Value>>| {
                let cells = columns.iter().copied().zip(row);
                cells.filter_map(|(at, value)| Some((at, value?))).collect()
            };
            Ok(rows.into_iter().map(row).collect())
        });
        let name = table.name.clone();
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                match read {
                    Ok(rows) => {
                        this.changes.edit(&name, Vec::new(), rows);
                    }
                    Err(refused) => {
                        cx.emit(Edited::Failed(t!("Couldn't duplicate the rows"), why(&refused)));
                    }
                }
                this.go_on(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Deletes `rows` of `table`, of which this was `seen`.
    pub(super) fn delete(
        &mut self,
        session: &Session,
        table: &Arc<Table>,
        rows: Vec<RowId>,
        mut seen: AsSeen,
        cx: &mut Context<Self>,
    ) {
        if !self.can_change(table) {
            return;
        }
        if self.is_waiting() {
            let (session, table) = (session.clone(), table.clone());
            self.queue
                .push_back(Box::new(move |this, cx| this.delete(&session, &table, rows, seen, cx)));
            return;
        }
        let (of, name) = (table.clone(), table.name.clone());
        let answer = session.ask(move |open| {
            let mut told = Vec::with_capacity(rows.len());
            for row in rows {
                let digest = match &row {
                    RowId::New(_) => Some(0),
                    RowId::There(key) => {
                        let row = (key.clone(), seen.remove(key));
                        open.digests_as_seen(&of, &[row])?.pop().flatten()
                    }
                };
                told.extend(digest.map(|digest| (row, digest)));
            }
            Ok(told)
        });
        self.waiting = Some(cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.waiting = None;
                match read {
                    Ok(rows) => {
                        // One that is to be deleted already stays so.
                        let rows = rows.into_iter().filter(|(row, _)| {
                            let change = this.changes.of(&name).and_then(|changes| changes.of(row));
                            !matches!(change, Some(RowChange::Deleted(_)))
                        });
                        let rows = rows.collect();
                        this.changes.delete(&name, rows);
                    }
                    Err(refused) => cx.emit(Edited::Failed(t!("Couldn't delete the rows"), why(&refused))),
                }
                this.go_on(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Leaves `rows` of `table` as they are in the database.
    pub(super) fn revert(&mut self, table: &str, rows: Vec<RowId>, cx: &mut Context<Self>) {
        if self.is_waiting() {
            let table = table.to_owned();
            self.queue
                .push_back(Box::new(move |this, cx| this.revert(&table, rows, cx)));
        } else if !self.is_writing {
            self.changes.revert(table, rows);
            self.edited(cx);
        }
    }

    /// Has what others have written stay, where these `conflicts` are.
    pub(super) fn give_way(&mut self, conflicts: &[Conflict], cx: &mut Context<Self>) {
        if !self.is_writing && !self.is_waiting() {
            self.changes.give_way(conflicts);
            self.edited(cx);
        }
    }

    /// Forgets the steps in `table`, which is another one now, so that none of them is taken again.
    pub(super) fn forget(&mut self, table: &str) {
        self.changes.forget(table);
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
