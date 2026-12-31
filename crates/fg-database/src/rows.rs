//! The rows of a table: which there are, and what is in them.

use crate::catalog::Key;
use crate::{Cell, Column, Condition, Open, Refused, Table, Value, cell, change, filter, quoted};
use glint_win::sqlite::Prepared;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::{ControlFlow, Range};

/// So many rows are on a page. The window can go through that many without a hitch, and the next are on the next page.
pub const PAGE: usize = 100_000;
/// So many are on a page of what has no keys, such as a view. They are read at once and kept.
pub const PAGE_WITHOUT_KEYS: usize = 10_000;

/// Which rows are asked for, and in which order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// The conditions they meet, all of them.
    pub conditions: Vec<Condition>,
    /// The column they are sorted by, and whether the largest comes first. Otherwise they come as the table has them.
    pub sort: Option<(usize, bool)>,
}

/// What tells the rows of a page from each other.
#[derive(Clone, Debug, PartialEq)]
pub enum Keys {
    /// Their numbers.
    Numbers(Vec<i64>),
    /// What they have in the columns of the primary key.
    Values(Vec<Vec<Value>>),
}

impl Keys {
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Numbers(numbers) => numbers.len(),
            Self::Values(values) => values.len(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The one at `at`.
    #[must_use]
    pub fn get(&self, at: usize) -> Option<change::Key> {
        (at < self.len()).then(|| change::Key(self.values(at)))
    }

    /// What is in the columns of the key at `at`.
    fn values(&self, at: usize) -> Vec<Value> {
        match self {
            Self::Numbers(numbers) => vec![Value::Integer(numbers[at])],
            Self::Values(values) => values[at].clone(),
        }
    }

    /// Those at the places `range`.
    #[must_use]
    pub fn part(&self, range: Range<usize>) -> Self {
        match self {
            Self::Numbers(numbers) => Self::Numbers(numbers.get(range).unwrap_or_default().to_vec()),
            Self::Values(values) => Self::Values(values.get(range).unwrap_or_default().to_vec()),
        }
    }
}

/// Rows of a table that something is done with.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    Keys(Keys),
    /// Those at these places among what is asked for, of a table without keys.
    Places {
        asked: Asked,
        places: Range<usize>,
    },
}

/// The rows on a page.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    /// Which they are. What is in them is read for those in view.
    Keys(Keys),
    /// What is in them, as nothing tells them from each other.
    Cells(Vec<Vec<Cell>>),
}

impl Page {
    /// How many rows are on it.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Keys(keys) => keys.len(),
            Self::Cells(rows) => rows.len(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Table {
    /// So many of its rows are on a page.
    #[must_use]
    pub fn page_size(&self) -> usize {
        if self.has_keys() { PAGE } else { PAGE_WITHOUT_KEYS }
    }

    /// Its columns as they are asked for, each with its type.
    fn asked_columns(&self) -> String {
        let columns: Vec<String> = self
            .columns
            .iter()
            .map(|column| cell::asked(&self.asked_column(column)))
            .collect();
        columns.join(", ")
    }

    /// `column` with its table before it. By itself, one that is gone would be a text of that name for `SQLite`.
    fn asked_column(&self, column: &Column) -> String {
        format!("{}.{}", quoted(&self.name), quoted(&column.name))
    }

    /// What its key is, in SQL.
    pub(crate) fn key_columns(&self) -> Vec<String> {
        match &self.key {
            Key::Number(name) => vec![(*name).to_owned()],
            Key::Columns(columns) => columns.iter().map(|at| quoted(&self.columns[*at].name)).collect(),
            Key::None => Vec::new(),
        }
    }
}

/// The rest of a statement that takes the rows of `table` that are asked for, `count` of them after the first `from`, and what goes in
/// the place of its question marks.
fn rest_of(table: &Table, asked: &Asked, from: usize, count: usize) -> (String, Vec<Value>) {
    let (clause, values) = filter::clause(&asked.conditions, &table.columns);
    let mut order: Vec<String> = Vec::new();
    if let Some((at, is_down)) = asked.sort
        && let Some(column) = table.columns.get(at)
    {
        order.push(format!(
            "{}{}",
            table.asked_column(column),
            if is_down { " DESC" } else { "" }
        ));
    }
    // Rows that are the same in that column always come in the same order, or one could be on two pages.
    order.extend(table.key_columns());
    let order = if order.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", order.join(", "))
    };
    (format!("{clause}{order} LIMIT {count} OFFSET {from}"), values)
}

/// What is in the cells of a row that is given as [`cell::asked`] has it, from the column `from`.
fn cells_of(row: Vec<Value>, from: usize) -> Vec<Cell> {
    let mut row = row.into_iter().skip(from);
    let mut cells = Vec::new();
    while let (Some(kind), Some(value)) = (row.next(), row.next()) {
        cells.push(Cell::of(&kind, value));
    }
    cells
}

impl Open {
    /// How many rows of `table` are asked for.
    ///
    /// # Errors
    ///
    /// When it can't be read, or a condition in SQL is none.
    pub fn count(&self, table: &Table, conditions: &[Condition]) -> Result<u64, Refused> {
        let (clause, values) = filter::clause(conditions, &table.columns);
        let sql = format!("SELECT count(*) FROM main.{}{clause}", quoted(&table.name));
        let rows = self.connection.rows(&sql, &values)?;
        Ok(match rows.concat().first() {
            Some(Value::Integer(count)) => u64::try_from(*count).unwrap_or_default(),
            _ => 0,
        })
    }

