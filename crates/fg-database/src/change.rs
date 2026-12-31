//! What was changed in the rows and isn't written yet, and the steps back.

use crate::{Conflict, Value};
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

/// What tells a row of a table from the others: its number, or what is in the columns of its key.
#[derive(Clone, Debug)]
pub struct Key(pub(crate) Vec<Value>);

impl Key {
    /// The number, or what is in the columns of the key.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.0
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len() && self.0.iter().zip(&other.0).all(|(one, two)| is_same(one, two))
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for value in &self.0 {
            hash(value, state);
        }
    }
}

/// Whether nothing tells `one` from `two`, not even their types.
#[must_use]
pub fn is_same(one: &Value, two: &Value) -> bool {
    match (one, two) {
        // A number that is none is the same as itself here.
        (Value::Real(one), Value::Real(two)) => one.to_bits() == two.to_bits(),
        _ => one == two,
    }
}

pub(crate) fn hash(value: &Value, state: &mut impl Hasher) {
    std::mem::discriminant(value).hash(state);
    match value {
        Value::Null => {}
        Value::Integer(value) => value.hash(state),
        Value::Real(value) => value.to_bits().hash(state),
        Value::Text(text) => text.hash(state),
        Value::Blob(bytes, _) => bytes.hash(state),
    }
}

/// A row of a table.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowId {
    /// One that is in the table.
    There(Key),
    /// One that was added, in the order of their numbers.
    New(u64),
}

/// What becomes of a cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// What was in it when it was changed first, whole.
    pub before: Value,
    pub now: Value,
}

/// What becomes of a row.
#[derive(Clone, Debug, PartialEq)]
pub enum RowChange {
    /// These columns get something else.
    Cells(BTreeMap<usize, Change>),
    /// It is deleted. The number stands for all that was in it when that was asked for ([`Open::digests`](crate::Open::digests)).
    Deleted(u64),
    /// It is new, with this in its columns. The others have what the table gives them.
    Added(BTreeMap<usize, Value>),
}

/// What becomes of the rows of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableChanges {
    rows: HashMap<RowId, RowChange>,
    /// The numbers of the new ones, in order.
    added: Vec<u64>,
    /// What stands for all that was in a row when a cell of it was changed first ([`Open::digests`](crate::Open::digests)). Its key
    /// alone doesn't tell it: a number is given to another row once it is free.
    seen: HashMap<Key, u64>,
}

impl TableChanges {
    /// What becomes of `row`, if anything does.
    #[must_use]
    pub fn of(&self, row: &RowId) -> Option<&RowChange> {
        self.rows.get(row)
    }

    /// The number for all that was in the row `key` when a cell of it was changed, if that is known.
    #[must_use]
    pub fn seen(&self, key: &Key) -> Option<u64> {
        self.seen.get(key).copied()
    }

    /// The rows with changed cells of which that number isn't known yet.
    #[must_use]
    pub fn unseen(&self) -> Vec<Key> {
        let rows = self.rows.iter().filter_map(|(row, change)| match (row, change) {
            (RowId::There(key), RowChange::Cells(_)) if !self.seen.contains_key(key) => Some(key.clone()),
            _ => None,
        });
        rows.collect()
    }

    /// The rows that were added, the first one first.
    pub fn added(&self) -> impl ExactSizeIterator<Item = RowId> + '_ {
        self.added.iter().map(|number| RowId::New(*number))
    }

    /// How many rows were added.
    #[must_use]
    pub fn count_added(&self) -> usize {
        self.added.len()
    }

    /// The row that was added as number `at`.
    #[must_use]
    pub fn added_at(&self, at: usize) -> Option<RowId> {
        self.added.get(at).map(|number| RowId::New(*number))
    }

    /// All rows that something becomes of, in no order.
    pub fn rows(&self) -> impl Iterator<Item = (&RowId, &RowChange)> {
        self.rows.iter()
    }

    /// Puts `change` in the place of what becomes of `row`, and gives that back.
    fn put(&mut self, row: &RowId, change: Option<RowChange>) -> Option<RowChange> {
        if let RowId::New(number) = row {
            match (self.added.binary_search(number), &change) {
                (Err(at), Some(_)) => self.added.insert(at, *number),
                (Ok(at), None) => {
                    self.added.remove(at);
                }
                _ => {}
            }
        }
        match change {
            Some(change) => self.rows.insert(row.clone(), change),
            None => self.rows.remove(row),
        }
    }
}

