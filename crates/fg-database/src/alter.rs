//! What a database is made of is changed: tables, columns and indexes. Each change is one transaction, or nothing.

use crate::catalog::Key;
use crate::definition::{Anew, parts_of};
use crate::open::{WAIT, WAIT_AT_ONCE};
use crate::{Column, Index, Kind, Open, Refused, Structure, Table, TableKind, Trigger, Value, quoted, text_of};
use std::path::Path;

/// A column that is still to be made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewColumn {
    pub name: String,
    pub declared: String,
    pub is_required: bool,
    /// As SQL.
    pub default: Option<String>,
    /// Whether it is the key of a new table, or a part of it.
    pub is_key: bool,
}

impl NewColumn {
    /// The column as it is in its table.
    pub(crate) fn shown(&self) -> Column {
        Column {
            name: self.name.clone(),
            declared: self.declared.clone(),
            is_required: self.is_required,
            default: self.default.clone(),
            key: self.is_key.then_some(1),
            is_generated: false,
        }
    }

    fn sql(&self) -> String {
        let mut sql = quoted(&self.name);
        for (is_there, words) in [
            (!self.declared.trim().is_empty(), self.declared.trim()),
            (self.is_required, "NOT NULL"),
        ] {
            if is_there {
                sql.push(' ');
                sql.push_str(words);
            }
        }
        if let Some(default) = &self.default {
            sql.push_str(" DEFAULT ");
            sql.push_str(default);
        }
        sql
    }
}

/// A change of what the database is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alter {
    NewTable {
        name: String,
        columns: Vec<NewColumn>,
    },
    RenameTable {
        table: Box<Table>,
        to: String,
    },
    /// Deletes a table or a view.
    DropTable(Box<Table>),
    AddColumn {
        table: Box<Table>,
        column: NewColumn,
    },
    /// Gives the column another name first, if there is one, and then what is another in it.
    ChangeColumn {
        table: Box<Table>,
        column: String,
        to: Option<String>,
        anew: Anew,
    },
    DropColumn {
        table: Box<Table>,
        column: String,
    },
    NewIndex {
        name: String,
        table: Box<Table>,
        columns: Vec<String>,
        is_unique: bool,
    },
    DropIndex(Box<Index>),
    DropTrigger(Trigger),
}

/// Why nothing was changed.
#[derive(Clone, Debug, PartialEq)]
pub enum NotAltered {
    Refused(Refused),
    /// No copy could be made first.
    NoCopy(Refused),
    /// The table, index or trigger is another one than when it was shown.
    Structure(String),
    /// GFiles doesn't know its way around in how this table is written.
    Unknown(String),
    /// So many values would be others in the new type, such as this one, which would become the second.
    Differs {
        count: u64,
        example: (String, String),
    },
    /// The rows of these tables point to the one that would be deleted, and would be deleted or changed with it.
    Reaches(Vec<String>),
}