    /// The rows of `table` that are asked for on the page `page`, from 0.
    ///
    /// # Errors
    ///
    /// As [`count`](Self::count).
    pub fn page(&self, table: &Table, asked: &Asked, page: usize) -> Result<Page, Refused> {
        if table.columns.is_empty() {
            // A view of what is gone says so.
            self.connection
                .prepare(&format!("SELECT * FROM main.{}", quoted(&table.name)))?;
        }
        let keys = table.key_columns();
        let size = table.page_size();
        let (rest, values) = rest_of(table, asked, page.saturating_mul(size), size);
        let columns = if keys.is_empty() {
            table.asked_columns()
        } else {
            keys.join(", ")
        };
        let columns = if columns.is_empty() { "NULL".to_owned() } else { columns };
        let sql = format!("SELECT {columns} FROM main.{}{rest}", quoted(&table.name));
        let mut statement = self.connection.prepare(&sql)?;
        statement.bind(&values)?;
        match table.key {
            Key::Number(_) => {
                let mut numbers = Vec::new();
                while statement.step()? {
                    if let [Value::Integer(number)] = statement.row()[..] {
                        numbers.push(number);
                    }
                }
                Ok(Page::Keys(Keys::Numbers(numbers)))
            }
            Key::Columns(_) => {
                let mut found = Vec::new();
                while statement.step()? {
                    found.push(statement.row());
                }
                Ok(Page::Keys(Keys::Values(found)))
            }
            Key::None => {
                let mut rows = Vec::new();
                while statement.step()? {
                    rows.push(cells_of(statement.row(), 0));
                }
                Ok(Page::Cells(rows))
            }
        }
    }

    /// What is in the rows of `table` with these `keys`. One that is gone is `None`.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn cells(&self, table: &Table, keys: &Keys) -> Result<Vec<Option<Vec<Cell>>>, Refused> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let columns = table.key_columns();
        let mut sql = format!(
            "SELECT {}, {} FROM main.{} WHERE ",
            columns.join(", "),
            table.asked_columns(),
            quoted(&table.name)
        );
        match keys {
            Keys::Numbers(numbers) => {
                // Writing into a text can't fail.
                let _ = write!(sql, "{} IN ({})", columns[0], marks(numbers.len()));
                let values: Vec<Value> = numbers.iter().map(|number| Value::Integer(*number)).collect();
                let mut found = HashMap::new();
                for row in self.connection.rows(&sql, &values)? {
                    if let Some(Value::Integer(number)) = row.first() {
                        found.insert(*number, cells_of(row, 1));
                    }
                }
                Ok(numbers.iter().map(|number| found.remove(number)).collect())
            }
            Keys::Values(rows) => {
                let same: Vec<String> = columns.iter().map(|column| format!("{column} = ?")).collect();
                sql.push_str(&same.join(" AND "));
                let mut statement = self.connection.prepare(&sql)?;
                let mut cells = Vec::with_capacity(rows.len());
                for key in rows {
                    statement.bind(key)?;
                    cells.push(statement.step()?.then(|| cells_of(statement.row(), columns.len())));
                }
                Ok(cells)
            }
        }
    }

    /// Goes through the rows of `table` that `which` says, with all that is in the columns `columns`, and gives each to `take`
    /// until that breaks off. A row that is gone is left out.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    pub fn whole(
        &self,
        table: &Table,
        which: &Which,
        columns: &[usize],
        mut take: impl FnMut(&Prepared<'_>) -> ControlFlow<()>,
    ) -> Result<(), Refused> {
        let columns: Vec<String> = columns
            .iter()
            .filter_map(|at| table.columns.get(*at))
            .map(|column| table.asked_column(column))
            .collect();
        if columns.is_empty() {
            return Ok(());
        }
        let from = format!("SELECT {} FROM main.{}", columns.join(", "), quoted(&table.name));
        match which {
            Which::Keys(keys) => {
                let same: Vec<String> = table.key_columns().iter().map(|key| format!("{key} = ?")).collect();
                if same.is_empty() {
                    return Ok(());
                }
                let mut statement = self
                    .connection
                    .prepare(&format!("{from} WHERE {}", same.join(" AND ")))?;
                for at in 0..keys.len() {
                    statement.bind(&keys.values(at))?;
                    if statement.step()? && take(&statement).is_break() {
                        break;
                    }
                }
            }
            Which::Places { asked, places } => {
                let (rest, values) = rest_of(table, asked, places.start, places.len());
                let mut statement = self.connection.prepare(&format!("{from}{rest}"))?;
                statement.bind(&values)?;
                while statement.step()? {
                    if take(&statement).is_break() {
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

/// So many question marks.
fn marks(count: usize) -> String {
    vec!["?"; count].join(", ")
}