/// Something for a cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub row: RowId,
    /// The column's place in the table.
    pub column: usize,
    /// What is in it in the database, whole. Of a row that was added nothing is there yet.
    pub before: Value,
    pub now: Value,
}

/// What a step did: the table, and what was to become of each of its rows before.
#[derive(Clone, Debug)]
struct Step {
    table: String,
    rows: Vec<(RowId, Option<RowChange>)>,
}

/// Everything that was changed in a database and isn't written yet.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    tables: BTreeMap<String, TableChanges>,
    done: Vec<Step>,
    undone: Vec<Step>,
    next: u64,
}

impl Changes {
    /// How many rows something becomes of.
    #[must_use]
    pub fn count(&self) -> usize {
        self.tables.values().map(|table| table.rows.len()).sum()
    }

    /// Whether nothing was changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count() == 0
    }

    /// What becomes of the rows of `table`.
    #[must_use]
    pub fn of(&self, table: &str) -> Option<&TableChanges> {
        self.tables.get(table)
    }

    /// The tables whose rows were changed.
    pub fn tables(&self) -> impl Iterator<Item = (&str, &TableChanges)> {
        self.tables
            .iter()
            .filter(|(_, changes)| !changes.rows.is_empty())
            .map(|(name, changes)| (name.as_str(), changes))
    }

    /// Fills `cells` of `table`, and adds the rows `added` to it, as one step. Cells of rows that are deleted stay as they are.
    /// The new rows are given back.
    pub fn edit(&mut self, table: &str, cells: Vec<Set>, added: Vec<BTreeMap<usize, Value>>) -> Vec<RowId> {
        let now = self.tables.entry(table.to_owned()).or_default();
        let mut wanted: HashMap<RowId, Option<RowChange>> = HashMap::new();
        let mut order = Vec::new();
        for set in cells {
            let change = wanted.entry(set.row.clone()).or_insert_with(|| {
                order.push(set.row.clone());
                now.rows.get(&set.row).cloned()
            });
            match change {
                Some(RowChange::Deleted(_)) => {}
                Some(RowChange::Added(cells)) => {
                    cells.insert(set.column, set.now);
                }
                _ if matches!(set.row, RowId::New(_)) => {}
                Some(RowChange::Cells(cells)) => {
                    let before = cells.remove(&set.column).map_or(set.before, |change| change.before);
                    if !is_same(&before, &set.now) {
                        cells.insert(set.column, Change { before, now: set.now });
                    }
                    if cells.is_empty() {
                        *change = None;
                    }
                }
                None if is_same(&set.before, &set.now) => {}
                None => {
                    let of_cell = Change {
                        before: set.before,
                        now: set.now,
                    };
                    *change = Some(RowChange::Cells(BTreeMap::from([(set.column, of_cell)])));
                }
            }
        }
        let mut rows: Vec<_> = order
            .into_iter()
            .filter_map(|row| {
                let change = wanted.remove(&row)?;
                Some((row, change))
            })
            .collect();
        for (row, change) in &rows {
            // What was known of a row that was left as it is may not be so any more.
            if let RowId::There(key) = row
                && change.is_some()
                && !now.rows.contains_key(row)
            {
                now.seen.remove(key);
            }
        }
        let mut new = Vec::new();
        for cells in added {
            let row = RowId::New(self.next);
            self.next += 1;
            new.push(row.clone());
            rows.push((row, Some(RowChange::Added(cells))));
        }
        self.take(table, rows);
        new
    }

    /// Deletes `rows` of `table`, each with its digest ([`Open::digests`](crate::Open::digests)). One that was only added is gone
    /// at once.
    pub fn delete(&mut self, table: &str, rows: Vec<(RowId, u64)>) {
        let rows = rows
            .into_iter()
            .map(|(row, digest)| {
                let change = matches!(row, RowId::There(_)).then_some(RowChange::Deleted(digest));
                (row, change)
            })
            .collect();
        self.take(table, rows);
    }

    /// Keeps what is in `rows` of `table` when a cell of them is changed first ([`TableChanges::seen`]).
    pub fn saw(&mut self, table: &str, rows: impl IntoIterator<Item = (Key, u64)>) {
        let Some(now) = self.tables.get_mut(table) else { return };
        for (key, digest) in rows {
            now.seen.entry(key).or_insert(digest);
        }
    }

    /// What was changed here gives way to what others have written, where these `conflicts` are. Other cells of such a row stay
    /// changed.
    pub fn give_way(&mut self, conflicts: &[Conflict]) {
        let mut tables: BTreeMap<&str, Vec<(RowId, Option<RowChange>)>> = BTreeMap::new();
        for conflict in conflicts {
            let Some(now) = self.tables.get(&conflict.table) else {
                continue;
            };
            let rows = tables.entry(&conflict.table).or_default();
            let at = rows
                .iter()
                .position(|(row, _)| *row == conflict.row)
                .unwrap_or_else(|| {
                    rows.push((conflict.row.clone(), now.of(&conflict.row).cloned()));
                    rows.len() - 1
                });
            let change = &mut rows[at].1;
            match (change.as_mut(), &conflict.cell) {
                (Some(RowChange::Cells(cells)), Some((column, ..)))
                    if cells.len() > 1 || !cells.contains_key(column) =>
                {
                    cells.remove(column);
                }
                _ => *change = None,
            }
        }
        for conflict in conflicts {
            if let (RowId::There(key), Some(digest), Some(now)) =
                (&conflict.row, conflict.now, self.tables.get_mut(&conflict.table))
            {
                now.seen.insert(key.clone(), digest);
            }
        }
        for (table, rows) in tables {
            self.take(table, rows);
        }
    }

    /// Forgets the steps in `table`, as its columns are others now. Nothing may be changed in it.
    pub fn forget(&mut self, table: &str) {
        self.done.retain(|step| step.table != table);
        self.undone.retain(|step| step.table != table);
        self.tables.remove(table);
    }

    /// Leaves `rows` of `table` as they are in the database.
    pub fn revert(&mut self, table: &str, rows: Vec<RowId>) {
        self.take(table, rows.into_iter().map(|row| (row, None)).collect());
    }

    /// Has `rows` of `table` become this, as a step that can be taken back.
    fn take(&mut self, table: &str, rows: Vec<(RowId, Option<RowChange>)>) {
        let now = self.tables.entry(table.to_owned()).or_default();
        let is_another = |(row, change): &(RowId, Option<RowChange>)| now.rows.get(row) != change.as_ref();
        let rows: Vec<_> = rows.into_iter().filter(is_another).collect();
        if rows.is_empty() {
            return;
        }
        let step = self.go(Step {
            table: table.to_owned(),
            rows,
        });
        self.done.push(step);
        self.undone.clear();
    }

    /// Takes `step`, and gives the one that leads back.
    fn go(&mut self, step: Step) -> Step {
        let table = self.tables.entry(step.table.clone()).or_default();
        let mut rows: Vec<_> = step
            .rows
            .into_iter()
            .map(|(row, change)| {
                let before = table.put(&row, change);
                (row, before)
            })
            .collect();
        rows.reverse();
        Step {
            table: step.table,
            rows,
        }
    }

    /// Whether there is a step to take back.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    /// Whether a step was taken back that can be taken again.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// Takes the last step back, and names its table.
    pub fn undo(&mut self) -> Option<String> {
        let step = self.done.pop()?;
        let back = self.go(step);
        let table = back.table.clone();
        self.undone.push(back);
        Some(table)
    }

    /// Has the last step never have been.
    pub fn take_back(&mut self) {
        self.undo();
        self.undone.pop();
    }

    /// Takes the last step again that was taken back, and names its table.
    pub fn redo(&mut self) -> Option<String> {
        let step = self.undone.pop()?;
        let back = self.go(step);
        let table = back.table.clone();
        self.done.push(back);
        Some(table)
    }

    /// Forgets all of it, as it was written or isn't wanted.
    pub fn clear(&mut self) {
        *self = Self {
            next: self.next,
            ..Self::default()
        };
    }
}