impl From<Refused> for NotAltered {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// A table, and how many of its rows point to others that aren't there, or why that can't be told.
type Broken = (String, Result<u64, String>);

/// What a table keeps when it is made anew.
struct Kept {
    /// How the new one is made, under the name it has until the old one is gone.
    sql: String,
    /// The columns that are carried over.
    columns: Vec<String>,
    /// The one whose values are compared, as its type is another.
    compared: Option<String>,
}

fn other(says: &str) -> Refused {
    Refused {
        kind: Kind::Other,
        says: says.into(),
    }
}

fn list(names: &[String]) -> String {
    names.iter().map(|name| quoted(name)).collect::<Vec<_>>().join(", ")
}

impl Alter {
    /// The SQL for it, where one statement is enough.
    pub(crate) fn sql(&self) -> Option<String> {
        Some(match self {
            Self::NewTable { name, columns } => {
                let keys: Vec<_> = columns
                    .iter()
                    .filter(|column| column.is_key)
                    .map(|column| column.name.clone())
                    .collect();
                let is_number = |column: &NewColumn| {
                    column.is_key && keys.len() == 1 && column.declared.eq_ignore_ascii_case("INTEGER")
                };
                let mut parts: Vec<String> = columns
                    .iter()
                    .map(|column| {
                        // Only written like that does it get its numbers by itself.
                        let key = if is_number(column) { " PRIMARY KEY" } else { "" };
                        format!("{}{key}", column.sql())
                    })
                    .collect();
                if !keys.is_empty() && !columns.iter().any(is_number) {
                    parts.push(format!("PRIMARY KEY ({})", list(&keys)));
                }
                format!("CREATE TABLE main.{} ({})", quoted(name), parts.join(", "))
            }
            Self::RenameTable { table, to } => {
                format!("ALTER TABLE main.{} RENAME TO {}", quoted(&table.name), quoted(to))
            }
            Self::DropTable(table) => {
                let what = if table.kind == TableKind::View { "VIEW" } else { "TABLE" };
                format!("DROP {what} main.{}", quoted(&table.name))
            }
            Self::AddColumn { table, column } => {
                format!("ALTER TABLE main.{} ADD COLUMN {}", quoted(&table.name), column.sql())
            }
            Self::DropColumn { table, column } => {
                format!(
                    "ALTER TABLE main.{} DROP COLUMN {}",
                    quoted(&table.name),
                    quoted(column)
                )
            }
            Self::NewIndex {
                name,
                table,
                columns,
                is_unique,
            } => {
                let unique = if *is_unique { "UNIQUE " } else { "" };
                format!(
                    "CREATE {unique}INDEX main.{} ON {} ({})",
                    quoted(name),
                    quoted(&table.name),
                    list(columns)
                )
            }
            Self::DropIndex(index) => format!("DROP INDEX main.{}", quoted(&index.name)),
            Self::DropTrigger(trigger) => format!("DROP TRIGGER main.{}", quoted(&trigger.name)),
            Self::ChangeColumn { .. } => return None,
        })
    }

    /// The table it is about, as it was shown.
    fn table(&self) -> Option<&Table> {
        match self {
            Self::RenameTable { table, .. }
            | Self::DropTable(table)
            | Self::AddColumn { table, .. }
            | Self::ChangeColumn { table, .. }
            | Self::DropColumn { table, .. }
            | Self::NewIndex { table, .. } => Some(table),
            Self::NewTable { .. } | Self::DropIndex(_) | Self::DropTrigger(_) => None,
        }
    }

    /// The name of the index or the trigger it is about, and how that was made when it was shown.
    fn part(&self) -> Option<(&'static str, &str, Option<&str>)> {
        match self {
            Self::DropIndex(index) => Some(("index", &index.name, index.sql.as_deref())),
            Self::DropTrigger(trigger) => Some(("trigger", &trigger.name, Some(&trigger.sql))),
            _ => None,
        }
    }
}

impl Open {
    /// Makes the change, after the database was copied to `copy`. If values would be others afterwards, or rows of other tables go with
    /// a table, that is only done when it `is_sure`. For this the database is open as [`for_sql`](Self::for_sql).
    ///
    /// # Errors
    ///
    /// Why nothing was changed.
    pub fn alter(&self, alter: &Alter, copy: Option<&Path>, is_sure: bool) -> Result<(), NotAltered> {
        if let Some(copy) = copy {
            self.copy_first(copy)?;
        }
        // With them, deleting a table deletes its rows first, and asks those that point to them. All else keeps the rows where they
        // are, and only seems to delete them where a table is made anew.
        let has_links = matches!(alter, Alter::DropTable(_));
        self.with_links(has_links, || self.writing(|| self.altered(alter, is_sure)))
    }

