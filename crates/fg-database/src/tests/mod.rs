//! Databases made for the test, by the `SQLite` of this Windows.

mod alter;
mod catalog;
mod change;
mod rows;
mod session;
mod sql;
mod transfer;
mod write;

use crate::*;
use glint_win::sqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of the test's, gone with this.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("fg-database ü#%-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder of the test's");
        Self(path)
    }

    /// Where the database of the test is.
    fn path(&self) -> PathBuf {
        self.0.join("a base.db")
    }

    /// Makes that database with `sql`, and opens it as the window does. The other program's connection stays open too.
    fn made(&self, sql: &[&str]) -> (Connection, Open) {
        let other = Connection::make(&self.path()).expect("a database");
        run(&other, sql);
        (other, Open::new(&self.path()).expect("the database"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(connection: &Connection, sql: &[&str]) {
    for sql in sql {
        connection.run(sql, &[]).expect(sql);
    }
}

fn table(open: &Open, name: &str) -> Table {
    let catalog = open.catalog().expect("what is in it");
    catalog.table(name).expect(name).clone()
}

/// The rows of a page as text, NULL as `NULL` and bytes as how many there are.
fn shown(open: &Open, table: &Table, asked: &Asked) -> Vec<String> {
    let rows = match open.page(table, asked, 0).expect("a page") {
        Page::Keys(keys) => open.cells(table, &keys).expect("the cells"),
        Page::Cells(rows) => rows.into_iter().map(Some).collect(),
    };
    rows.iter()
        .map(|row| row.as_ref().map_or_else(|| "gone".into(), |row| line(row)))
        .collect()
}

fn line(row: &[Cell]) -> String {
    let cells: Vec<String> = row
        .iter()
        .map(|cell| match &cell.content {
            Content::Null => "NULL".into(),
            Content::Blob(length) => format!("[{length}]"),
            _ => cell.text().expect("a text").into_owned(),
        })
        .collect();
    cells.join("|")
}

fn names_in(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("the folder");
    let mut names: Vec<_> = entries
        .map(|entry| entry.expect("an entry").file_name().into_string().expect("a name"))
        .collect();
    names.sort();
    names
}
