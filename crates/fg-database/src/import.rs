//! Rows read from a delimited text, such as a CSV file, into a table: what is in it, and what becomes of it.

use crate::alter::{Alter, NewColumn, NotAltered};
use crate::script::unique;
use crate::text::{bytes_of, decimal, local, text_of};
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
    /// They look like `1,234`, which is another number here than there.
    pub is_unclear: bool,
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
    /// All with a sign in them have one, with three digits after it.
    is_unclear: bool,
    /// One of them has a comma.
    has_commas: bool,
}

/// Whether `text` begins with a zero that a number wouldn't keep, as in `007`, or with a plus as a phone number does.
pub(crate) fn is_padded(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let mut letters = digits.chars();
    text == "-0"
        || digits.starts_with('+')
        || (letters.next() == Some('0') && letters.next().is_some_and(|next| next.is_ascii_digit()))
}

/// Whether `text` looks like a number, but wouldn't be the same any more as one: it [`is_padded`], has too many digits, or is a code
/// such as `12E3`.
fn is_code(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    is_padded(text)
        || (digits.contains(['e', 'E']) && !digits.contains(['.', ',', '+', '-']))
        || text.chars().filter(char::is_ascii_digit).count() > MOST_DIGITS
}

/// Whether the comma or the point in `text` can be before the decimals or between the thousands, as in `1,234`.
fn is_unclear(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let are_digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    digits.split_once([',', '.']).is_some_and(|(before, after)| {
        (1..=3).contains(&before.len())
            && !before.starts_with('0')
            && after.len() == 3
            && are_digits(before)
            && are_digits(after)
    })
}

/// The number that `text` is, with a comma before the decimals if it `has_comma`, and otherwise perhaps between the thousands.
fn number(text: &str, has_comma: bool) -> Option<Value> {
    let whole = text.parse().ok().map(Value::Integer);
    whole.or_else(|| {
        if has_comma {
            local(text, ",")
        } else {
            decimal(text).or_else(|| local(text, "."))
        }
    })
}

impl Fits {
    fn take(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.is_empty = false;
        let is_whole = text.parse::<i64>().is_ok_and(|number| number.to_string() == text);
        self.integer &= is_whole;
        self.point &= !is_code(text) && (decimal(text).is_some() || local(text, ".").is_some());
        self.comma &= !is_code(text) && local(text, ",").is_some();
        self.is_unclear &= is_whole || is_unclear(text);
        self.has_commas |= text.contains(',');
    }

    /// The type they all fit in, whether they have a comma before the decimals, and whether that can't be told, in a text with
    /// `delimiter` between the fields.
    fn declared(self, delimiter: Delimiter) -> (&'static str, bool, bool) {
        // A semicolon is there because the comma is before the decimals.
        let is_comma = delimiter == Delimiter::Semicolon;
        match self {
            Self { is_empty: true, .. } => ("TEXT", is_comma, false),
            Self { integer: true, .. } => ("INTEGER", is_comma, false),
            Self {
                point: false,
                comma: false,
                ..
            } => ("TEXT", is_comma, false),
            Self {
                is_unclear: true,
                has_commas,
                ..
            } if is_comma || has_commas => ("TEXT", is_comma, true),
            Self { point: true, .. } => ("REAL", false, false),
            Self { .. } => ("REAL", true, false),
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
        is_unclear: true,
        has_commas: false,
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
        let (declared, has_comma, is_unclear) = fits.declared(text.delimiter());
        let name = names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
        Field {
            name: unique(&name.map_or_else(|| format!("c{}", at + 1), Into::into), &mut taken),
            declared,
            has_comma,
            is_unclear,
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
    /// The fields that are read.
    pub fields: Vec<Taken>,
}

/// A field that is read into a column.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    /// Its place in a record.
    pub at: usize,
    /// As [`Field::has_comma`].
    pub has_comma: bool,
    /// As [`Field::is_unclear`].
    pub is_unclear: bool,
    /// Of a table that is there only the name counts.
    pub column: NewColumn,
}

/// How many rows were read, and are in the table now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub read: usize,
    /// Fewer than were read, if the table leaves some out by a rule of its own.
    pub added: usize,
}

/// Why nothing was read into the table.
#[derive(Clone, Debug, PartialEq)]
pub enum NotImported {
    NotAltered(NotAltered),
    /// The row of this number, counted as a spreadsheet does with the empty ones, couldn't be added.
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
    /// Reads the records of `text` into a table as `import` says, all of them or none, after the database was copied to `copy`. If values
    /// become others in the type of their column that is only done when it `is_sure`. For this the database is open as
    /// [`for_sql`](Self::for_sql).
    ///
    /// # Errors
    ///
    /// Why nothing was read into it.
    pub fn import(
        &self,
        text: &str,
        import: &Import,
        copy: Option<&Path>,
        is_sure: bool,
    ) -> Result<Imported, NotImported> {
        if let Some(copy) = copy {
            self.copy_first(copy).map_err(NotImported::NotAltered)?;
        }
        self.writing(|| {
            let another = |name: &String| NotImported::NotAltered(NotAltered::Structure(name.clone()));
            let (name, columns) = if let Some(table) = &import.table {
                if self.catalog()?.table(&table.name) != Some(table) {
                    return Err(another(&table.name));
                }
                // How the table has them, whatever `import` says of them.
                let of_name = |taken: &Taken| {
                    let mut columns = table.columns.iter();
                    columns.find(|column| column.name == taken.column.name).cloned()
                };
                let columns: Option<Vec<Column>> = import.fields.iter().map(of_name).collect();
                (&table.name, columns.ok_or_else(|| another(&table.name))?)
            } else {
                let columns = import.fields.iter().map(|taken| taken.column.clone()).collect();
                let new = Alter::NewTable {
                    name: import.name.clone(),
                    columns,
                };
                if let Some(sql) = new.sql() {
                    self.connection.run(&sql, &[])?;
                }
                let columns = import.fields.iter().map(|taken| taken.column.shown());
                (&import.name, columns.collect())
            };
            self.read_into((name, &columns), text, import, is_sure)
        })
    }

