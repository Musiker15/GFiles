//! What was changed is written: all of it in one transaction, or nothing.

use crate::catalog::Key as Told;
use crate::change::{Changes, Key, RowChange, RowId, TableChanges, hash, is_same};
use crate::{Cell, Kind, Open, Refused, Table, Value, quoted};
use glint_win::sqlite::{Access, Connection};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hasher as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// So often is tried again what the database didn't take because of a row that comes later.
const MOST_ROUNDS: usize = 100;

/// A cell or a row that another program has changed since.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub table: String,
    pub row: RowId,
    /// The column, and what is in it now and what it was to get. `None` where it isn't about one cell: something else in the row was
    /// changed, or it is another row that has its number now.
    pub cell: Option<(usize, Value, Value)>,
    /// The number for all that is in the row now ([`Open::digests`]). `None` if it isn't there any more.
    pub now: Option<u64>,
    /// Whether the row was to be deleted.
    pub is_deletion: bool,
}

/// Why nothing was written.
#[derive(Clone, Debug, PartialEq)]
pub enum NotWritten {
    /// It isn't about a row.
    Refused(Refused),
    /// The database doesn't take this row.
    Row {
        table: String,
        row: RowId,
        refused: Refused,
    },
    /// Others have changed these rows in the meantime.
    Conflicts(Vec<Conflict>),
    /// This table is another one than when its rows were read.
    Structure(String),
    /// No copy could be made first.
    NoCopy(Refused),
}

impl From<Refused> for NotWritten {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// How the changes are to be written.
#[derive(Clone, Debug, Default)]
pub struct How {
    /// What others have written that is written over all the same. Anything else they have written keeps all of it from being done.
    pub over: Vec<Conflict>,
    /// Where a copy of the database goes before anything is written. There is no file yet.
    pub copy: Option<PathBuf>,
}

impl Open {
    /// Writes `changes` to the database, whose `tables` were those when they were made: all of them, or none.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn write(&self, changes: &Changes, tables: &[Table], how: &How) -> Result<(), NotWritten> {
        let writer = Self::to_write(self.path())?;
        if let Some(copy) = &how.copy {
            writer.copy_to(copy).map_err(NotWritten::NoCopy)?;
        }
        // The deletion of an order takes its lines along, or isn't allowed, if the tables say so. It can't be switched on in a
        // transaction.
        writer.connection.run("PRAGMA foreign_keys = ON", &[])?;
        writer.connection.run("BEGIN IMMEDIATE", &[])?;
        let written = writer.write_all(changes, tables, &how.over);
        let ended = match written {
            Ok(()) => writer.connection.run("COMMIT", &[]).map_err(NotWritten::Refused),
            Err(why) => Err(why),
        };
        if ended.is_err() {
            // Where the failure has ended the transaction already there is nothing to take back.
            writer.connection.run("ROLLBACK", &[]).ok();
        }
        ended
    }

    /// Opens the database at `path` to be written to.
    ///
    /// # Errors
    ///
    /// When that can't be.
    fn to_write(path: &Path) -> Result<Self, Refused> {
        let open = Self::as_it_is(path, Access::Write)?;
        open.connection.run("PRAGMA query_only = OFF", &[])?;
        Ok(open)
    }

    /// # Errors
    ///
    /// As [`write`](Self::write), and the transaction is still to be taken back then.
    fn write_all(&self, changes: &Changes, tables: &[Table], over: &[Conflict]) -> Result<(), NotWritten> {
        let now = self.catalog()?;
        let mut all = Vec::new();
        for (name, changes) in changes.tables() {
            let table = tables.iter().find(|table| table.name == name);
            match table.filter(|table| now.table(name) == Some(table)) {
                Some(table) if table.has_keys() => all.push((table, changes)),
                _ => return Err(NotWritten::Structure(name.to_owned())),
            }
        }
        let mut known: HashMap<(&str, &RowId), Vec<&Conflict>> = HashMap::new();
        for conflict in over {
            known
                .entry((&conflict.table, &conflict.row))
                .or_default()
                .push(conflict);
        }
        let mut conflicts = Vec::new();
        for (table, changes) in &all {
            self.compare(table, changes, &mut conflicts)?;
        }
        conflicts.retain(|conflict| {
            let known = known.get(&(conflict.table.as_str(), &conflict.row));
            !known.is_some_and(|known| known.contains(&conflict))
        });
        if !conflicts.is_empty() {
            return Err(NotWritten::Conflicts(conflicts));
        }
        self.write_jobs(self.jobs(&all)?)
    }

