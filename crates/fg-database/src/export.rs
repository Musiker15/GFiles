//! Rows written to a file: as CSV for a spreadsheet, as JSON for programs, and as SQL that makes them anew.

use crate::script::unique;
use crate::text::text_of;
use crate::{Asked, Kind, Open, Refused, Rows, Table, TableKind, Value, Which, quoted};
use glint_model::delimited::{Delimiter, push_record};
use serde_json::json;
use std::collections::HashSet;
use std::io::{self, Write};
use std::ops::ControlFlow;

/// How rows are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
    Json,
    Sql,
}

impl Format {
    /// Each of them, as they are offered.
    pub const ALL: [Self; 3] = [Self::Csv, Self::Json, Self::Sql];

    /// What the name of its file ends with.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Json => "json",
            Self::Sql => "sql",
        }
    }
}

/// Why nothing was written.
#[derive(Debug)]
pub enum NotExported {
    Refused(Refused),
    /// The file can't be written.
    File(io::Error),
    /// The table has more columns than GFiles reads.
    TooWide,
}

impl From<Refused> for NotExported {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

impl From<io::Error> for NotExported {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}

/// A file that rows are being written to.
struct Lines<'a> {
    out: &'a mut dyn Write,
    format: Format,
    /// What comes before each value: its name in JSON, and in SQL all that is before the row.
    names: Vec<String>,
    insert: String,
    line: String,
    count: usize,
}

impl<'a> Lines<'a> {
    /// # Errors
    ///
    /// When it can't be written.
    fn new(out: &'a mut dyn Write, format: Format, table: &str, columns: &[String]) -> io::Result<Self> {
        let mut names = Vec::new();
        let mut insert = String::new();
        match format {
            Format::Csv => {
                // Excel takes a file without this mark for a text in the encoding of the PC's region.
                let mut line = "\u{feff}".to_owned();
                push_record(&mut line, columns.iter().map(String::as_str), Delimiter::Comma);
                write!(out, "{line}\r\n")?;
            }
            Format::Json => {
                // Two columns of a result can have the same name, of which a program would only see one.
                let mut taken = HashSet::new();
                let mut unique = |name: &String| json!(unique(name, &mut taken)).to_string();
                names = columns.iter().map(&mut unique).collect();
                write!(out, "[")?;
            }
            Format::Sql => {
                let columns: Vec<_> = columns.iter().map(|name| quoted(name)).collect();
                insert = format!("INSERT INTO {}({}) VALUES (", quoted(table), columns.join(", "));
            }
        }
        Ok(Self {
            out,
            format,
            names,
            insert,
            line: String::new(),
            count: 0,
        })
    }

    /// # Errors
    ///
    /// When it can't be written.
    fn row(&mut self, row: &[Value]) -> io::Result<()> {
        self.line.clear();
        match self.format {
            Format::Csv => {
                let cells: Vec<_> = row.iter().map(text_of).collect();
                push_record(&mut self.line, cells.iter().map(String::as_str), Delimiter::Comma);
                self.line.push_str("\r\n");
            }
            Format::Json => {
                self.line.push_str(if self.count == 0 { "\n  {" } else { ",\n  {" });
                for (at, (name, value)) in self.names.iter().zip(row).enumerate() {
                    if at > 0 {
                        self.line.push_str(", ");
                    }
                    self.line.push_str(name);
                    self.line.push_str(": ");
                    self.line.push_str(&in_json(value));
                }
                self.line.push('}');
            }
            Format::Sql => {
                self.line.push_str(&self.insert);
                for (at, value) in row.iter().enumerate() {
                    if at > 0 {
                        self.line.push_str(", ");
                    }
                    self.line.push_str(&in_sql(value));
                }
                self.line.push_str(");\n");
            }
        }
        self.count += 1;
        self.out.write_all(self.line.as_bytes())
    }

    /// Ends the rows, and says how many there were.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn end(self) -> io::Result<usize> {
        if self.format == Format::Json {
            let end = if self.count == 0 { "]\n" } else { "\n]\n" };
            self.out.write_all(end.as_bytes())?;
        }
        Ok(self.count)
    }
}

fn in_json(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Integer(number) => number.to_string(),
        // One without an end has no way to be written there, and becomes null.
        Value::Real(number) => json!(number).to_string(),
        value => json!(text_of(value)).to_string(),
    }
}

/// `value` as SQL that gives exactly this value again.
fn in_sql(value: &Value) -> String {
    match value {
        Value::Null => "NULL".into(),
        Value::Real(number) if number.is_infinite() => if *number > 0.0 { "9e999" } else { "-9e999" }.into(),
        Value::Real(number) => format!("{number:?}"),
        // SQL would end there.
        Value::Text(text) if text.contains('\0') => {
            let bytes = Value::Blob(text.as_bytes().to_vec(), text.len());
            format!("CAST({} AS TEXT)", text_of(&bytes))
        }
        Value::Text(text) => format!("'{}'", text.replace('\'', "''")),
        value => text_of(value),
    }
}

