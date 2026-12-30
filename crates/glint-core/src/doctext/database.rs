//! Databases of `SQLite`: their tables, and the first rows of one, for the preview. They are only read, and nothing is made
//! beside them ([`glint_win::sqlite`]).

use crate::data_lens::{ColumnKind, MAX_COLS, MAX_ROWS, TableColumn, TablePreview, cut};
use crate::sheet::SheetPreview;
use glint_model::format::format_size;
use glint_win::sqlite::{Database, SqliteError, Value};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::ops::ControlFlow;
use std::path::Path;
use std::time::{Duration, Instant};

/// The endings of files that may be one. Other programs have files with some of them too.
pub const DATABASES: &[&str] = &["db", "db3", "gpkg", "s3db", "sl3", "sqlite", "sqlite3"];
/// What every one of them begins with.
pub const BEGINS: &[u8; 16] = b"SQLite format 3\0";

/// So many tables are offered.
const MOST_TABLES: usize = 1000;
/// How long the names of the tables may take, and the rows of one, which can be a view of anything. With the counts that is
/// less than a worker has.
const FOR_NAMES: Duration = Duration::from_secs(8);
const FOR_ROWS: Duration = Duration::from_secs(12);
/// How long all of the tables may take to be counted, and one of them.
const FOR_COUNTS: Duration = Duration::from_secs(3);
const FOR_ONE_COUNT: Duration = Duration::from_secs(1);

/// What is in a cell.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum Cell {
    Text(String),
    /// So many bytes.
    Bytes(u64),
}

/// What was read of a database.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Opened {
    /// Its tables, each with how many rows it has, if that was counted in time.
    tables: Vec<(String, Option<u64>)>,
    /// The one whose rows these are.
    at: usize,
    /// The names of its columns, and whether there are only numbers in them.
    columns: Vec<(String, bool)>,
    all_columns: usize,
    rows: Vec<Vec<Cell>>,
    /// There are more rows than those.
    more: bool,
    /// Why there are none, if that table can't be read. The others may be read all the same.
    failed: Option<String>,
    /// A program has it open, and may have written what isn't seen here.
    is_used: bool,
    took: f64,
}

/// Reads the first rows of the table `at` of the database at `path`, or of its first one.
///
/// # Errors
///
/// When the file is no database.
pub(super) fn read(path: &Path, at: Option<usize>) -> Result<Opened, SqliteError> {
    let started = Instant::now();
    let database = Database::open(path)?;
    let mut tables = Vec::new();
    // Those that begin like this are its own.
    let names = r"SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\_%' ESCAPE '\'
        ORDER BY type, name COLLATE NOCASE";
    database.read(names, FOR_NAMES, |row| {
        if let Some(Value::Text(name)) = row.into_iter().next() {
            tables.push(name);
        }
        go_on(tables.len() < MOST_TABLES)
    })?;
    let mut opened = Opened {
        is_used: is_used(path),
        ..Opened::default()
    };
    let at = at.filter(|at| *at < tables.len()).unwrap_or_default();
    if let Some(table) = tables.get(at) {
        opened.at = at;
        opened.failed = opened.read_rows(&database, table).err().map(|error| error.to_string());
    }
    let until = Instant::now() + FOR_COUNTS;
    let count = |table: &String| {
        let left = until.saturating_duration_since(Instant::now()).min(FOR_ONE_COUNT);
        (!left.is_zero()).then(|| count_of(&database, table, left)).flatten()
    };
    // The one that is shown first, as its count is what matters most.
    let shown = tables.get(at).and_then(count);
    opened.tables = tables
        .iter()
        .enumerate()
        .map(|(nth, table)| (table.clone(), if nth == at { shown } else { count(table) }))
        .collect();
    opened.took = started.elapsed().as_secs_f64() * 1000.;
    Ok(opened)
}

fn go_on(does: bool) -> ControlFlow<()> {
    if does {
        ControlFlow::Continue(())
    } else {
        ControlFlow::Break(())
    }
}

/// `name` as a statement has it.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// How many rows `table` has, unless it takes longer than `within`.
fn count_of(database: &Database, table: &str, within: Duration) -> Option<u64> {
    let mut count = None;
    let sql = format!("SELECT count(*) FROM {}", quoted(table));
    let read = database.read(&sql, within, |row| {
        if let Some(Value::Integer(rows)) = row.first() {
            count = u64::try_from(*rows).ok();
        }
        ControlFlow::Break(())
    });
    read.ok().and(count)
}