    /// # Errors
    ///
    /// When it can't be made, or was stopped.
    pub(crate) fn copy_first(&self, copy: &Path) -> Result<(), NotAltered> {
        self.copy_to(copy).map_err(|refused| match refused.kind {
            Kind::Stopped => NotAltered::Refused(refused),
            _ => NotAltered::NoCopy(refused),
        })
    }

    /// Does `work` with foreign keys looked after or not.
    ///
    /// # Errors
    ///
    /// Those of `work`, and when that can't be set.
    fn with_links<R>(&self, has_links: bool, work: impl FnOnce() -> Result<R, NotAltered>) -> Result<R, NotAltered> {
        if !has_links {
            self.connection.run("PRAGMA foreign_keys = OFF", &[])?;
        }
        let done = work();
        for sql in ["PRAGMA legacy_alter_table = OFF", "PRAGMA foreign_keys = ON"] {
            self.connection.run(sql, &[]).ok();
        }
        done
    }

    /// Does `work` in a transaction that may write, which is taken back if it fails.
    ///
    /// # Errors
    ///
    /// Those of `work`, and when the transaction can't be begun or ended.
    pub(crate) fn writing<R, E: From<Refused>>(&self, work: impl FnOnce() -> Result<R, E>) -> Result<R, E> {
        self.set_writable(true)?;
        let done = self.in_one(work);
        // What was done is done, whatever comes of this. The next one that writes sets it again.
        self.set_writable(false).ok();
        done
    }

    /// # Errors
    ///
    /// As [`alter`](Self::alter), and the transaction is still to be taken back then.
    fn altered(&self, alter: &Alter, is_sure: bool) -> Result<(), NotAltered> {
        if let Some(table) = alter.table() {
            let now = self.catalog()?;
            if now.table(&table.name) != Some(table) {
                return Err(NotAltered::Structure(table.name.clone()));
            }
        }
        if let Some((kind, name, made)) = alter.part() {
            let asks = "SELECT 1 FROM main.sqlite_schema WHERE type = ? AND name = ? AND sql IS ?";
            let made = made.map_or(Value::Null, |made| Value::Text(made.into()));
            let values = [Value::Text(kind.into()), Value::Text(name.into()), made];
            if self.connection.rows(asks, &values)?.is_empty() {
                return Err(NotAltered::Structure(name.into()));
            }
        }
        if let (Alter::DropTable(table), false) = (alter, is_sure)
            && table.kind != TableKind::View
        {
            let reached = self.reached_from(&table.name)?;
            if !reached.is_empty() {
                return Err(NotAltered::Reaches(reached));
            }
        }
        if let Alter::ChangeColumn {
            table,
            column,
            to,
            anew,
        } = alter
        {
            return self.change_column(table, column, to.as_deref(), anew, is_sure);
        }
        if let Alter::RenameTable { table, to } = alter
            && table.name.eq_ignore_ascii_case(to)
        {
            // For `SQLite` that would be the name of a table that is there.
            let free = self.free_name(&table.name)?;
            for (of, to) in [(&table.name, &free), (&free, to)] {
                let sql = format!("ALTER TABLE main.{} RENAME TO {}", quoted(of), quoted(to));
                self.connection.run(&sql, &[])?;
            }
            return Ok(());
        }
        let Some(sql) = alter.sql() else { return Ok(()) };
        self.connection.run("SAVEPOINT in_place", &[])?;
        let Err(refused) = self.connection.run(&sql, &[]) else {
            return Ok(());
        };
        // An older `SQLite` can't delete a column, and none adds one whose value is worked out for the rows that are there.
        let (table, parts) = match alter {
            Alter::AddColumn { table, column } if refused.says.starts_with("Cannot add a") => (table, Some(column)),
            Alter::DropColumn { table, .. } if refused.says.contains("near \"DROP\"") => (table, None),
            _ => return Err(refused.into()),
        };
        self.connection.run("ROLLBACK TO in_place", &[])?;
        let made = self.structure(&table.name)?;
        let name = self.free_name(&table.name)?;
        let known = parts_of(&made.sql);
        let sql = match (alter, parts) {
            (_, Some(column)) => known.and_then(|known| known.with_one_more(&name, &column.sql())),
            (Alter::DropColumn { column, .. }, _) => known.and_then(|known| known.without(&name, column)),
            _ => None,
        };
        let sql = sql.ok_or_else(|| NotAltered::Unknown(table.name.clone()))?;
        let gone = if let Alter::DropColumn { column, .. } = alter {
            Some(column)
        } else {
            None
        };
        let columns = kept(table, |column| Some(&column.name) != gone);
        let kept = Kept {
            sql,
            columns,
            compared: None,
        };
        self.make_anew(table, &made, &name, &kept, is_sure)?;
        let now = self.catalog()?;
        let count = now.table(&table.name).map(|now| now.all_columns);
        let expected = if gone.is_some() {
            table.all_columns - 1
        } else {
            table.all_columns + 1
        };
        if count == Some(expected) {
            Ok(())
        } else {
            Err(NotAltered::Unknown(table.name.clone()))
        }
    }