/// The SQL for a table called `name` with columns of these names and types, and no rules.
fn plain<'a>(name: &str, columns: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let columns = columns.map(|(name, declared)| format!("{} {declared}", quoted(name)).trim_end().to_owned());
    format!(
        "CREATE TABLE {} ({})",
        quoted(name),
        columns.collect::<Vec<_>>().join(", ")
    )
}

/// `sql` with what ends it. It may have a comment last, which goes to the end of its line.
fn ended(sql: &str) -> String {
    let line = if sql.contains("--") { "\n" } else { "" };
    format!("{sql}{line};\n")
}

/// What SQL for rows begins with. They may point to others that aren't there, or not yet.
const BEGIN: &str = "PRAGMA foreign_keys = OFF;\nBEGIN TRANSACTION;\n";
const COMMIT: &str = "COMMIT;\n";

impl Open {
    /// Writes the rows of `table` that are `asked` for to `out`, and says how many there were. As SQL it is the table too, and all of it
    /// with its indexes and triggers.
    ///
    /// # Errors
    ///
    /// When they can't be read or written, or it was stopped.
    pub fn export(
        &self,
        table: &Table,
        asked: &Asked,
        format: Format,
        out: &mut dyn Write,
    ) -> Result<usize, NotExported> {
        if table.columns.len() < table.all_columns {
            return Err(NotExported::TooWide);
        }
        let is_table = table.kind == TableKind::Table;
        // What is worked out works itself out again.
        let is_wanted = |at: &usize| format != Format::Sql || !is_table || !table.columns[*at].is_generated;
        let columns: Vec<usize> = (0..table.columns.len()).filter(is_wanted).collect();
        let names: Vec<String> = columns.iter().map(|at| table.columns[*at].name.clone()).collect();
        let mut after = Vec::new();
        if format == Format::Sql {
            out.write_all(BEGIN.as_bytes())?;
            let made = if is_table {
                let made = self.structure(&table.name)?;
                if asked.conditions.is_empty() {
                    after.extend(made.indexes.into_iter().filter_map(|index| index.sql));
                    after.extend(made.triggers.into_iter().map(|trigger| trigger.sql));
                }
                made.sql
            } else {
                let columns = table.columns.iter();
                plain(
                    &table.name,
                    columns.map(|column| (column.name.as_str(), column.declared.as_str())),
                )
            };
            out.write_all(ended(&made).as_bytes())?;
        }
        let mut lines = Lines::new(&mut *out, format, &table.name, &names)?;
        let which = Which::Places {
            asked: asked.clone(),
            places: 0..usize::try_from(i64::MAX).unwrap_or(usize::MAX),
        };
        let mut failed: Option<NotExported> = None;
        self.whole(table, &which, &columns, |row| {
            let written = self.go_on().map_err(NotExported::from);
            match written.and_then(|()| Ok(lines.row(&row.row())?)) {
                Ok(()) => ControlFlow::Continue(()),
                Err(error) => {
                    failed = Some(error);
                    ControlFlow::Break(())
                }
            }
        })?;
        if let Some(failed) = failed {
            return Err(failed);
        }
        let count = lines.end()?;
        if format == Format::Sql {
            for sql in after {
                out.write_all(ended(&sql).as_bytes())?;
            }
            out.write_all(COMMIT.as_bytes())?;
        }
        Ok(count)
    }
}

impl Rows {
    /// Writes them to `out`, and says how many there were. As SQL they are those of a table called `name`.
    ///
    /// # Errors
    ///
    /// When they can't be written.
    pub fn export(&self, name: &str, format: Format, out: &mut dyn Write) -> io::Result<usize> {
        // No table has two columns of one name.
        let mut taken = HashSet::new();
        let columns: Vec<String> = self.columns.iter().map(|name| unique(name, &mut taken)).collect();
        if format == Format::Sql {
            let declared = self.declared.iter().map(String::as_str);
            let made = plain(name, columns.iter().map(String::as_str).zip(declared));
            writeln!(out, "{BEGIN}{made};")?;
        }
        let mut lines = Lines::new(&mut *out, format, name, &columns)?;
        for row in &self.rows {
            lines.row(row)?;
        }
        let count = lines.end()?;
        if format == Format::Sql {
            out.write_all(COMMIT.as_bytes())?;
        }
        Ok(count)
    }
}

/// Why it was stopped, for those who only want to know that.
impl NotExported {
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        matches!(self, Self::Refused(refused) if refused.kind == Kind::Stopped)
    }
}
