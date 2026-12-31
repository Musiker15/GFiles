//! Rows read from a delimited text, such as a CSV file, into a table: what is in it, and what becomes of it.

use crate::alter::{Alter, NewColumn, NotAltered};
use crate::script::unique;
use crate::text::{bytes_of, decimal, local};
use crate::{Column, Kind, Open, Refused, Table, Value, quoted};
use glint_model::delimited::{Delimited, Delimiter};
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::Path;

/// So many rows are shown before anything is read into a table.
const SAMPLE: usize = 5;
/// A number with more digits isn't the same any more once it is one with a point.
const MOST_DIGITS: usize = 15;

/// A field that the records of the text have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    /// The type that all of its values fit in: `INTEGER`, `REAL` or `TEXT`.
    pub declared: &'static str,
    /// Its values have a comma before the decimals.
    pub has_comma: bool,
    /// What is in the first rows.
    pub sample: Vec<String>,
}

/// What is in a delimited text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub delimiter: Delimiter,
    /// Whether the first record names the fields.
    pub has_names: bool,
    pub fields: Vec<Field>,
    /// How many rows there are.
    pub rows: usize,
}

/// What the values of a field have been so far.
#[derive(Clone, Copy)]
#[expect(clippy::struct_excessive_bools, reason = "each is a question of its own")]
struct Fits {
    is_empty: bool,
    integer: bool,
    point: bool,
    comma: bool,
}

/// Whether `text` begins with a zero that a number wouldn't keep, as in `007`, or with a plus as a phone number does.
fn is_code(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let mut letters = digits.chars();
    text == "-0"
        || digits.starts_with('+')
        || (letters.next() == Some('0') && letters.next().is_some_and(|next| next.is_ascii_digit()))
        || text.chars().filter(char::is_ascii_digit).count() > MOST_DIGITS
}

/// The number that `text` is, with a comma before the decimals if it `has_comma`.
fn number(text: &str, has_comma: bool) -> Option<Value> {
    let whole = text.parse().ok().map(Value::Integer);
    whole.or_else(|| if has_comma { local(text, ",") } else { decimal(text) })
}

impl Fits {
    fn take(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.is_empty = false;
        let is_whole = text.parse::<i64>().is_ok_and(|number| number.to_string() == text);
        self.integer &= is_whole;
        self.point &= is_whole || (!is_code(text) && decimal(text).is_some());
        self.comma &= is_whole || (!is_code(text) && local(text, ",").is_some());
    }

    /// The type they all fit in, and whether they have a comma before the decimals.
    const fn declared(self) -> (&'static str, bool) {
        match self {
            Self { is_empty: true, .. } => ("TEXT", false),
            Self { integer: true, .. } => ("INTEGER", false),
            Self { point: true, .. } => ("REAL", false),
            Self { comma: true, .. } => ("REAL", true),
            _ => ("TEXT", false),
        }
    }
}

/// What is in `text`. The `delimiter`, and whether it `has_names`, are found out where they aren't given. `None` if there is nothing.
#[must_use]
pub fn preview(text: &str, delimiter: Option<Delimiter>, has_names: Option<bool>) -> Option<Preview> {
    let text = Delimited::of(text, delimiter, false);
    let mut records = text.records();
    let first = records.next()?;
    let has_names = has_names.unwrap_or_else(|| {
        // Names are no numbers, and most of the fields have one.
        let is_number = |name: &Cow<'_, str>| decimal(name).is_some() || local(name, ",").is_some();
        let count = first.fields.iter().filter(|name| !name.is_empty()).count();
        count * 2 > first.fields.len() && !first.fields.iter().any(is_number) && records.clone().next().is_some()
    });
    let new = Fits {
        is_empty: true,
        integer: true,
        point: true,
        comma: true,
    };
    let mut fits: Vec<Fits> = vec![new; first.fields.len()];
    let mut sample: Vec<Vec<String>> = Vec::new();
    let mut rows = 0;
    let names = if has_names { first.fields.clone() } else { Vec::new() };
    let data = (!has_names).then_some(first).into_iter().chain(records);
    for record in data {
        rows += 1;
        if record.fields.len() > fits.len() {
            fits.resize(record.fields.len(), new);
        }
        for (fits, field) in fits.iter_mut().zip(&record.fields) {
            fits.take(field);
        }
        if sample.len() < SAMPLE {
            sample.push(record.fields.into_iter().map(Cow::into_owned).collect());
        }
    }
    let mut taken = HashSet::new();
    let fields = fits.into_iter().enumerate().map(|(at, fits)| {
        let (declared, has_comma) = fits.declared();
        let name = names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
        Field {
            name: unique(&name.map_or_else(|| format!("c{}", at + 1), Into::into), &mut taken),
            declared,
            has_comma,
            sample: sample
                .iter()
                .map(|row| row.get(at).cloned().unwrap_or_default())
                .collect(),
        }
    });
    Some(Preview {
        delimiter: text.delimiter(),
        has_names,
        fields: fields.collect(),
        rows,
    })
}