    /// # Errors
    ///
    /// As [`alter`](Self::alter).
    fn change_column(
        &self,
        table: &Table,
        column: &str,
        to: Option<&str>,
        anew: &Anew,
        is_sure: bool,
    ) -> Result<(), NotAltered> {
        let unknown = || NotAltered::Unknown(table.name.clone());
        let mut expected = table.clone();
        if let Some(to) = to {
            let of = quoted(&table.name);
            let sql = format!(
                "ALTER TABLE main.{of} RENAME COLUMN {} TO {}",
                quoted(column),
                quoted(to)
            );
            self.connection.run(&sql, &[])?;
        }
        let name = to.unwrap_or(column);
        let changed = expected
            .columns
            .iter_mut()
            .find(|there| there.name == column)
            .ok_or_else(unknown)?;
        name.clone_into(&mut changed.name);
        if *anew == Anew::default() {
            return Ok(());
        }
        if let Some(declared) = &anew.declared {
            declared.trim().clone_into(&mut changed.declared);
        }
        if let Some(is_required) = anew.is_required {
            changed.is_required = is_required;
        }
        let made = self.structure(&table.name)?;
        let free = self.free_name(&table.name)?;
        let sql = parts_of(&made.sql).and_then(|parts| parts.with(&free, name, anew));
        let kept = Kept {
            sql: sql.ok_or_else(unknown)?,
            columns: kept(&expected, |_| true),
            compared: anew.declared.as_ref().map(|_| name.to_owned()),
        };
        self.make_anew(&expected, &made, &free, &kept, is_sure)?;
        // Whatever is written there, in whatever way: it has to be this table with this one difference.
        let now = self.catalog()?;
        let now = now.table(&table.name).ok_or_else(unknown)?;
        let is_as_expected = |(now, then): (&Column, &Column)| {
            let is_default = now.default == then.default || (now.name == name && anew.default.is_some());
            // Some types come back in capitals.
            let is_type = now.declared.eq_ignore_ascii_case(&then.declared);
            is_default
                && is_type
                && Column {
                    default: then.default.clone(),
                    declared: then.declared.clone(),
                    ..now.clone()
                } == *then
        };
        let is_same = now.columns.len() == expected.columns.len()
            && now.columns.iter().zip(&expected.columns).all(is_as_expected)
            && now.kind == expected.kind;
        let after = self.structure(&table.name)?;
        if is_same && after.links == made.links && after.triggers == made.triggers && after.indexes == made.indexes {
            Ok(())
        } else {
            Err(unknown())
        }
    }

