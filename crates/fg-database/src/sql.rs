//! SQL that someone has written themselves: run as a whole or not at all, and read as far as it can be shown.

use crate::catalog::Key;
use crate::script::{Verb, statements, verb_of};
use crate::text::{tabbed, text_of};
use crate::{Cell, Column, Kind, Open, Refused, Table, TableKind, Value};
use glint_win::sqlite::{Access, Prepared};
use std::ops::Range;
use std::path::Path;

/// So many rows of a result are kept, and so many bytes in them.
pub const MOST_ROWS: usize = 100_000;
const MOST_BYTES: usize = 256 << 20;

/// What a statement gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    /// The names of its columns.
    pub columns: Vec<String>,
    /// The types they are declared with in their tables. One that is worked out has none.
    pub declared: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    /// There are more, which aren't kept.
    pub is_cut: bool,
}

impl Rows {
    /// The table that shows them, which can't be changed.
    #[must_use]
    pub fn table(&self) -> Table {
        let columns = self.columns.iter().zip(&self.declared).map(|(name, declared)| Column {
            name: name.clone(),
            declared: declared.clone(),
            is_required: false,
            default: None,
            key: None,
            is_generated: false,
        });
        Table {
            name: String::new(),
            kind: TableKind::View,
            columns: columns.collect(),
            all_columns: self.columns.len(),
            key: Key::None,
        }
    }

    /// What the cells of that table show.
    #[must_use]
    pub fn cells(&self) -> Vec<Vec<Cell>> {
        let cell = |value: &Value| match value {
            // Only how many bytes there are is shown.
            Value::Blob(_, length) => Cell::of(&Value::Null, Value::Blob(Vec::new(), *length)),
            value => Cell::of(&Value::Null, value.clone()),
        };
        self.rows.iter().map(|row| row.iter().map(cell).collect()).collect()
    }

    /// The text of `columns` of the rows at `places`, for a spreadsheet, with the names of the columns first if it is to have them.
    #[must_use]
    pub fn text(&self, places: Range<usize>, columns: &[usize], has_names: bool) -> String {
        let mut text = String::new();
        if has_names {
            tabbed(
                &mut text,
                columns
                    .iter()
                    .filter_map(|at| self.columns.get(*at))
                    .map(String::as_str),
            );
        }
        for row in self.rows.get(places).unwrap_or_default() {
            let cells: Vec<String> = columns.iter().filter_map(|at| row.get(*at)).map(text_of).collect();
            tabbed(&mut text, cells.iter().map(String::as_str));
        }
        text
    }
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// What the last statement gave that gives anything.
    pub result: Option<Rows>,
    /// How many rows were changed, added or deleted, if it may have written.
    pub changed: Option<usize>,
}

/// Why nothing was done.
#[derive(Clone, Debug, PartialEq)]
pub enum NotRun {
    /// It isn't about a statement.
    Refused(Refused),
    /// The statement there couldn't be run.
    Statement { at: Range<usize>, refused: Refused },
    /// There is a `ROLLBACK` there, which would take back what isn't its own.
    Rollback(Range<usize>),
    /// No copy could be made first.
    NoCopy(Refused),
}

impl From<Refused> for NotRun {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// The statements of `sql` that are run, each with what it does. Those that begin or end a transaction aren't, as all of it is one.
///
/// # Errors
///
/// When one would take back more than its own.
fn to_run(sql: &str) -> Result<Vec<(Range<usize>, Verb)>, NotRun> {
    let mut all = Vec::new();
    for at in statements(sql) {
        match verb_of(sql.get(at.clone()).unwrap_or_default()).0 {
            Verb::Transaction => {}
            Verb::Rollback => return Err(NotRun::Rollback(at)),
            verb => all.push((at, verb)),
        }
    }
    Ok(all)
}

impl Open {
    /// Opens the database at `path` for what someone writes themselves. Nothing but this database can be reached with it, and it is
    /// only written to by [`run`](Self::run).
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new).
    pub fn for_sql(path: &Path) -> Result<Self, Refused> {
        let open = match Self::as_it_is(path, Access::Write) {
            Err(refused) if matches!(refused.kind, Kind::CannotOpen | Kind::ReadOnly) => Self::new(path)?,
            opened => opened?,
        };
        open.connection.run("PRAGMA foreign_keys = ON", &[])?;
        open.connection.stay_within(true)?;
        Ok(open)
    }