/// What is read into which table.
#[derive(Clone, Debug, PartialEq)]
pub struct Import {
    pub delimiter: Delimiter,
    pub has_names: bool,
    /// The table that is there already. Otherwise one of the name `name` is made.
    pub table: Option<Box<Table>>,
    pub name: String,
    /// The fields that are read, each with its place in a record, whether it has a comma before the decimals, and its column.
    pub fields: Vec<(usize, bool, NewColumn)>,
}

/// Why nothing was read into the table.
#[derive(Clone, Debug, PartialEq)]
pub enum NotImported {
    NotAltered(NotAltered),
    /// The row of this number, counted as a spreadsheet does, couldn't be added.
    Row(usize, Refused),
}

impl From<Refused> for NotImported {
    fn from(refused: Refused) -> Self {
        Self::NotAltered(NotAltered::Refused(refused))
    }
}

/// What `text` is in `column`.
fn value(text: Cow<'_, str>, column: &Column, has_comma: bool) -> Value {
    if text.is_empty() {
        return Value::Null;
    }
    if column.is_for_numbers()
        && let Some(number) = number(&text, has_comma)
    {
        return number;
    }
    let bytes = if column.keeps_text() { None } else { bytes_of(&text) };
    bytes.unwrap_or_else(|| Value::Text(text.into_owned()))
}

impl Open {
    /// Reads the records of `text` into a table as `import` says, all of them or none, after the database was copied to `copy`. Says how
    /// many there were. For this the database is open as [`for_sql`](Self::for_sql).
    ///
    /// # Errors
    ///
    /// Why nothing was read into it.
    pub fn import(&self, text: &str, import: &Import, copy: Option<&Path>) -> Result<usize, NotImported> {
        if let Some(copy) = copy {
            self.copy_first(copy).map_err(NotImported::NotAltered)?;
        }
        self.writing(|| {
            let name = if let Some(table) = &import.table {
                if self.catalog()?.table(&table.name) != Some(table) {
                    return Err(NotImported::NotAltered(NotAltered::Structure(table.name.clone())));
                }
                &table.name
            } else {
                let columns = import.fields.iter().map(|(_, _, column)| column.clone()).collect();
                let new = Alter::NewTable {
                    name: import.name.clone(),
                    columns,
                };
                if let Some(sql) = new.sql() {
                    self.connection.run(&sql, &[])?;
                }
                &import.name
            };
            self.read_into(name, text, import)
        })
    }

    /// # Errors
    ///
    /// When a row can't be added, or it was stopped.
    fn read_into(&self, table: &str, text: &str, import: &Import) -> Result<usize, NotImported> {
        let columns: Vec<Column> = import.fields.iter().map(|(_, _, column)| column.shown()).collect();
        let names: Vec<_> = columns.iter().map(|column| quoted(&column.name)).collect();
        let mut statement = self.connection.prepare(&format!(
            "INSERT INTO main.{}({}) VALUES ({})",
            quoted(table),
            names.join(", "),
            vec!["?"; names.len()].join(", ")
        ))?;
        let records = Delimited::of(text, Some(import.delimiter), false).records();
        let mut count = 0;
        for (at, mut record) in (1..).zip(records).skip(usize::from(import.has_names)) {
            self.go_on()?;
            let values: Vec<Value> = import
                .fields
                .iter()
                .zip(&columns)
                .map(|((field, has_comma, _), column)| {
                    let text = record.fields.get_mut(*field).map(std::mem::take);
                    text.map_or(Value::Null, |text| value(text, column, *has_comma))
                })
                .collect();
            let added = statement.bind(&values).and_then(|()| statement.step());
            added.map_err(|refused| match refused.kind {
                Kind::Stopped | Kind::Full => refused.into(),
                _ => NotImported::Row(at, refused),
            })?;
            count += 1;
        }
        Ok(count)
    }
}