    /// A name that nothing has yet, for the table called `name` until it takes the place of the old one.
    ///
    /// # Errors
    ///
    /// When it can't be read what there is.
    fn free_name(&self, name: &str) -> Result<String, Refused> {
        let mut free = format!("{name} (new)");
        let asks = "SELECT 1 FROM main.sqlite_schema WHERE name = ? COLLATE NOCASE";
        while !self.connection.rows(asks, &[Value::Text(free.clone())])?.is_empty() {
            free.push('\'');
        }
        Ok(free)
    }

    /// Makes `table` anew under the name `free`, with all of its rows, and puts it in the place of the old one. `made` is how that was
    /// made. This is the way that the documentation of `SQLite` gives for it.
    ///
    /// # Errors
    ///
    /// As [`alter`](Self::alter).
    fn make_anew(
        &self,
        table: &Table,
        made: &Structure,
        free: &str,
        kept: &Kept,
        is_sure: bool,
    ) -> Result<(), NotAltered> {
        // What it is called meanwhile says nothing to anyone.
        let named = |mut refused: Refused| {
            refused.says = refused.says.replace(free, &table.name);
            refused
        };
        // Of the others it isn't known what they are, and they would be lost.
        if table.columns.len() < table.all_columns {
            return Err(NotAltered::Unknown(table.name.clone()));
        }
        let connection = &self.connection;
        let (old, new) = (quoted(&table.name), quoted(free));
        let broken_before = self.broken_links()?;
        let views = self.views_that_work()?;
        let mut carried = list(&kept.columns);
        // The numbers of the rows are kept too, where no column has them.
        if let (Key::Number(name), None) = (&table.key, table.number_column()) {
            carried = format!("{name}, {carried}");
        }
        connection.run(&kept.sql, &[]).map_err(named)?;
        connection
            .run(
                &format!("INSERT INTO main.{new} ({carried}) SELECT {carried} FROM main.{old}"),
                &[],
            )
            .map_err(named)?;
        let all = |name: &str| self.number_in(&format!("SELECT count(*) FROM main.{name}"));
        if all(&old)? != all(&new)? {
            return Err(other("not all rows would be there").into());
        }
        if let (false, Some(column)) = (is_sure, &kept.compared) {
            self.compare_values(table, &old, &new, column)?;
        }
        // The last number that a row was given, which isn't given again.
        let last = connection
            .rows(
                "SELECT seq FROM main.sqlite_sequence WHERE name = ?",
                &[Value::Text(table.name.clone())],
            )
            .unwrap_or_default();
        // What was found out of its indexes, which is how `SQLite` chooses one, has gone with the old one too.
        let has_statistics = !connection
            .rows(
                "SELECT 1 FROM main.sqlite_stat1 WHERE tbl = ? COLLATE NOCASE LIMIT 1",
                &[Value::Text(table.name.clone())],
            )
            .unwrap_or_default()
            .is_empty();
        // With this the name is taken as it is, and what other tables and views say of it stays.
        connection.run("PRAGMA legacy_alter_table = ON", &[])?;
        connection.run(&format!("DROP TABLE main.{old}"), &[])?;
        connection.run(&format!("ALTER TABLE main.{new} RENAME TO {old}"), &[])?;
        if let Some(last) = last.into_iter().next().and_then(|row| row.into_iter().next()) {
            let name = Value::Text(table.name.clone());
            connection.run(
                "DELETE FROM main.sqlite_sequence WHERE name = ?",
                std::slice::from_ref(&name),
            )?;
            connection.run(
                "INSERT INTO main.sqlite_sequence(name, seq) VALUES (?, ?)",
                &[name, last],
            )?;
        }
        let indexes = made.indexes.iter().filter_map(|index| index.sql.as_ref());
        for sql in indexes.chain(made.triggers.iter().map(|trigger| &trigger.sql)) {
            connection.run(sql, &[])?;
        }
        if has_statistics {
            connection.run(&format!("ANALYZE main.{old}"), &[])?;
        }
        for (name, now) in self.broken_links()? {
            let before = broken_before
                .iter()
                .find(|(one, _)| *one == name)
                .map(|(_, count)| count);
            // Where it couldn't be told before, it is no worse now.
            let is_worse = match (before, &now) {
                (Some(Ok(before)), Ok(now)) => now > before,
                (Some(Ok(_)), Err(_)) => true,
                _ => false,
            };
            if is_worse {
                return Err(other("rows would point to others that aren't there").into());
            }
        }
        // One that needs a column that is gone, for example.
        for view in views {
            connection.prepare(&format!("SELECT * FROM main.{}", quoted(&view)))?;
        }
        Ok(())
    }