    /// Whether `sql` may write something.
    ///
    /// # Errors
    ///
    /// When one of its statements is none, or can't be run here.
    pub fn may_write(&self, sql: &str) -> Result<bool, NotRun> {
        for (at, verb) in to_run(sql)? {
            let text = sql.get(at.clone()).unwrap_or_default();
            let prepared = self.connection.prepare(text);
            let statement = prepared.map_err(|refused| NotRun::Statement { at, refused })?;
            // Some settings are written to the database, which `SQLite` doesn't always tell.
            if !statement.is_read_only() || (verb == Verb::Alone && text.contains('=')) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Runs `sql`: all its statements, or none if one of them fails. Where it may write, the database is copied to `copy` first.
    ///
    /// # Errors
    ///
    /// Why nothing was done.
    pub fn run(&self, sql: &str, copy: Option<&Path>) -> Result<Outcome, NotRun> {
        let all = to_run(sql)?;
        if !self.may_write(sql)? {
            return self.run_all(sql, &all);
        }
        if let Some(copy) = copy {
            self.copy_to(copy).map_err(NotRun::NoCopy)?;
        }
        self.set_writable(true)?;
        // `VACUUM` and some settings can't be run in a transaction, and are one by themselves.
        let is_alone = matches!(all.as_slice(), [(_, Verb::Alone)]);
        let ran = if is_alone {
            self.run_all(sql, &all)
        } else {
            self.in_one(|| self.run_all(sql, &all))
        };
        let closed = self.set_writable(false);
        let ran = ran?;
        closed?;
        Ok(ran)
    }

    /// Does `work` in a transaction, which is taken back if it fails.
    ///
    /// # Errors
    ///
    /// Those of `work`, and when the transaction can't be begun or ended.
    fn in_one<R>(&self, work: impl FnOnce() -> Result<R, NotRun>) -> Result<R, NotRun> {
        self.connection.run("BEGIN IMMEDIATE", &[])?;
        let done = work().and_then(|done| {
            self.connection.run("COMMIT", &[])?;
            Ok(done)
        });
        if done.is_err() {
            // Where the failure has ended the transaction already there is nothing to take back.
            self.connection.run("ROLLBACK", &[]).ok();
        }
        done
    }

    /// Lets this connection write, or not any more.
    ///
    /// # Errors
    ///
    /// When that can't be set.
    fn set_writable(&self, is_writable: bool) -> Result<(), Refused> {
        // What is written there can't do this itself.
        self.connection.stay_within(false)?;
        let state = if is_writable { "OFF" } else { "ON" };
        let set = self.connection.run(&format!("PRAGMA query_only = {state}"), &[]);
        self.connection.stay_within(true)?;
        set
    }

    /// Runs the statements `all` of `sql`, one after the other.
    ///
    /// # Errors
    ///
    /// Why the first one of them that fails does.
    fn run_all(&self, sql: &str, all: &[(Range<usize>, Verb)]) -> Result<Outcome, NotRun> {
        let mut outcome = Outcome::default();
        for (at, _) in all {
            let failed = |refused| NotRun::Statement {
                at: at.clone(),
                refused,
            };
            let before = self.connection.all_changes();
            let mut statement = self
                .connection
                .prepare(sql.get(at.clone()).unwrap_or_default())
                .map_err(failed)?;
            let columns = statement.columns();
            let is_read_only = statement.is_read_only();
            if columns.is_empty() {
                while statement.step().map_err(failed)? {}
            } else {
                outcome.result = Some(rows_of(&mut statement, columns, is_read_only).map_err(failed)?);
            }
            drop(statement);
            if !is_read_only {
                // What the statement itself has changed, without what a trigger has. It keeps its last number if it changed none.
                let has_changed = self.connection.all_changes() != before;
                let changed = if has_changed { self.connection.changes() } else { 0 };
                outcome.changed = Some(outcome.changed.unwrap_or(0) + changed);
            }
        }
        Ok(outcome)
    }
}

/// What `statement` gives, as far as it is kept. One that writes is run to its end all the same.
///
/// # Errors
///
/// When it fails.
fn rows_of(statement: &mut Prepared<'_>, columns: Vec<String>, is_read_only: bool) -> Result<Rows, Refused> {
    let mut result = Rows {
        columns,
        declared: statement.declared(),
        ..Rows::default()
    };
    let mut bytes = 0_usize;
    while statement.step()? {
        if result.rows.len() >= MOST_ROWS || bytes >= MOST_BYTES {
            result.is_cut = true;
            if is_read_only {
                break;
            }
            continue;
        }
        let row = statement.row();
        bytes += row.iter().map(size_of_value).sum::<usize>();
        result.rows.push(row);
    }
    Ok(result)
}

fn size_of_value(value: &Value) -> usize {
    size_of::<Value>()
        + match value {
            Value::Text(text) => text.len(),
            Value::Blob(bytes, _) => bytes.len(),
            Value::Null | Value::Integer(_) | Value::Real(_) => 0,
        }
}
