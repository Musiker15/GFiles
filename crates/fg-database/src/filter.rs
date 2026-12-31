//! Which rows of a table are shown.

use crate::{Column, Table, Value};

/// What a row is tested for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    Contains,
    ContainsNot,
    Is,
    IsNot,
    Begins,
    Ends,
    Less,
    More,
    IsNull,
    IsNotNull,
    /// The value is a condition in SQL.
    Sql,
}

impl Test {
    /// Whether it goes with a value.
    #[must_use]
    pub fn takes_a_value(self) -> bool {
        !matches!(self, Self::IsNull | Self::IsNotNull)
    }
}

/// A condition that the rows shown meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    /// The place of the column it is about. Without one, it is met if any column meets it.
    pub column: Option<usize>,
    pub test: Test,
    pub value: String,
}

/// The rest of a statement that takes the rows that meet all of `conditions`, beginning with `WHERE`, and what goes in the place of
/// its question marks. Nothing if there is no condition.
pub(crate) fn clause(conditions: &[Condition], table: &Table) -> (String, Vec<Value>) {
    let mut values = Vec::new();
    let parts: Vec<String> = conditions
        .iter()
        .map(|condition| one(condition, table, &mut values))
        .collect();
    if parts.is_empty() {
        (String::new(), values)
    } else {
        (format!(" WHERE {}", parts.join(" AND ")), values)
    }
}

fn one(condition: &Condition, table: &Table, values: &mut Vec<Value>) -> String {
    let (test, is_turned) = match condition.test {
        // A comment at its end would take the bracket along.
        Test::Sql => return format!("({}\n)", condition.value),
        Test::ContainsNot => (Test::Contains, true),
        Test::IsNot => (Test::Is, true),
        Test::IsNotNull => (Test::IsNull, true),
        test => (test, false),
    };
    let about = match condition.column {
        Some(at) => table.columns.get(at..=at).unwrap_or_default(),
        None => &table.columns,
    };
    let any: Vec<String> = about
        .iter()
        .map(|column| meets(&table.asked_column(column), column, test, &condition.value, values))
        .collect();
    let met = if any.is_empty() {
        "0".to_owned()
    } else {
        // What compares with NULL is NULL, and that turned round would still be none.
        format!("coalesce({}, 0)", any.join(" OR "))
    };
    if is_turned { format!("NOT {met}") } else { met }
}

/// That `column`, which has this `name`, meets `test`, as SQL.
fn meets(name: &str, column: &Column, test: Test, value: &str, values: &mut Vec<Value>) -> String {
    let mut put = |value: Value| {
        values.push(value);
        "?"
    };
    let number = number(value).filter(|_| !column.keeps_text());
    match test {
        Test::Contains | Test::Begins | Test::Ends => {
            let (before, after) = match test {
                Test::Begins => ("", "%"),
                Test::Ends => ("%", ""),
                _ => ("%", "%"),
            };
            // `LIKE` takes a small letter for a large one only without an accent.
            let mut cases = vec![value.to_owned()];
            if !value.is_ascii() {
                cases.extend([value.to_lowercase(), value.to_uppercase()]);
                cases.dedup();
            }
            let like: Vec<String> = cases
                .iter()
                .map(|case| {
                    let pattern = Value::Text(format!("{before}{}{after}", escaped(case)));
                    format!("{name} LIKE {} ESCAPE '\\'", put(pattern))
                })
                .collect();
            // Bytes aren't searched. They would be read whole for that.
            format!("(typeof({name}) <> 'blob' AND ({}))", like.join(" OR "))
        }
        Test::Less | Test::More => {
            let sign = if test == Test::Less { "<" } else { ">" };
            match number {
                // Every text is more than every number to SQLite.
                Some(number) => format!(
                    "(typeof({name}) IN ('integer', 'real') AND {name} {sign} {})",
                    put(number)
                ),
                None => format!(
                    "(typeof({name}) = 'text' AND {name} {sign} {})",
                    put(Value::Text(value.into()))
                ),
            }
        }
        Test::IsNull => format!("{name} IS NULL"),
        // The others are taken apart before.
        _ => {
            let as_text = format!("{name} = {}", put(Value::Text(value.into())));
            match number {
                Some(number) => format!("({as_text} OR {name} = {})", put(number)),
                None => as_text,
            }
        }
    }
}

/// `text` with a stroke before what `LIKE` takes for any letters.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        if matches!(letter, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// The number that `text` is.
pub(crate) fn number(text: &str) -> Option<Value> {
    let text = text.trim();
    let is_number = text.starts_with(|first: char| first.is_ascii_digit() || matches!(first, '-' | '+' | '.'));
    if !is_number {
        return None;
    }
    let whole = text.parse().ok().map(Value::Integer);
    whole.or_else(|| text.parse().ok().filter(|real: &f64| real.is_finite()).map(Value::Real))
}