    /// What there is to do for the changes of `all` tables. What is deleted first makes room for what mustn't be there twice.
    ///
    /// # Errors
    ///
    /// When it can't be read how the tables are made.
    fn jobs<'a>(&self, all: &[(&'a Table, &TableChanges)]) -> Result<Vec<Job<'a>>, Refused> {
        let (mut deleted, mut changed, mut added) = (Vec::new(), Vec::new(), Vec::new());
        for &(table, changes) in all {
            let or = self.or_abort(table)?;
            let name = quoted(&table.name);
            // The same changes are written in the same order each time.
            let mut rows: Vec<_> = changes.rows().collect();
            rows.sort_by(|(one, _), (two, _)| order(one, two));
            for (row, change) in rows {
                let job = |sql, values| Job {
                    table,
                    row: row.clone(),
                    sql,
                    values,
                };
                match (row, change) {
                    (RowId::There(key), RowChange::Deleted(_)) => {
                        let sql = format!("DELETE FROM main.{name} WHERE {}", table.same_key());
                        deleted.push(job(sql, key.0.clone()));
                    }
                    (RowId::There(key), RowChange::Cells(cells)) => {
                        let sets: Vec<String> = cells
                            .keys()
                            .filter_map(|at| table.columns.get(*at))
                            .map(|column| format!("{} = ?", quoted(&column.name)))
                            .collect();
                        let sql = format!(
                            "UPDATE{or} main.{name} SET {} WHERE {}",
                            sets.join(", "),
                            table.same_key()
                        );
                        let values = cells.values().map(|change| &change.now).chain(&key.0);
                        changed.push(job(sql, values.cloned().collect()));
                    }
                    _ => {}
                }
            }
            for row in changes.added() {
                if let Some(RowChange::Added(cells)) = changes.of(&row) {
                    let (sql, values) = insert(table, or, cells);
                    added.push(Job {
                        table,
                        row,
                        sql,
                        values,
                    });
                }
            }
        }
        Ok(deleted.into_iter().chain(changed).chain(added).collect())
    }

    /// What has a row of `table` that breaks a rule refused, where the table itself says that such a row takes the place of the other
    /// one, or ends the transaction. It isn't always said, since the triggers of the table go by it too.
    ///
    /// # Errors
    ///
    /// When it can't be read how the table is made.
    fn or_abort(&self, table: &Table) -> Result<&'static str, Refused> {
        let sql = "SELECT 1 FROM main.sqlite_schema WHERE type = 'table' AND name = ? AND sql LIKE '%conflict%'";
        let rows = self.connection.rows(sql, &[Value::Text(table.name.clone())])?;
        Ok(if rows.is_empty() { "" } else { " OR ABORT" })
    }

    /// Writes `jobs`. One that breaks a rule is tried again after the others, since a line can go before its order in no other way, and
    /// a place in a list is only free once the one after it has moved on.
    ///
    /// # Errors
    ///
    /// Why the first one that is left can't be written.
    fn write_jobs(&self, mut jobs: Vec<Job<'_>>) -> Result<(), NotWritten> {
        for round in 1.. {
            let count = jobs.len();
            let mut left = Vec::new();
            let mut first = None;
            for job in jobs {
                match self.write_job(&job) {
                    Ok(()) => {}
                    // A trigger may have ended the transaction. Whatever is written then stays.
                    Err((why, true)) if self.connection.is_in_transaction() => {
                        first.get_or_insert(why);
                        left.push(job);
                    }
                    Err((why, _)) => return Err(why),
                }
            }
            let Some(why) = first else { break };
            if left.len() == count || round >= MOST_ROUNDS {
                return Err(why);
            }
            // Those that make room for each other one by one are done in one more round, whichever way they go.
            left.reverse();
            jobs = left;
        }
        Ok(())
    }

    /// Writes one row.
    ///
    /// # Errors
    ///
    /// Why the database doesn't take it, and whether it may after others were written.
    fn write_job(&self, job: &Job<'_>) -> Result<(), (NotWritten, bool)> {
        let of_row = |refused: Refused| match refused.kind {
            // These say nothing of the row.
            Kind::Full | Kind::Damaged | Kind::Locked | Kind::ReadOnly | Kind::Stopped | Kind::CannotOpen => {
                (NotWritten::Refused(refused), false)
            }
            kind => {
                let why = NotWritten::Row {
                    table: job.table.name.clone(),
                    row: job.row.clone(),
                    refused,
                };
                (why, kind == Kind::Rule)
            }
        };
        self.connection.run(&job.sql, &job.values).map_err(of_row)?;
        let says = match (self.connection.changes(), &job.row) {
            (1, _) => return Ok(()),
            // One that is gone already, with the order it belonged to, is no loss.
            (0, RowId::There(key)) if self.digest(job.table, key).map_err(of_row)?.is_none() => return Ok(()),
            (0, _) => "a trigger of the table kept the row as it is",
            _ => "more than one row has this key",
        };
        let refused = Refused {
            kind: Kind::Rule,
            says: says.into(),
        };
        Err((of_row(refused).0, false))
    }

    /// Adds the rows of `table` to `conflicts` in which something else is than when they were changed.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    fn compare(&self, table: &Table, changes: &TableChanges, conflicts: &mut Vec<Conflict>) -> Result<(), Refused> {
        for (row, change) in changes.rows() {
            let RowId::There(key) = row else { continue };
            let now = self.digest(table, key)?;
            let conflict = |cell| Conflict {
                table: table.name.clone(),
                row: row.clone(),
                cell,
                now,
                is_deletion: matches!(change, RowChange::Deleted(_)),
            };
            match change {
                RowChange::Added(_) => {}
                RowChange::Deleted(digest) => {
                    // One that is gone already is as it was to be.
                    if now.is_some_and(|now| now != *digest) {
                        conflicts.push(conflict(None));
                    }
                }
                RowChange::Cells(cells) => {
                    let columns: Vec<usize> = cells.keys().copied().collect();
                    let Some(values) = self.row(table, key, &columns)? else {
                        conflicts.push(conflict(None));
                        continue;
                    };
                    let there: Vec<_> = cells.iter().zip(values).collect();
                    // Someone else may have written the same.
                    if there.iter().all(|((_, change), now)| is_same(now, &change.now)) {
                        continue;
                    }
                    let before = conflicts.len();
                    for ((column, change), now) in there {
                        if !is_same(&now, &change.before) && !is_same(&now, &change.now) {
                            conflicts.push(conflict(Some((*column, now, change.now.clone()))));
                        }
                    }
                    if conflicts.len() == before && changes.seen(key).is_some_and(|seen| now != Some(seen)) {
                        conflicts.push(conflict(None));
                    }
                }
            }
        }
        Ok(())
    }

    /// All that is in `columns` of the row `key` of `table`. `None` if there is no such row.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn row(&self, table: &Table, key: &Key, columns: &[usize]) -> Result<Option<Vec<Value>>, Refused> {
        let names: Vec<String> = columns
            .iter()
            .filter_map(|at| table.columns.get(*at))
            .map(|column| quoted(&column.name))
            .collect();
        let sql = format!(
            "SELECT {} FROM main.{} WHERE {}",
            names.join(", "),
            quoted(&table.name),
            table.same_key()
        );
        Ok(self.connection.rows(&sql, &key.0)?.pop())
    }

    /// A number for all that is in each of the rows `keys` of `table`, which is another one once something in it has changed. `None`
    /// for a row that isn't there.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn digests(&self, table: &Table, keys: &[Key]) -> Result<Vec<Option<u64>>, Refused> {
        keys.iter().map(|key| self.digest(table, key)).collect()
    }

    /// [`digests`](Self::digests) of rows of which someone has `seen` these cells. One that is another by now has a number that it never
    /// has, so that it is asked about before it is written over.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn digests_as_seen(
        &self,
        table: &Table,
        rows: &[(Key, Option<Vec<Cell>>)],
    ) -> Result<Vec<Option<u64>>, Refused> {
        let digest = |(key, seen): &(Key, Option<Vec<Cell>>)| {
            Ok(self.whole_row(table, key)?.map(|row| {
                let is_as_seen = |seen: &Vec<Cell>| seen.iter().zip(&row).all(|(cell, value)| cell.is_of(value));
                let digest = digest_of(&row);
                if seen.as_ref().is_none_or(is_as_seen) {
                    digest
                } else {
                    !digest
                }
            }))
        };
        rows.iter().map(digest).collect()
    }

    /// # Errors
    ///
    /// As [`digests`](Self::digests).
    fn digest(&self, table: &Table, key: &Key) -> Result<Option<u64>, Refused> {
        Ok(self.whole_row(table, key)?.as_deref().map(digest_of))
    }

    /// All that is in the row `key` of `table`, even in the columns that aren't shown.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn whole_row(&self, table: &Table, key: &Key) -> Result<Option<Vec<Value>>, Refused> {
        let sql = format!("SELECT * FROM main.{} WHERE {}", quoted(&table.name), table.same_key());
        Ok(self.connection.rows(&sql, &key.0)?.pop())
    }

    /// Writes a copy of the whole database to `path`, where there is no file yet. Others can go on with the database meanwhile.
    ///
    /// # Errors
    ///
    /// When that fails. Nothing is left at `path` then.
    pub fn copy_to(&self, path: &Path) -> Result<(), Refused> {
        // Where this fails there is a file already, which is someone else's.
        let copy = Connection::make(path)?;
        let copied = self.connection.copy_to(&copy, WAIT_FOR_COPY);
        drop(copy);
        if copied.is_err() {
            std::fs::remove_file(path).ok();
        }
        copied
    }

    /// Makes the database what the copy at `copy` is, in one go.
    ///
    /// # Errors
    ///
    /// When that fails. Nothing has changed then.
    pub fn back_to(&self, copy: &Path) -> Result<(), Refused> {
        let writer = Self::to_write(self.path())?;
        let copy = Self::new(copy)?;
        copy.connection.copy_to(&writer.connection, WAIT_FOR_COPY)
    }
}