    /// # Errors
    ///
    /// When a row can't be added, values would be others and it isn't sure, or it was stopped.
    fn read_into(
        &self,
        (table, columns): (&str, &[Column]),
        text: &str,
        import: &Import,
        is_sure: bool,
    ) -> Result<Imported, NotImported> {
        let names: Vec<_> = columns.iter().map(|column| quoted(&column.name)).collect();
        let mut statement = self.connection.prepare(&format!(
            "INSERT INTO main.{}({}) VALUES ({})",
            quoted(table),
            names.join(", "),
            vec!["?"; names.len()].join(", ")
        ))?;
        let records = Delimited::of(text, Some(import.delimiter), false).records();
        let mut imported = Imported::default();
        let mut others: (u64, Option<(String, String)>) = (0, None);
        for (at, mut record) in records.enumerate().skip(usize::from(import.has_names)) {
            self.go_on()?;
            let values: Vec<Value> = import
                .fields
                .iter()
                .zip(columns)
                .map(|(taken, column)| {
                    let text = record.fields.get_mut(taken.at).map(std::mem::take).unwrap_or_default();
                    let may_differ = !is_sure && (is_code(&text) || (taken.is_unclear && is_unclear(&text)));
                    let before = may_differ.then(|| text.to_string());
                    let value = value(text, column, taken.has_comma);
                    if let Some(before) = before
                        && matches!(value, Value::Integer(_) | Value::Real(_))
                        && text_of(&value) != before
                    {
                        others.0 += 1;
                        others.1.get_or_insert_with(|| (before, text_of(&value)));
                    }
                    value
                })
                .collect();
            let added = statement.bind(&values).and_then(|()| statement.step());
            added.map_err(|refused| match refused.kind {
                Kind::Stopped | Kind::Full => refused.into(),
                _ => NotImported::Row(place_of(text, import.delimiter, at), refused),
            })?;
            imported.read += 1;
            imported.added += self.connection.changes();
        }
        if let (count, Some(example)) = others {
            return Err(NotImported::NotAltered(NotAltered::Differs { count, example }));
        }
        Ok(imported)
    }
}

/// Which row the record at `at` of `text` is in a spreadsheet, where an empty line is one too.
fn place_of(text: &str, delimiter: Delimiter, at: usize) -> usize {
    let mut records = Delimited::of(text, Some(delimiter), false).records();
    let lines = |text: &str| text.matches('\n').count().max(text.matches('\r').count());
    let first = text.len() - records.rest().len();
    let mut place = lines(text.get(..first).unwrap_or_default());
    for _ in 0..=at {
        let rest = records.rest();
        // A tab is a field there.
        let is_empty =
            |letter: char| matches!(letter, ' ' | '\r' | '\n') || (letter == '\t' && delimiter != Delimiter::Tab);
        let begin = rest.len() - rest.trim_start_matches(is_empty).len();
        place += lines(rest.get(..begin).unwrap_or_default()) + 1;
        if records.next().is_none() {
            break;
        }
    }
    place
}
