//! What was changed is written: all of it in one transaction, or nothing.

use crate::catalog::Key as Told;
use crate::change::{Changes, Key, RowChange, RowId, TableChanges, hash, is_same};
use crate::{Kind, Open, Refused, Table, Value, quoted};
use glint_win::sqlite::{Access, Connection};
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// So many rows that someone else has changed are told. More can't be looked at one by one.
const MOST_CONFLICTS: usize = 200;

/// A cell or a row that another program has changed since.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub table: String,
    pub row: RowId,
    /// The column, and what is in it now and what it was to get. `None` when the row was to be deleted, or was deleted by the other
    /// program.
    pub cell: Option<(usize, Value, Value)>,
    /// Whether the row isn't there any more.
    pub is_gone: bool,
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
    /// What others have changed is written over.
    pub is_over_others: bool,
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
        let written = writer.write_all(changes, tables, how.is_over_others);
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
    fn write_all(&self, changes: &Changes, tables: &[Table], is_over_others: bool) -> Result<(), NotWritten> {
        let now = self.catalog()?;
        let mut all = Vec::new();
        for (name, changes) in changes.tables() {
            let table = tables.iter().find(|table| table.name == name);
            match table.filter(|table| now.table(name) == Some(table)) {
                Some(table) if table.has_keys() => all.push((table, changes)),
                _ => return Err(NotWritten::Structure(name.to_owned())),
            }
        }
        if !is_over_others {
            let mut conflicts = Vec::new();
            for (table, changes) in &all {
                self.compare(table, changes, &mut conflicts)?;
            }
            if !conflicts.is_empty() {
                return Err(NotWritten::Conflicts(conflicts));
            }
        }
        // What is deleted first makes room for what mustn't be there twice.
        for (table, changes) in &all {
            for (row, change) in changes.rows() {
                if let (RowId::There(key), RowChange::Deleted(_)) = (row, change) {
                    let sql = format!("DELETE FROM main.{} WHERE {}", quoted(&table.name), table.same_key());
                    self.write_row(table, row, &sql, &key.0, false)?;
                }
            }
        }
        for (table, changes) in &all {
            for (row, change) in changes.rows() {
                if let (RowId::There(key), RowChange::Cells(cells)) = (row, change) {
                    let sets: Vec<String> = cells
                        .keys()
                        .filter_map(|at| table.columns.get(*at))
                        .map(|column| format!("{} = ?", quoted(&column.name)))
                        .collect();
                    let sql = format!(
                        "UPDATE main.{} SET {} WHERE {}",
                        quoted(&table.name),
                        sets.join(", "),
                        table.same_key()
                    );
                    let values: Vec<Value> = cells
                        .values()
                        .map(|change| &change.now)
                        .chain(&key.0)
                        .cloned()
                        .collect();
                    // A row that someone else has deleted can't be written over.
                    self.write_row(table, row, &sql, &values, !is_over_others)?;
                }
            }
        }
        for (table, changes) in &all {
            for row in changes.added() {
                if let Some(RowChange::Added(cells)) = changes.of(&row) {
                    let (sql, values) = insert(table, cells);
                    self.write_row(table, &row, &sql, &values, true)?;
                }
            }
        }
        Ok(())
    }

    /// Runs `sql`, which writes `row` of `table`.
    ///
    /// # Errors
    ///
    /// When the database doesn't take it, or wrote no row although there `has_to_be` one.
    fn write_row(
        &self,
        table: &Table,
        row: &RowId,
        sql: &str,
        values: &[Value],
        has_to_be: bool,
    ) -> Result<(), NotWritten> {
        let of_row = |refused: Refused| match refused.kind {
            // These say nothing of the row.
            Kind::Full | Kind::Damaged | Kind::Locked | Kind::ReadOnly | Kind::Stopped => NotWritten::Refused(refused),
            _ => NotWritten::Row {
                table: table.name.clone(),
                row: row.clone(),
                refused,
            },
        };
        self.connection.run(sql, values).map_err(of_row)?;
        if has_to_be && self.connection.changes() == 0 && table.kind == crate::TableKind::Table {
            return Err(of_row(Refused {
                kind: Kind::Rule,
                says: "a trigger of the table kept the row as it is".into(),
            }));
        }
        Ok(())
    }

    /// Adds the rows of `table` to `conflicts` in which something else is than when they were changed.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    fn compare(&self, table: &Table, changes: &TableChanges, conflicts: &mut Vec<Conflict>) -> Result<(), Refused> {
        for (row, change) in changes.rows() {
            if conflicts.len() >= MOST_CONFLICTS {
                return Ok(());
            }
            let RowId::There(key) = row else { continue };
            let conflict = |cell, is_gone| Conflict {
                table: table.name.clone(),
                row: row.clone(),
                cell,
                is_gone,
            };
            match change {
                RowChange::Added(_) => {}
                RowChange::Deleted(digest) => {
                    // One that is gone already is as it was to be.
                    if self.digest(table, key)?.is_some_and(|now| now != *digest) {
                        conflicts.push(conflict(None, false));
                    }
                }
                RowChange::Cells(cells) => {
                    let columns: Vec<usize> = cells.keys().copied().collect();
                    match self.row(table, key, &columns)? {
                        None => conflicts.push(conflict(None, true)),
                        Some(now) => {
                            for ((column, change), now) in cells.iter().zip(now) {
                                // Someone else may have written the same.
                                if !is_same(&now, &change.before) && !is_same(&now, &change.now) {
                                    conflicts.push(conflict(Some((*column, now, change.now.clone())), false));
                                }
                            }
                        }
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

    /// # Errors
    ///
    /// As [`digests`](Self::digests).
    fn digest(&self, table: &Table, key: &Key) -> Result<Option<u64>, Refused> {
        let columns: Vec<usize> = (0..table.columns.len()).collect();
        Ok(self.row(table, key, &columns)?.map(|row| {
            let mut hasher = DefaultHasher::new();
            for value in &row {
                hash(value, &mut hasher);
            }
            hasher.finish()
        }))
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

/// The statement that adds a row with `cells` to `table`, and what goes in the place of its question marks.
fn insert(table: &Table, cells: &BTreeMap<usize, Value>) -> (String, Vec<Value>) {
    let (mut names, mut values) = (Vec::new(), Vec::new());
    for (at, value) in cells {
        if let Some(column) = table.columns.get(*at) {
            names.push(quoted(&column.name));
            values.push(value.clone());
        }
    }
    let table = quoted(&table.name);
    if names.is_empty() {
        return (format!("INSERT INTO main.{table} DEFAULT VALUES"), values);
    }
    let marks = vec!["?"; names.len()].join(", ");
    (
        format!("INSERT INTO main.{table}({}) VALUES ({marks})", names.join(", ")),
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
