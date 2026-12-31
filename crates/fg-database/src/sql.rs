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
    /// How many were besides, by triggers and foreign keys.
    pub besides: usize,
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
    /// There is nothing but the beginning or the end of a transaction, which all of it is anyway.
    Transaction(Range<usize>),
    /// The setting for foreign keys is in the middle there, where it would do nothing, as all of it is one transaction.
    Links(Range<usize>),
    /// There is a place for a value there, such as `?` or `:name`, which nothing is given for.
    Place(Range<usize>),
    /// No copy could be made first.
    NoCopy(Refused),
}

impl From<Refused> for NotRun {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// What there is to run.
#[derive(Default)]
struct Plan {
    /// Whether foreign keys are to be looked after, if that is set before all else.
    first: Option<bool>,
    /// The statements, each with what it does. Those that begin or end a transaction aren't among them, as all of it is one.
    all: Vec<(Range<usize>, Verb)>,
    /// So many of them, at the beginning, are settings, which are set before the transaction.
    settings: usize,
    /// Whether foreign keys are to be looked after once it is done.
    last: Option<bool>,
}

/// Whether it is set before the transaction, where it comes first.
const fn is_setting(verb: Verb) -> bool {
    matches!(verb, Verb::Setting | Verb::Journal)
}

/// # Errors
///
/// When something in `sql` has no meaning in one transaction.
fn plan(sql: &str) -> Result<Plan, NotRun> {
    let mut plan = Plan::default();
    let (mut last, mut transaction) = (None, None);
    for at in statements(sql) {
        match verb_of(sql.get(at.clone()).unwrap_or_default()).0 {
            Verb::Transaction => transaction = Some(at),
            Verb::Rollback => return Err(NotRun::Rollback(at)),
            Verb::Links(is_on) if plan.all.iter().all(|(_, verb)| is_setting(*verb)) => plan.first = Some(is_on),
            Verb::Links(is_on) => last = Some((at, is_on)),
            verb => {
                if let Some((at, _)) = last {
                    return Err(NotRun::Links(at));
                }
                plan.all.push((at, verb));
            }
        }
    }
    if let Some(at) = transaction.filter(|_| plan.all.is_empty() && plan.first.is_none()) {
        return Err(NotRun::Transaction(at));
    }
    let settings = plan.all.iter();
    plan.settings = settings.take_while(|(_, verb)| is_setting(*verb)).count();
    plan.last = last.map(|(_, is_on)| is_on);
    Ok(plan)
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
        for (at, verb) in plan(sql)?.all {
            match verb {
                Verb::Alone | Verb::Journal => return Ok(true),
                // Some of these are set as soon as they are made ready.
                Verb::Setting => continue,
                _ => {}
            }
            let text = sql.get(at.clone()).unwrap_or_default();
            let prepared = self.connection.prepare(text);
            let statement = prepared.map_err(|refused| NotRun::Statement { at, refused })?;
            if verb != Verb::Explain && !statement.is_read_only() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Runs `sql`: all its statements, or none if one of them fails or it is stopped. Where it may write, the database is copied to
    /// `copy` first.
    ///
    /// # Errors
    ///
    /// Why nothing was done.
    pub fn run(&self, sql: &str, copy: Option<&Path>) -> Result<Outcome, NotRun> {
        let plan = plan(sql)?;
        let writes = self.may_write(sql)?;
        if let Some(copy) = copy.filter(|_| writes) {
            self.copy_to(copy).map_err(|refused| match refused.kind {
                Kind::Stopped => NotRun::Refused(refused),
                _ => NotRun::NoCopy(refused),
            })?;
        }
        let had_links = self.has_links()?;
        if let Some(is_on) = plan.first {
            self.set_links(is_on)?;
        }
        let mut outcome = Outcome::default();
        let (settings, rest) = plan.all.split_at(plan.settings);
        let ran = if writes {
            self.set_writable(true)?;
            // `VACUUM` and some settings can't be run in a transaction, and are one by themselves.
            let is_alone = matches!(plan.all.as_slice(), [(_, Verb::Alone)]);
            let ran = self.run_all(sql, settings, &mut outcome).and_then(|()| {
                if is_alone || rest.is_empty() {
                    self.run_all(sql, rest, &mut outcome)
                } else {
                    self.in_one(|| self.run_all(sql, rest, &mut outcome))
                }
            });
            // What was done is done, whatever comes of this. The next one that writes sets it again.
            self.set_writable(false).ok();
            ran
        } else {
            self.run_all(sql, &plan.all, &mut outcome)
        };
        // A `SAVEPOINT` that nothing has ended would keep others out for as long as the window is open.
        if self.connection.is_in_transaction() {
            self.connection.run("ROLLBACK", &[]).ok();
        }
        // It stays only where a script ends with it, or has nothing else in it. Many switch them off first and end there.
        let wanted = match plan.first {
            Some(first) if plan.all.is_empty() => Some(plan.last.unwrap_or(first)),
            _ => plan.last,
        };
        let state = if ran.is_ok() {
            wanted.unwrap_or(had_links)
        } else {
            had_links
        };
        self.set_links(state).ok();
        ran.map(|()| outcome)
    }

    /// Whether foreign keys are looked after.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn has_links(&self) -> Result<bool, Refused> {
        let rows = self.connection.rows("PRAGMA foreign_keys", &[])?;
        Ok(rows == [[Value::Integer(1)]])
    }

    /// # Errors
    ///
    /// When that can't be set.
    fn set_links(&self, is_on: bool) -> Result<(), Refused> {
        let state = if is_on { "ON" } else { "OFF" };
        self.connection.run(&format!("PRAGMA foreign_keys = {state}"), &[])
    }

    /// Does `work` in a transaction, which is taken back if it fails or is stopped.
    ///
    /// # Errors
    ///
    /// Those of `work`, and when the transaction can't be begun or ended.
    fn in_one<R>(&self, work: impl FnOnce() -> Result<R, NotRun>) -> Result<R, NotRun> {
        self.begin()?;
        let done = work().and_then(|done| {
            self.go_on()?;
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

    /// Runs the statements `all` of `sql`, one after the other, and adds what comes of them to `outcome`.
    ///
    /// # Errors
    ///
    /// Why the first one of them that fails does.
    fn run_all(&self, sql: &str, all: &[(Range<usize>, Verb)], outcome: &mut Outcome) -> Result<(), NotRun> {
        for (at, verb) in all {
            let failed = |refused| NotRun::Statement {
                at: at.clone(),
                refused,
            };
            self.go_on()?;
            let before = self.connection.all_changes();
            let mut statement = self
                .connection
                .prepare(sql.get(at.clone()).unwrap_or_default())
                .map_err(failed)?;
            if statement.places() > 0 {
                return Err(NotRun::Place(at.clone()));
            }
            let columns = statement.columns();
            let is_read_only = statement.is_read_only() || matches!(verb, Verb::Explain | Verb::Setting);
            if columns.is_empty() {
                while statement.step().map_err(failed)? {}
            } else {
                outcome.result = Some(rows_of(&mut statement, columns, is_read_only).map_err(failed)?);
            }
            drop(statement);
            if !is_read_only {
                // What the statement itself has changed, without what a trigger or a foreign key has. It keeps its last number if it
                // changed none. Of a table that is deleted there are only the numbers together.
                let all = self.connection.all_changes() - before;
                let changed = if all == 0 || *verb == Verb::Drop {
                    all
                } else {
                    self.connection.changes()
                };
                outcome.changed = Some(outcome.changed.unwrap_or(0) + changed);
                outcome.besides += all.saturating_sub(changed);
            }
        }
        Ok(())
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