    /// The number that `sql` asks for.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn number_in(&self, sql: &str) -> Result<u64, Refused> {
        let rows = self.connection.rows(sql, &[])?;
        Ok(match rows.first().and_then(|row| row.first()) {
            Some(Value::Integer(count)) => u64::try_from(*count).unwrap_or(0),
            _ => 0,
        })
    }

    /// For each table with foreign keys, how many of its rows point to others that aren't there, or why that can't be told: the other
    /// table may be gone, or have no key.
    ///
    /// # Errors
    ///
    /// When it can't be read which tables there are, or it was stopped.
    fn broken_links(&self) -> Result<Vec<Broken>, Refused> {
        let asks = "SELECT name FROM main.sqlite_schema WHERE type = 'table' ORDER BY name";
        let names = self.connection.rows(asks, &[])?;
        let mut all = Vec::new();
        for name in names.iter().filter_map(|row| row.first()).map(text_of) {
            let of = format!("({})", quoted(&name));
            // One that a module makes may not even say that it has none.
            let links = self.connection.rows(&format!("PRAGMA main.foreign_key_list{of}"), &[]);
            if links.unwrap_or_default().is_empty() {
                continue;
            }
            let mut count = 0;
            let found = self.connection.prepare(&format!("PRAGMA main.foreign_key_check{of}"));
            let found = found.and_then(|mut found| {
                while found.step()? {
                    count += 1;
                }
                Ok(count)
            });
            match found {
                Err(refused) if refused.kind != Kind::Other => return Err(refused),
                found => all.push((name, found.map_err(|refused| refused.says))),
            }
        }
        Ok(all)
    }

    /// The views that can be read.
    ///
    /// # Errors
    ///
    /// When it can't be read which there are.
    fn views_that_work(&self) -> Result<Vec<String>, Refused> {
        let rows = self
            .connection
            .rows("SELECT name FROM main.sqlite_schema WHERE type = 'view'", &[])?;
        let names = rows.iter().filter_map(|row| row.first()).map(text_of);
        let works = |name: &String| {
            self.connection
                .prepare(&format!("SELECT * FROM main.{}", quoted(name)))
                .is_ok()
        };
        Ok(names.filter(works).collect())
    }

    /// Finds the values of `column` that are others in the table `new` than in `old`, both in quotes.
    ///
    /// # Errors
    ///
    /// When there are some, and when they can't be read.
    fn compare_values(&self, table: &Table, old: &str, new: &str, column: &str) -> Result<(), NotAltered> {
        let same = match &table.key {
            Key::Number(name) => format!("one.{name} = two.{name}"),
            Key::Columns(columns) => {
                let names = columns.iter().filter_map(|at| table.columns.get(*at));
                let pairs = names.map(|column| {
                    let name = quoted(&column.name);
                    format!("one.{name} IS two.{name}")
                });
                pairs.collect::<Vec<_>>().join(" AND ")
            }
            // Nothing says which of the new rows was which of the old ones.
            Key::None => return Err(NotAltered::Unknown(table.name.clone())),
        };
        let column = quoted(column);
        // A number may be written in another way, and a text may become the number it says. More than that is told.
        let differs = format!(
            "FROM main.{old} AS one JOIN main.{new} AS two ON {same} \
             WHERE +one.{column} IS NOT +two.{column} AND (CAST(one.{column} AS TEXT) IS NOT CAST(two.{column} AS TEXT) \
             OR (typeof(one.{column}) = 'real' AND CAST(two.{column} AS REAL) IS NOT one.{column}))"
        );
        let met = self.number_in(&format!(
            "SELECT count(*) FROM main.{old} AS one JOIN main.{new} AS two ON {same}"
        ))?;
        if met != self.number_in(&format!("SELECT count(*) FROM main.{old}"))? {
            return Err(NotAltered::Unknown(table.name.clone()));
        }
        let count = self.number_in(&format!("SELECT count(*) {differs}"))?;
        if count == 0 {
            return Ok(());
        }
        let example = self
            .connection
            .rows(&format!("SELECT one.{column}, two.{column} {differs} LIMIT 1"), &[])?;
        let example = example.first().map(|row| row.iter().map(text_of).collect::<Vec<_>>());
        let mut example = example.unwrap_or_default().into_iter();
        Err(NotAltered::Differs {
            count,
            example: (example.next().unwrap_or_default(), example.next().unwrap_or_default()),
        })
    }

