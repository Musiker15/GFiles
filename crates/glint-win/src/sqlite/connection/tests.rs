use super::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// A folder of the test's, gone with this.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-connection {name} ü#%-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder of the test's");
        Self(path)
    }

    fn names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.0).expect("the folder");
        let mut names: Vec<_> = entries
            .map(|entry| entry.expect("an entry").file_name().into_string().expect("a name"))
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn made(path: &Path, sql: &[&str]) -> Connection {
    let connection = Connection::make(path).expect("a database");
    for sql in sql {
        connection.run(sql, &[]).expect(sql);
    }
    connection
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

#[test]
fn every_kind_of_value_comes_back_as_it_was_bound() {
    let folder = Folder::new("values");
    let database = made(&folder.0.join("a.db"), &["CREATE TABLE t(a)"]);
    let long = "ä\0b".repeat(500_000);
    let values = [
        Value::Null,
        Value::Integer(i64::MIN),
        Value::Real(0.1),
        text(""),
        text(&long),
        Value::Blob(Vec::new(), 0),
        Value::Blob(vec![0, 0xFF], 2),
    ];
    for value in &values {
        database
            .run("INSERT INTO t VALUES (?)", std::slice::from_ref(value))
            .expect("a row");
        assert_eq!(database.changes(), 1);
    }
    let rows = database.rows("SELECT a FROM t ORDER BY rowid", &[]).expect("the rows");
    assert_eq!(rows.concat(), values);
}

#[test]
fn what_is_only_read_cannot_be_changed_and_shows_what_others_write() {
    let folder = Folder::new("read");
    let path = folder.0.join("a.db");
    let other = made(&path, &["CREATE TABLE t(a)"]);
    let database = Connection::open(&path, Access::Read).expect("the database");
    let count = || database.rows("SELECT count(*) FROM t", &[]).expect("a count").concat();
    assert_eq!(count(), [Value::Integer(0)]);
    other.run("INSERT INTO t VALUES (1)", &[]).expect("a row");
    assert_eq!(count(), [Value::Integer(1)]);
    let refused = database.run("DELETE FROM t", &[]).expect_err("nothing is written");
    assert_eq!(refused.kind, Kind::ReadOnly);
}

#[test]
fn a_log_that_was_there_stays_as_it_is() {
    let folder = Folder::new("log");
    let path = folder.0.join("a.db");
    let other = made(
        &path,
        &[
            "PRAGMA journal_mode = wal",
            "CREATE TABLE t(a)",
            "INSERT INTO t VALUES (1)",
        ],
    );
    // A program that ended in the middle leaves its log.
    let left = folder.0.join("left.db");
    std::fs::copy(&path, &left).expect("a copy");
    std::fs::copy(folder.0.join("a.db-wal"), folder.0.join("left.db-wal")).expect("a copy of the log");
    drop(other);
    let before = std::fs::read(&left).expect("the file");
    let database = Connection::open(&left, Access::Write).expect("the database");
    database.keep_the_log(true);
    let rows = database.rows("SELECT a FROM t", &[]).expect("the rows");
    assert_eq!(rows, [[Value::Integer(1)]], "what is only in the log is seen");
    drop(database);
    assert_eq!(std::fs::read(&left).expect("the file"), before);
    assert!(
        folder.names().contains(&"left.db-wal".to_owned()),
        "{:?}",
        folder.names()
    );
}

#[test]
fn a_locked_one_is_waited_for_and_then_says_so() {
    let folder = Folder::new("locked");
    let path = folder.0.join("a.db");
    let other = made(&path, &["CREATE TABLE t(a)", "BEGIN EXCLUSIVE"]);
    let database = Connection::open(&path, Access::Write).expect("the database");
    database.wait_for_locks(Duration::from_millis(120));
    let since = Instant::now();
    let refused = database.run("INSERT INTO t VALUES (1)", &[]).expect_err("it is locked");
    assert_eq!(refused.kind, Kind::Locked);
    assert!(since.elapsed() >= Duration::from_millis(100), "{:?}", since.elapsed());
    other.run("COMMIT", &[]).expect("the lock goes");
    database.run("INSERT INTO t VALUES (1)", &[]).expect("a row");
}

#[test]
fn another_thread_ends_what_runs_and_nothing_later() {
    let folder = Folder::new("interrupted");
    let database = made(&folder.0.join("a.db"), &[]);
    let interrupter = database.interrupter();
    let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) FROM n";
    let ended = std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            interrupter.interrupt();
        });
        database.rows(endless, &[])
    });
    assert_eq!(ended.expect_err("it was ended").kind, Kind::Stopped);
    assert_eq!(database.rows("SELECT 1", &[]), Ok(vec![vec![Value::Integer(1)]]));
}

#[test]
fn several_statements_are_taken_one_by_one() {
    let folder = Folder::new("several");
    let database = made(&folder.0.join("a.db"), &[]);
    let sql = "SELECT 'ä;' AS one; -- a word\n CREATE TABLE t(a); /* nothing */ ";
    let (first, taken) = database.first(sql).expect("the first");
    let first = first.expect("a statement");
    assert_eq!((first.columns(), first.is_read_only()), (vec!["one".into()], true));
    let rest = sql.get(taken..).expect("the rest");
    let (second, more) = database.first(rest).expect("the second");
    assert!(!second.expect("a statement").is_read_only());
    let (none, _) = database.first(rest.get(more..).expect("the rest")).expect("nothing");
    assert!(none.is_none());
    assert_eq!(database.first("SELEC 1").err().expect("no SQL").kind, Kind::Other);
}

