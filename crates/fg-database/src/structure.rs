//! How a table is made: what leads to its rows, what it asks of them, and the SQL that says so.

use crate::definition::parts_of;
use crate::{Column, Open, Refused, Table, TableKind, Value, quoted};

/// An index of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Index {
    pub name: String,
    pub is_unique: bool,
    /// What it is made of, in its order: columns, and `None` for what is worked out.
    pub columns: Vec<Option<String>>,
    /// Whether it only has some of the rows.
    pub is_partial: bool,
    /// How it was made. `None` for one that the table itself has asked for, which goes only with it.
    pub sql: Option<String>,
}

/// A foreign key: columns whose values are in another table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The columns, each with that of the other table. `None` is the other table's key.
    pub columns: Vec<(String, Option<String>)>,
    pub table: String,
    /// What happens when the row there is changed or deleted, in SQL's words.
    pub on_update: String,
    pub on_delete: String,
}

/// What is run by itself when rows are changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub name: String,
    pub sql: String,
}

/// How a table or a view is made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Structure {
    pub sql: String,
    pub indexes: Vec<Index>,
    pub links: Vec<Link>,
    pub triggers: Vec<Trigger>,
}

/// The text in `value`, if it is one.
fn text(value: &Value) -> Option<String> {
    if let Value::Text(text) = value {
        Some(text.clone())
    } else {
        None
    }
}

impl Open {
    /// How `table` is made. Its indexes and triggers come in the order in which they were.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn structure(&self, table: &str) -> Result<Structure, Refused> {
        let name = [Value::Text(table.to_owned())];
        let made = "SELECT type, name, sql FROM main.sqlite_schema WHERE tbl_name = ? COLLATE NOCASE ORDER BY rowid";
        let mut structure = Structure::default();
        let mut sql_of_index = Vec::new();
        for row in self.connection.rows(made, &name)? {
            let [Value::Text(kind), Value::Text(name), sql] = row.as_slice() else {
                continue;
            };
            let sql = text(sql);
            match kind.as_str() {
                "index" => sql_of_index.push((name.clone(), sql)),
                "trigger" => structure.triggers.push(Trigger {
                    name: name.clone(),
                    sql: sql.unwrap_or_default(),
                }),
                _ => structure.sql = sql.unwrap_or_default(),
            }
        }
        for (name, sql) in sql_of_index {
            structure.indexes.push(self.index(table, name, sql)?);
        }
        structure.links = self.links(table)?;
        Ok(structure)
    }

    /// # Errors
    ///
    /// When it can't be read.
    fn index(&self, table: &str, name: String, sql: Option<String>) -> Result<Index, Refused> {
        let (mut is_unique, mut is_partial) = (false, false);
        for row in self
            .connection
            .rows(&format!("PRAGMA main.index_list({})", quoted(table)), &[])?
        {
            if let [
                _,
                Value::Text(listed),
                Value::Integer(unique),
                _,
                Value::Integer(partial),
                ..,
            ] = row.as_slice()
                && *listed == name
            {
                (is_unique, is_partial) = (*unique != 0, *partial != 0);
            }
        }
        let parts = self
            .connection
            .rows(&format!("PRAGMA main.index_info({})", quoted(&name)), &[])?;
        Ok(Index {
            name,
            is_unique,
            columns: parts.iter().map(|part| part.get(2).and_then(text)).collect(),
            is_partial,
            sql,
        })
    }

    /// The other tables whose rows are deleted or changed when all rows of `table` are deleted, because they point to them.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub(crate) fn reached_from(&self, table: &str) -> Result<Vec<String>, Refused> {
        let mut others = Vec::new();
        for other in self.catalog()?.tables {
            if other.kind == TableKind::Table && !other.name.eq_ignore_ascii_case(table) {
                let links = self.links(&other.name)?;
                others.push((other.name, links));
            }
        }
        // Each with whether its rows go, or only what is in them changes. A table can be here with both.
        let mut reached = vec![(table.to_owned(), true)];
        let mut next = 0;
        while let Some((now, is_gone)) = reached.get(next).cloned() {
            next += 1;
            for (name, links) in &others {
                for link in links.iter().filter(|link| link.table.eq_ignore_ascii_case(&now)) {
                    let action = if is_gone { &link.on_delete } else { &link.on_update };
                    let is = |what: &str| action.eq_ignore_ascii_case(what);
                    let becomes = (name.clone(), is_gone && is("CASCADE"));
                    let is_acted = is("CASCADE") || is("SET NULL") || is("SET DEFAULT");
                    if !is_acted || reached.contains(&becomes) {
                        continue;
                    }
                    // One without a value points to nothing.
                    let points: Vec<_> = link
                        .columns
                        .iter()
                        .map(|(column, _)| format!("{} IS NOT NULL", quoted(column)))
                        .collect();
                    let asks = format!(
                        "SELECT 1 FROM main.{} WHERE {} LIMIT 1",
                        quoted(name),
                        points.join(" AND ")
                    );
                    if !self.connection.rows(&asks, &[])?.is_empty() {
                        reached.push(becomes);
                    }
                }
            }
        }
        let mut names: Vec<String> = Vec::new();
        for (name, _) in reached.into_iter().skip(1) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Ok(names)
    }

    /// The foreign keys of `table`.
    ///
    /// # Errors
    ///
    /// When they can't be read.
    fn links(&self, table: &str) -> Result<Vec<Link>, Refused> {
        let mut links: Vec<(i64, Link)> = Vec::new();
        let asks = format!("PRAGMA main.foreign_key_list({})", quoted(table));
        for row in self.connection.rows(&asks, &[])? {
            let [
                Value::Integer(id),
                _,
                Value::Text(to),
                Value::Text(from),
                column,
                on_update,
                on_delete,
                ..,
            ] = row.as_slice()
            else {
                continue;
            };
            let pair = (from.clone(), text(column));
            if let Some((_, link)) = links.iter_mut().find(|(known, _)| known == id) {
                link.columns.push(pair);
            } else {
                links.push((
                    *id,
                    Link {
                        columns: vec![pair],
                        table: to.clone(),
                        on_update: text(on_update).unwrap_or_default(),
                        on_delete: text(on_delete).unwrap_or_default(),
                    },
                ));
            }
        }
        // They come in the other order than they are written in.
        links.sort_by_key(|(id, _)| std::cmp::Reverse(*id));
        Ok(links.into_iter().map(|(_, link)| link).collect())
    }

    /// Whether GFiles knows its way around in how `table` is written, so that a column can be made anew in it.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn can_be_made_anew(&self, table: &Table) -> Result<bool, Refused> {
        let sql = self.structure(&table.name)?.sql;
        let is_known = |column: &Column| parts_of(&sql).is_some_and(|parts| parts.column(&column.name).is_some());
        Ok(table.kind == TableKind::Table && table.columns.iter().all(is_known))
    }
}