    /// What is wrong with the database, and how many rows point to others that aren't there. Both are empty if it is fine.
    ///
    /// # Errors
    ///
    /// When it can't be looked at.
    pub fn check(&self) -> Result<(Vec<String>, u64), Refused> {
        let rows = self.connection.rows("PRAGMA main.integrity_check", &[])?;
        let mut says: Vec<String> = rows.iter().filter_map(|row| row.first()).map(text_of).collect();
        if says == ["ok"] {
            says.clear();
        }
        let mut broken = 0;
        for (_, found) in self.broken_links()? {
            match found {
                Ok(count) => broken += count,
                Err(why) => says.push(why),
            }
        }
        Ok((says, broken))
    }

    /// Writes the database anew without the room that nothing is in any more, after it was copied to `copy`, and says how many bytes it
    /// had and has. For this the database is open as [`for_sql`](Self::for_sql).
    ///
    /// # Errors
    ///
    /// Why that wasn't done.
    pub fn compact(&self, copy: Option<&Path>) -> Result<(u64, u64), NotAltered> {
        if let Some(copy) = copy {
            self.copy_first(copy)?;
        }
        // With a log the file itself may be as large as before for a while.
        let size =
            || Ok::<_, Refused>(self.number_in("PRAGMA main.page_count")? * self.number_in("PRAGMA main.page_size")?);
        let before = size()?;
        self.set_writable(true)?;
        let done = self.run_patiently("VACUUM main");
        if done.is_ok() {
            // What is in the log goes to the file, which gets smaller then. While another program reads it does so later.
            self.connection.wait_for_locks(WAIT_AT_ONCE);
            self.connection.rows("PRAGMA main.wal_checkpoint(TRUNCATE)", &[]).ok();
            self.connection.wait_for_locks(WAIT);
        }
        self.set_writable(false).ok();
        done?;
        Ok((before, size()?))
    }

    /// Makes an empty database at `path`, where there is nothing yet.
    ///
    /// # Errors
    ///
    /// When there is something, or it can't be written.
    pub fn make(path: &Path) -> Result<(), Refused> {
        let connection = glint_win::sqlite::Connection::make(path)?;
        // Without anything in it the file would have no bytes, and no program would know what it is.
        let made = ["CREATE TABLE t(a)", "DROP TABLE t", "VACUUM"]
            .iter()
            .try_for_each(|sql| connection.run(sql, &[]));
        if made.is_err() {
            drop(connection);
            std::fs::remove_file(path).ok();
        }
        made
    }
}

/// The names of the columns of `table` that can be written, and that are `wanted`.
fn kept(table: &Table, wanted: impl Fn(&Column) -> bool) -> Vec<String> {
    let columns = table
        .columns
        .iter()
        .filter(|column| !column.is_generated && wanted(column));
    columns.map(|column| column.name.clone()).collect()
}