/// Whether there is something beside the database that isn't in it yet.
fn is_used(path: &Path) -> bool {
    ["-wal", "-journal"].iter().any(|ending| {
        let mut beside = OsString::from(path);
        beside.push(ending);
        std::fs::metadata(beside).is_ok_and(|file| file.len() > 0)
    })
}

impl Opened {
    /// # Errors
    ///
    /// When the table can't be read.
    fn read_rows(&mut self, database: &Database, table: &str) -> Result<(), SqliteError> {
        let mut numbers: Vec<Option<bool>> = Vec::new();
        let sql = format!("SELECT * FROM {} LIMIT {}", quoted(table), MAX_ROWS + 1);
        let rows = &mut self.rows;
        let more = &mut self.more;
        let names = database.read(&sql, FOR_ROWS, |mut row| {
            if rows.len() == MAX_ROWS {
                *more = true;
                return ControlFlow::Break(());
            }
            row.truncate(MAX_COLS);
            numbers.resize(numbers.len().max(row.len()), None);
            for (number, value) in numbers.iter_mut().zip(&row) {
                let is_one = matches!(value, Value::Integer(_) | Value::Real(_));
                if *value != Value::Null {
                    *number = Some(number.unwrap_or(true) && is_one);
                }
            }
            rows.push(row.into_iter().map(cell).collect());
            ControlFlow::Continue(())
        })?;
        self.all_columns = names.len();
        let numbers = numbers.into_iter().chain(std::iter::repeat(None));
        self.columns = names
            .into_iter()
            .take(MAX_COLS)
            .zip(numbers.map(Option::unwrap_or_default))
            .collect();
        Ok(())
    }

    /// It as the preview shows it.
    pub(super) fn into_preview(self) -> SheetPreview {
        let counted = self.tables.get(self.at).and_then(|(_, rows)| *rows);
        let kind = |is_number| {
            if is_number {
                ColumnKind::Number
            } else {
                ColumnKind::Text
            }
        };
        let text = |cell| match cell {
            Cell::Text(text) => text,
            Cell::Bytes(count) => format!("BLOB, {}", format_size(count)),
        };
        let shown = self.rows.len() as u64;
        let table = TablePreview {
            format: "SQLite",
            columns: self
                .columns
                .into_iter()
                .map(|(name, is_number)| TableColumn {
                    name,
                    kind: kind(is_number),
                })
                .collect(),
            named: true,
            rows: self
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(text).collect())
                .collect(),
            // A row more than those shown is there for sure.
            total_rows: counted.unwrap_or_else(|| shown + u64::from(self.more)),
            total_columns: self.all_columns as u64,
            goes_on: counted.is_none() && self.more,
            read_as: None,
            elapsed_ms: self.took,
        };
        let (sheets, counts) = self.tables.into_iter().unzip();
        SheetPreview {
            table,
            sheets,
            sheet: self.at,
            counts,
            is_used: self.is_used,
            failed: self.failed,
        }
    }
}