/// How long the copying waits for the lock of another program.
const WAIT_FOR_COPY: Duration = Duration::from_secs(5);

/// A row that is to be written.
struct Job<'a> {
    table: &'a Table,
    row: RowId,
    sql: String,
    /// What goes in the place of the question marks.
    values: Vec<Value>,
}

/// A number for all of `row`.
fn digest_of(row: &[Value]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for value in row {
        hash(value, &mut hasher);
    }
    hasher.finish()
}

/// Which of two rows is written first.
fn order(one: &RowId, two: &RowId) -> Ordering {
    let rank = |value: &Value| match value {
        Value::Null => 0,
        Value::Integer(_) => 1,
        Value::Real(_) => 2,
        Value::Text(_) => 3,
        Value::Blob(..) => 4,
    };
    let values = |one: &Value, two: &Value| match (one, two) {
        (Value::Integer(one), Value::Integer(two)) => one.cmp(two),
        (Value::Real(one), Value::Real(two)) => one.total_cmp(two),
        (Value::Text(one), Value::Text(two)) => one.cmp(two),
        (Value::Blob(one, _), Value::Blob(two, _)) => one.cmp(two),
        _ => rank(one).cmp(&rank(two)),
    };
    match (one, two) {
        (RowId::New(one), RowId::New(two)) => one.cmp(two),
        (RowId::New(_), RowId::There(_)) => Ordering::Greater,
        (RowId::There(_), RowId::New(_)) => Ordering::Less,
        (RowId::There(one), RowId::There(two)) => {
            let mut parts = one.0.iter().zip(&two.0).map(|(one, two)| values(one, two));
            parts.find(|order| order.is_ne()).unwrap_or(Ordering::Equal)
        }
    }
}