#[test]
fn a_database_cannot_have_its_own_insides_written_over() {
    let folder = Folder::new("defensive");
    let database = made(&folder.0.join("a.db"), &["CREATE TABLE t(a)"]);
    database.run("PRAGMA writable_schema = ON", &[]).expect("it is ignored");
    let written = database.run("UPDATE sqlite_schema SET sql = 'nonsense'", &[]);
    assert!(written.is_err());
}

#[test]
fn a_broken_rule_and_a_file_that_is_no_database_are_told_apart() {
    let folder = Folder::new("kinds");
    let database = made(
        &folder.0.join("a.db"),
        &["CREATE TABLE t(a UNIQUE)", "INSERT INTO t VALUES (1)"],
    );
    let refused = database.run("INSERT INTO t VALUES (1)", &[]).expect_err("there is one");
    assert_eq!(refused.kind, Kind::Rule);
    let path = folder.0.join("text.db");
    std::fs::write(&path, "no database at all, and long enough for one".repeat(30)).expect("a file");
    let none = Connection::open(&path, Access::Read).expect("a file");
    let refused = none.rows("SELECT * FROM sqlite_schema", &[]).expect_err("no database");
    assert_eq!(refused.kind, Kind::NoDatabase);
    let missing = Connection::open(&folder.0.join("gone.db"), Access::Write);
    assert_eq!(missing.err().expect("nothing is made").kind, Kind::CannotOpen);
    assert!(Connection::make(&path).is_err(), "what is there isn't written over");
}

#[test]
fn a_copy_comes_to_an_end_while_another_program_writes_all_the_time() {
    let folder = Folder::new("busy");
    let path = folder.0.join("a.db");
    // Some more pages than are copied in three steps.
    let fill = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 7000) \
                INSERT INTO t SELECT zeroblob(4000) FROM n";
    let database = made(
        &path,
        &[
            "PRAGMA journal_mode = WAL",
            "CREATE TABLE t(a)",
            fill,
            "CREATE TABLE n(i)",
            "INSERT INTO n VALUES (0)",
        ],
    );
    let is_over = Arc::new(AtomicBool::new(false));
    let over = is_over.clone();
    let since = Instant::now();
    let most = Duration::from_secs(10);
    let writing = std::thread::spawn(move || {
        let other = Connection::open(&path, Access::Write).expect("the database");
        other.wait_for_locks(most);
        // Without an end the copy would only be done after this one.
        while !over.load(Ordering::Relaxed) && since.elapsed() < most {
            other.run("UPDATE n SET i = i + 1", &[]).expect("written");
        }
    });
    let copy = Connection::make(&folder.0.join("b.db")).expect("a file");
    database.copy_to(&copy, most, &|| false).expect("copied");
    is_over.store(true, Ordering::Relaxed);
    assert!(since.elapsed() < most, "it began anew for ever");
    writing.join().expect("it wrote");
    let count = copy.rows("SELECT count(*) FROM t", &[]).expect("read");
    assert_eq!(count, [[Value::Integer(7000)]]);
    // One that is stopped leaves the other as it was.
    let asked = std::cell::Cell::new(0);
    let third = |is_so| {
        asked.set(asked.get() + 1);
        is_so && asked.get() > 2
    };
    let stopped = Connection::make(&folder.0.join("c.db")).expect("a file");
    let refused = database
        .copy_to(&stopped, most, &|| third(true))
        .expect_err("it was stopped");
    assert_eq!(refused.kind, Kind::Stopped);
    assert!(stopped.rows("SELECT * FROM t", &[]).is_err(), "there is no table");
}

#[test]
fn a_statement_that_stays_within_reaches_no_other_file() {
    let folder = Folder::new("within");
    let database = made(
        &folder.0.join("a.db"),
        &["CREATE TABLE t(a)", "INSERT INTO t VALUES (1)"],
    );
    let out = folder.0.join("out.db");
    let name = out.to_str().expect("a name");
    let ways = [
        format!("ATTACH '{name}' AS other"),
        format!("VACUUM INTO '{name}'"),
        "SELECT load_extension('nothing')".into(),
        "PRAGMA writable_schema = 1".into(),
        "PRAGMA Temp_Store_Directory = 'C:\\'".into(),
    ];
    database.stay_within(true).expect("set");
    for way in &ways {
        assert!(database.rows(way, &[]).is_err(), "{way}");
        assert!(!out.exists(), "{way}");
    }
    // What concerns only this one goes on, and so does a worked out name of no file.
    for sql in [
        "VACUUM",
        "PRAGMA user_version = 5",
        "UPDATE t SET a = abs(-2)",
        "ANALYZE",
    ] {
        database
            .rows(sql, &[])
            .unwrap_or_else(|refused| panic!("{sql}: {refused:?}"));
    }
    assert!(database.rows("ATTACH 'o' || 'ut.db' AS other", &[]).is_err());
    database.stay_within(false).expect("set");
    database.rows(&ways[1], &[]).expect("it isn't kept from it any more");
    assert!(out.exists());
}

#[test]
fn rows_are_counted_with_those_of_triggers_and_columns_say_their_types() {
    let folder = Folder::new("counted");
    let database = made(
        &folder.0.join("a.db"),
        &[
            "CREATE TABLE t(a VARCHAR(20), b)",
            "CREATE TABLE log(a)",
            "CREATE TRIGGER logs AFTER INSERT ON t BEGIN INSERT INTO log VALUES (NEW.a); END",
        ],
    );
    let before = database.all_changes();
    database
        .run("INSERT INTO t VALUES (1, 2), (3, 4)", &[])
        .expect("written");
    assert_eq!(database.all_changes() - before, 4);
    let statement = database.prepare("SELECT a, b, a + 1 FROM t").expect("ready");
    assert_eq!(statement.declared(), ["VARCHAR(20)", "", ""]);
}
