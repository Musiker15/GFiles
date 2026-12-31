//! What is in a database: its tables and views, and their columns.

use crate::{Open, Refused, Value, quoted};

/// So many columns of a table are shown. Each is asked for twice, and `SQLite` gives 2,000 at most.
const MOST_COLUMNS: usize = 900;

/// What a table is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Table,
    View,
    /// One whose rows a module makes, such as the search for words.
    Virtual,
}

/// A column of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    /// The type it is declared with, which may be none.
    pub declared: String,
    /// Whether it can't be NULL.
    pub is_required: bool,
    /// What it has where nothing is given, as SQL.
    pub default: Option<String>,
    /// Its place in the primary key, from 1.
    pub key: Option<usize>,
    /// Whether it is worked out from others, and can't be written.
    pub is_generated: bool,
}

impl Column {
    /// Whether texts are kept as texts in it, even those that look like numbers (`SQLite`'s TEXT affinity).
    pub(crate) fn keeps_text(&self) -> bool {
        keeps_text(&self.declared)
    }

    /// Whether `SQLite` makes a number of a text that looks like one, which it does for every type but texts and bytes.
    pub(crate) fn makes_numbers(&self) -> bool {
        let declared = self.declared.to_uppercase();
        declared.contains("INT") || !(self.keeps_text() || declared.trim().is_empty() || declared.contains("BLOB"))
    }

    /// Whether it is meant for numbers, by its type.
    #[must_use]
    pub fn is_for_numbers(&self) -> bool {
        let declared = self.declared.to_uppercase();
        let is_text = self.keeps_text();
        let numbers = ["INT", "REAL", "FLOA", "DOUB", "NUM", "DEC"];
        !is_text && numbers.iter().any(|number| declared.contains(number))
    }
}

/// Whether a column of the type `declared` keeps texts as texts.
pub(crate) fn keeps_text(declared: &str) -> bool {
    let declared = declared.to_uppercase();
    !declared.contains("INT") && ["CHAR", "CLOB", "TEXT"].iter().any(|text| declared.contains(text))
}

/// How a row of a table is told from the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    /// By its number, which SQL knows under this name.
    Number(&'static str),
    /// By these columns.
    Columns(Vec<usize>),
    /// It isn't: a view, for one.
    None,
}

/// A table or a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub kind: Kind,
    /// Its columns, the first 900 of them.
    pub columns: Vec<Column>,
    /// How many it has.
    pub all_columns: usize,
    pub(crate) key: Key,
    /// The column that is another name for the number of a row.
    pub(crate) number: Option<usize>,
}

impl Table {
    /// The column that is another name for the number of a row, which a new row gets by itself.
    #[must_use]
    pub const fn number_column(&self) -> Option<usize> {
        self.number
    }

    /// Whether its rows can be told from each other, so that one of them can be changed.
    #[must_use]
    pub fn has_keys(&self) -> bool {
        self.key != Key::None
    }
}

/// What is in a database.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    /// The tables, and then the views, each in the order of their names.
    pub tables: Vec<Table>,
}

impl Catalog {
    /// The table or view called `name`.
    #[must_use]
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.tables.iter().find(|table| table.name == name)
    }
}