/// The statement that adds a row with `cells` to `table`, and what goes in the place of its question marks. `or` says what becomes of
/// one that breaks a rule.
fn insert(table: &Table, or: &str, cells: &BTreeMap<usize, Value>) -> (String, Vec<Value>) {
    let (mut names, mut values) = (Vec::new(), Vec::new());
    for (at, value) in cells {
        if let Some(column) = table.columns.get(*at) {
            names.push(quoted(&column.name));
            values.push(value.clone());
        }
    }
    let table = quoted(&table.name);
    if names.is_empty() {
        return (format!("INSERT{or} INTO main.{table} DEFAULT VALUES"), values);
    }
    let marks = vec!["?"; names.len()].join(", ");
    (
        format!("INSERT{or} INTO main.{table}({}) VALUES ({marks})", names.join(", ")),
        values,
    )
}

impl Table {
    /// The condition for the row with a key.
    fn same_key(&self) -> String {
        let same: Vec<String> = self.key_columns().iter().map(|key| format!("{key} = ?")).collect();
        same.join(" AND ")
    }

    /// The columns of its key, if its rows are told apart by columns that are shown.
    #[must_use]
    pub fn columns_of_key(&self) -> &[usize] {
        match &self.key {
            Told::Columns(columns) => columns,
            Told::Number(_) | Told::None => &[],
        }
    }
}