fn cell(value: Value) -> Cell {
    match value {
        Value::Null => Cell::Text("NULL".into()),
        Value::Integer(number) => Cell::Text(number.to_string()),
        // As short as it is exact, and 2.0 isn't a whole number.
        Value::Real(number) => Cell::Text(format!("{number:?}")),
        Value::Text(text) => Cell::Text(cut(&text)),
        Value::Blob(_, count) => Cell::Bytes(count as u64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctext::worker::read_database;
    use crate::host::async_runtime::block_on;
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("glint-database-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// A database that `sql` makes.
        fn made(&self, name: &str, sql: &[&str]) -> PathBuf {
            let path = self.0.join(name);
            drop(glint_win::sqlite::testing::make(&path, sql));
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_worker_reads_the_tables_and_the_rows_of_one() {
        let folder = Folder::new("rows");
        let many = "INSERT INTO many WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1500) SELECT i FROM n";
        let path = folder.made(
            "a.db",
            &[
                "CREATE TABLE people(name TEXT, age INTEGER, share REAL, face BLOB)",
                "INSERT INTO people VALUES ('Zoë', 40, 2, x'0001'), (NULL, NULL, 0.5, NULL)",
                r#"CREATE TABLE "a ""b"" [c]"(x)"#,
                "CREATE TABLE many(n)",
                many,
                "CREATE VIEW wrong AS SELECT * FROM nowhere",
                "CREATE INDEX i ON many(n)",
            ],
        );
        let first = block_on(read_database(path.clone(), None, || true)).unwrap();
        assert_eq!(first.sheets, ["a \"b\" [c]", "many", "people", "wrong"]);
        assert_eq!(first.counts, [Some(0), Some(1500), Some(2), None]);
        assert_eq!(
            (first.sheet, first.table.rows.len(), first.table.columns.len()),
            (0, 0, 1)
        );
        let people = block_on(read_database(path.clone(), Some(2), || true)).unwrap().table;
        let kinds: Vec<_> = people.columns.iter().map(|one| (one.name.as_str(), one.kind)).collect();
        let (number, text) = (ColumnKind::Number, ColumnKind::Text);
        assert_eq!(
            kinds,
            [("name", text), ("age", number), ("share", number), ("face", text)]
        );
        let blob = format!("BLOB, {}", format_size(2));
        assert_eq!(people.rows[0], ["Zoë", "40", "2.0", blob.as_str()]);
        assert_eq!(people.rows[1], ["NULL", "NULL", "0.5", "NULL"]);
        let many = block_on(read_database(path.clone(), Some(1), || true)).unwrap().table;
        assert_eq!(
            (many.rows.len(), many.total_rows, many.goes_on),
            (MAX_ROWS, 1500, false)
        );
        // One that can't be read says why, and the others are still there.
        let wrong = block_on(read_database(path.clone(), Some(3), || true)).unwrap();
        assert!(
            wrong.failed.as_ref().is_some_and(|why| why.contains("nowhere")),
            "{wrong:?}"
        );
        assert_eq!((wrong.sheet, wrong.sheets.len()), (3, 4));
        assert!(wrong.table.rows.is_empty() && wrong.table.columns.is_empty());
        assert_eq!(first.failed, None);
        assert!(!is_used(&path));
        std::fs::write(folder.0.join("a.db-journal"), "x").unwrap();
        assert!(is_used(&path));
        std::fs::remove_file(folder.0.join("a.db-journal")).unwrap();
        std::fs::write(folder.0.join("a.db-wal"), "x").unwrap();
        assert!(block_on(read_database(path, None, || true)).unwrap().is_used);
    }

    #[test]
    fn the_first_table_that_cant_be_read_leaves_the_others() {
        let folder = Folder::new("first");
        let wrong = "CREATE VIEW a AS SELECT * FROM nowhere";
        let path = folder.made("a.db", &[wrong, "CREATE VIEW b AS SELECT 7 AS n"]);
        let first = read(&path, None).unwrap();
        assert!(first.failed.is_some());
        assert_eq!(first.tables, [("a".into(), None), ("b".into(), Some(1))]);
        assert_eq!(read(&path, Some(1)).unwrap().rows, [[Cell::Text("7".into())]]);
    }

    #[test]
    fn more_columns_than_are_shown_are_counted() {
        let folder = Folder::new("columns");
        let names: Vec<_> = (0..MAX_COLS + 5).map(|nth| format!("c{nth}")).collect();
        let make = format!("CREATE TABLE wide({})", names.join(","));
        let path = folder.made("a.db", &[&make, "INSERT INTO wide(c0) VALUES (1)"]);
        let table = read(&path, None).unwrap().into_preview().table;
        assert_eq!(
            (table.columns.len(), table.rows[0].len(), table.total_columns),
            (MAX_COLS, MAX_COLS, MAX_COLS as u64 + 5)
        );
    }

    #[test]
    fn what_is_no_database_isnt_read() {
        let folder = Folder::new("none");
        let path = folder.0.join("a.db");
        std::fs::write(
            &path,
            "just a text that is long enough to have a page of its own".repeat(100),
        )
        .unwrap();
        assert!(read(&path, None).is_err());
        // One in which there is nothing yet.
        let path = folder.made("empty.db", &["CREATE TABLE t(a)", "DROP TABLE t"]);
        assert_eq!(read(&path, None).unwrap().tables, []);
    }

    #[test]
    fn a_table_that_is_too_much_to_count_is_shown_without_its_count() {
        let folder = Folder::new("endless");
        let endless =
            "CREATE VIEW endless AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n";
        let path = folder.made("a.db", &[endless]);
        let table = read(&path, None).unwrap().into_preview().table;
        assert_eq!(
            (table.rows.len(), table.total_rows, table.goes_on),
            (MAX_ROWS, 1001, true)
        );
    }
}