impl Open {
    /// What is in it. `SQLite`'s own tables and those that a virtual one keeps its insides in are left out.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn catalog(&self) -> Result<Catalog, Refused> {
        let mut tables = Vec::new();
        for (name, kind, has_numbers) in self.names()? {
            tables.push(self.table(name, kind, has_numbers));
        }
        tables.sort_by_cached_key(|table| (table.kind == Kind::View, table.name.to_lowercase()));
        Ok(Catalog { tables })
    }

    /// The names of the tables, what they are, and whether their rows have numbers.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    fn names(&self) -> Result<Vec<(String, Kind, bool)>, Refused> {
        // `table_list` came with SQLite 3.37. A pragma that isn't known gives no rows, and there is always the schema.
        let listed = self.connection.rows("PRAGMA main.table_list", &[])?;
        let mut names = Vec::new();
        for row in &listed {
            let [_, Value::Text(name), Value::Text(kind), _, Value::Integer(without), ..] = row.as_slice() else {
                continue;
            };
            let kind = match kind.as_str() {
                "table" => Kind::Table,
                "view" => Kind::View,
                "virtual" => Kind::Virtual,
                _ => continue,
            };
            if !is_own(name) {
                names.push((name.clone(), kind, *without == 0));
            }
        }
        if !listed.is_empty() {
            return Ok(names);
        }
        let schema = "SELECT name, type, sql FROM main.sqlite_schema WHERE type IN ('table', 'view')";
        for row in self.connection.rows(schema, &[])? {
            let [Value::Text(name), Value::Text(kind), sql] = row.as_slice() else {
                continue;
            };
            let sql = if let Value::Text(sql) = sql {
                sql.to_uppercase()
            } else {
                String::new()
            };
            let kind = match kind.as_str() {
                "view" => Kind::View,
                _ if sql.starts_with("CREATE VIRTUAL") => Kind::Virtual,
                _ => Kind::Table,
            };
            if !is_own(name) {
                // Asked for its number, a table without them says that it has no such column.
                let asks = format!("SELECT rowid FROM {} LIMIT 0", quoted(name));
                let has_numbers = self.connection.prepare(&asks).is_ok();
                names.push((name.clone(), kind, has_numbers));
            }
        }
        Ok(names)
    }

    fn table(&self, name: String, kind: Kind, has_numbers: bool) -> Table {
        let mut columns = Vec::new();
        // A view of a table that is gone has no columns, and says why once it is read.
        let asks = format!("PRAGMA main.table_xinfo({})", quoted(&name));
        for row in self.connection.rows(&asks, &[]).unwrap_or_default() {
            let [
                _,
                Value::Text(name),
                declared,
                Value::Integer(required),
                default,
                Value::Integer(key),
                Value::Integer(hidden),
            ] = row.as_slice()
            else {
                continue;
            };
            // A hidden column of a virtual table is how it is asked, and none of its own.
            if *hidden == 1 {
                continue;
            }
            columns.push(Column {
                name: name.clone(),
                declared: if let Value::Text(declared) = declared {
                    declared.clone()
                } else {
                    String::new()
                },
                is_required: *required != 0,
                default: if let Value::Text(default) = default {
                    Some(default.clone())
                } else {
                    None
                },
                key: usize::try_from(*key).ok().filter(|key| *key > 0),
                is_generated: *hidden > 1,
            });
        }
        let key = key_of(&columns, kind, has_numbers);
        let number = self.number_of(&name, &columns, &key);
        let all_columns = columns.len();
        columns.truncate(MOST_COLUMNS);
        Table {
            name,
            kind,
            columns,
            all_columns,
            key,
            number,
        }
    }

    /// Which of the `columns` of the table called `name` is another name for the number of a row.
    fn number_of(&self, name: &str, columns: &[Column], key: &Key) -> Option<usize> {
        let mut keys = columns.iter().enumerate().filter(|(_, column)| column.key.is_some());
        let (Key::Number(_), Some((at, column)), None) = (key, keys.next(), keys.next()) else {
            return None;
        };
        if at >= MOST_COLUMNS || !column.declared.eq_ignore_ascii_case("INTEGER") {
            return None;
        }
        // Written `INTEGER PRIMARY KEY DESC` it is a column like any other, with an index for the key.
        let asks = format!("PRAGMA main.index_list({})", quoted(name));
        let indexes = self.connection.rows(&asks, &[]).unwrap_or_default();
        let is_key = |index: &Vec<Value>| matches!(index.get(3), Some(Value::Text(origin)) if origin == "pk");
        (!indexes.iter().any(is_key)).then_some(at)
    }
}

/// Whether `SQLite` keeps the table called `name` for itself.
fn is_own(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with("sqlite_")
}

fn key_of(columns: &[Column], kind: Kind, has_numbers: bool) -> Key {
    if kind == Kind::View {
        return Key::None;
    }
    if has_numbers {
        // A column that is called like that hides the number.
        let free = ["rowid", "_rowid_", "oid"]
            .into_iter()
            .find(|name| !columns.iter().any(|column| column.name.eq_ignore_ascii_case(name)));
        return free.map_or(Key::None, Key::Number);
    }
    let mut parts: Vec<(usize, usize)> = columns
        .iter()
        .enumerate()
        .filter_map(|(at, column)| Some((column.key?, at)))
        .collect();
    parts.sort_unstable();
    if parts.is_empty() || parts.iter().any(|(_, at)| *at >= MOST_COLUMNS) {
        Key::None
    } else {
        Key::Columns(parts.into_iter().map(|(_, at)| at).collect())
    }
}
