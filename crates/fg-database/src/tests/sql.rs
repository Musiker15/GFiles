//! SQL that someone has written: what it gives, what it may do, and that it is all of it or nothing.

use super::*;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

const SHOP: &[&str] = &[
    "CREATE TABLE items(id INTEGER PRIMARY KEY, name TEXT UNIQUE)",
    "CREATE TABLE log(what)",
    "CREATE TRIGGER told AFTER DELETE ON items BEGIN INSERT INTO log VALUES (old.name), ('x'); END",
    "INSERT INTO items VALUES (1, 'a'), (2, 'b'), (3, 'c')",
];

fn made(folder: &Folder) -> (Connection, Open) {
    let (other, _) = folder.made(SHOP);
    (other, Open::for_sql(&folder.path()).expect("the database"))
}

fn names(connection: &Connection) -> String {
    let rows = connection
        .rows("SELECT name FROM items ORDER BY id", &[])
        .expect("read");
    rows.iter().map(|row| text_of(&row[0])).collect::<Vec<_>>().join(",")
}

#[test]
fn it_gives_the_rows_of_the_last_statement_that_has_some() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let outcome = open.run(
        "SELECT 1; SELECT name, id * 2 AS twice FROM items WHERE id < 3; -- end",
        None,
    );
    let rows = Rows {
        columns: vec!["name".into(), "twice".into()],
        declared: vec!["TEXT".into(), String::new()],
        rows: vec![
            vec![Value::Text("a".into()), Value::Integer(2)],
            vec![Value::Text("b".into()), Value::Integer(4)],
        ],
        is_cut: false,
    };
    assert_eq!(
        outcome,
        Ok(Outcome {
            result: Some(rows),
            ..Outcome::default()
        })
    );
    assert_eq!(open.run(" -- nothing", None), Ok(Outcome::default()));
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i FROM n";
    let result = open.run(many, None).expect("it ends").result.expect("rows");
    assert_eq!((result.rows.len(), result.is_cut), (MOST_ROWS, true));
}

#[test]
fn what_it_changes_is_counted_without_what_triggers_do() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let sql = "BEGIN; UPDATE items SET name = name || '!' WHERE id > 1; DELETE FROM items WHERE id = 1; CREATE TABLE n(a); COMMIT;";
    assert_eq!(open.may_write(sql), Ok(true));
    let outcome = open.run(sql, None).expect("run");
    // The trigger writes two more.
    assert_eq!((outcome.changed, outcome.besides, outcome.result), (Some(3), 2, None));
    assert_eq!(names(&other), "b!,c!");
    let outcome = open
        .run("INSERT INTO items(name) VALUES ('d'), ('e') RETURNING id", None)
        .expect("run");
    assert_eq!((outcome.changed, outcome.besides), (Some(2), 0));
    assert_eq!(
        outcome.result.expect("rows").rows,
        [[Value::Integer(4)], [Value::Integer(5)]]
    );
}

#[test]
fn one_statement_that_fails_takes_back_all_of_them() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let sql = "DELETE FROM items WHERE id = 1; INSERT INTO items VALUES (9, 'b')";
    match open.run(sql, None) {
        Err(NotRun::Statement { at, refused }) => {
            assert_eq!(
                (sql.get(at).expect("a part of it"), refused.kind),
                ("INSERT INTO items VALUES (9, 'b')", Kind::Rule)
            );
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(names(&other), "a,b,c");
    // It goes on afterwards, and still doesn't write by itself.
    assert_eq!(open.run("SELECT count(*) FROM items", None).expect("run").changed, None);
    assert!(open.connection.run("DELETE FROM items", &[]).is_err());
    assert_eq!(
        open.run("SAVEPOINT a; DELETE FROM items; ROLLBACK TO a", None),
        Err(NotRun::Rollback(32..45))
    );
    assert_eq!(names(&other), "a,b,c");
}

#[test]
fn it_cant_reach_another_file() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let out = folder.0.join("out.db");
    let path = out.to_str().expect("a name").replace('\'', "''");
    // A folder that is there would be taken.
    let there = folder.0.to_str().expect("a name");
    for sql in [
        format!("ATTACH '{path}' AS other"),
        "ATTACH 'out' || '.db' AS other".into(),
        format!("VACUUM INTO '{path}'"),
        format!("PRAGMA temp_store_directory = '{there}'"),
        "PRAGMA query_only = OFF".into(),
        "PRAGMA trusted_schema = ON".into(),
        "PRAGMA writable_schema = ON".into(),
        "PRAGMA locking_mode = EXCLUSIVE".into(),
        format!("PRAGMA data_store_directory = '{there}'"),
        "SELECT load_extension('x')".into(),
    ] {
        assert!(open.run(&sql, None).is_err(), "{sql}");
        // Nothing has written there before.
        let anew = Open::for_sql(&folder.path()).expect("the database");
        assert!(anew.run(&sql, None).is_err(), "{sql}");
    }
    assert!(!out.exists());
    assert!(
        open.connection.run("DELETE FROM items", &[]).is_err(),
        "it still doesn't write by itself"
    );
    // What needs a database of its own for a moment goes on.
    assert_eq!(open.run("VACUUM", None).map(|outcome| outcome.result), Ok(None));
    assert_eq!(names(&other), "a,b,c");
}

#[test]
fn a_copy_is_made_before_it_writes_and_only_then() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let copy = folder.0.join("copy.db");
    open.run("SELECT 1", Some(&copy)).expect("run");
    assert!(!copy.exists());
    open.run("DELETE FROM items", Some(&copy)).expect("run");
    let copied = Connection::open(&copy, glint_win::sqlite::Access::Read).expect("the copy");
    assert_eq!(names(&copied), "a,b,c");
}

/// What says that nobody waits for `open` any more.
fn stop_of(open: &Open) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    open.stop_with(stop.clone());
    stop
}

fn stopped(ran: &Result<Outcome, NotRun>) -> bool {
    matches!(
        ran,
        Err(NotRun::Refused(Refused {
            kind: Kind::Stopped,
            ..
        }))
    )
}

#[test]
fn it_stops_wherever_it_is_and_nothing_is_written() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let copy = folder.0.join("copy.db");
    // Before the copy, before a transaction, and between two statements.
    stop_of(&open).store(true, Ordering::Relaxed);
    assert!(stopped(&open.run("DELETE FROM items", Some(&copy))));
    assert!(!copy.exists());
    assert!(stopped(&open.run("DELETE FROM items", None)));
    assert!(stopped(&open.run("SELECT 1; SELECT 2", None)));
    // While it waits for the lock of another program.
    let stop = stop_of(&open);
    run(&other, &["BEGIN IMMEDIATE"]);
    let stopping = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    let since = Instant::now();
    assert!(stopped(&open.run("DELETE FROM items", None)));
    assert!(since.elapsed() < Duration::from_secs(4), "it waited for the lock");
    stopping.join().expect("stopped");
    run(&other, &["COMMIT"]);
    // In the middle of a long script. The last one isn't reached in that time, or stops at the end.
    let stop = stop_of(&open);
    let script = "INSERT INTO log VALUES (1);".repeat(200_000);
    let stopping = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::Relaxed);
    });
    assert!(stopped(&open.run(&script, None)));
    stopping.join().expect("stopped");
    assert_eq!(names(&other), "a,b,c");
    assert_eq!(
        other.rows("SELECT count(*) FROM log", &[]),
        Ok(vec![vec![Value::Integer(0)]])
    );
    stop_of(&open);
    assert!(open.run("DELETE FROM items", None).is_ok());
}

#[test]
fn foreign_keys_are_set_before_and_after_and_not_in_the_middle() {
    let folder = Folder::new();
    let (other, _) = folder.made(&[
        "CREATE TABLE orders(id INTEGER PRIMARY KEY)",
        "CREATE TABLE lines(id INTEGER PRIMARY KEY, of REFERENCES orders ON DELETE CASCADE)",
        "INSERT INTO orders VALUES (1), (2)",
        "INSERT INTO lines VALUES (1, 1), (2, 2)",
    ]);
    let lines = || other.rows("SELECT count(*) FROM lines", &[]).expect("read")[0][0].clone();
    let open = Open::for_sql(&folder.path()).expect("the database");
    let anew = "CREATE TABLE new(id INTEGER PRIMARY KEY); INSERT INTO new SELECT id FROM orders; DROP TABLE orders; \
                ALTER TABLE new RENAME TO orders;";
    // Asked what it does, nothing is set yet.
    let whole = format!("PRAGMA foreign_keys=OFF; BEGIN; {anew} COMMIT; PRAGMA foreign_keys=ON;");
    assert_eq!(open.may_write(&whole), Ok(true));
    let is_on = || {
        open.run("PRAGMA foreign_keys", None)
            .expect("run")
            .result
            .expect("a row")
            .rows
            == [[Value::Integer(1)]]
    };
    assert!(is_on());
    open.run(&whole, None).expect("run");
    assert_eq!(lines(), Value::Integer(2), "they stay where they are");
    assert!(is_on(), "as the end of it says");
    // Where it would do nothing it is refused.
    let middle = format!("INSERT INTO orders VALUES (3); PRAGMA foreign_keys=OFF; {anew}");
    assert_eq!(open.run(&middle, None), Err(NotRun::Links(31..55)));
    assert_eq!(lines(), Value::Integer(2));
    // One that fails leaves it as it was, and by itself it stays.
    let again = "PRAGMA foreign_keys=OFF; INSERT INTO orders VALUES (1)";
    assert!(matches!(open.run(again, None), Err(NotRun::Statement { .. })));
    assert!(is_on());
    // Nor does it stay off after a script that says nothing of it at its end.
    open.run("PRAGMA foreign_keys=OFF; INSERT INTO orders VALUES (9)", None)
        .expect("run");
    assert!(is_on());
    open.run("PRAGMA foreign_keys=OFF", None).expect("run");
    assert!(!is_on());
    open.run("PRAGMA foreign_keys=ON; DELETE FROM orders WHERE id = 1", None)
        .expect("run");
    assert_eq!(lines(), Value::Integer(1));
}

#[test]
fn a_savepoint_that_only_reads_keeps_nobody_out() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    open.run("SAVEPOINT a; SELECT count(*) FROM items", None).expect("run");
    run(&other, &["DELETE FROM items WHERE id = 1"]);
    open.run("DELETE FROM items WHERE id = 2", None).expect("run");
    assert_eq!(names(&other), "c");
}

#[test]
fn a_place_without_a_value_is_no_null() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    for sql in [
        "UPDATE items SET name = :where",
        "SELECT ?",
        "DELETE FROM items WHERE id = 1; SELECT $a",
        "CREATE TABLE new(a); INSERT INTO new VALUES (@a)",
    ] {
        // Before a copy is made.
        assert!(matches!(open.may_write(sql), Err(NotRun::Place(_))), "{sql}");
        assert!(matches!(open.run(sql, None), Err(NotRun::Place(_))), "{sql}");
    }
    // In a text, a name or a comment it is none, and nothing needs one to be explained.
    for sql in [
        "SELECT '?', ':a' -- ?",
        "EXPLAIN QUERY PLAN SELECT * FROM items WHERE id = ?",
    ] {
        assert!(open.run(sql, None).is_ok(), "{sql}");
    }
    assert_eq!(names(&other), "a,b,c");
}

#[test]
fn what_only_tells_something_needs_no_copy() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    for sql in [
        "EXPLAIN DELETE FROM items",
        "EXPLAIN QUERY PLAN UPDATE items SET id = 1",
        "PRAGMA journal_mode",
    ] {
        assert_eq!(open.may_write(sql), Ok(false), "{sql}");
        let outcome = open.run(sql, None).expect(sql);
        assert!(outcome.result.is_some() && outcome.changed.is_none(), "{sql}");
    }
    for sql in ["PRAGMA optimize", "PRAGMA user_version = 7"] {
        assert_eq!(open.may_write(sql), Ok(true), "{sql}");
        // The copy that was made leads back.
        assert!(open.run(sql, None).expect(sql).changed.is_some(), "{sql}");
    }
}

#[test]
fn a_private_one_is_private_wherever_it_is_opened() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let room = |open: &Open| open.connection.rows("PRAGMA temp_store", &[]).expect("read")[0][0].clone();
    assert_eq!(room(&open), Value::Integer(0));
    open.keep_private().expect("set");
    assert_eq!(room(&open), Value::Integer(2));
    assert_eq!(room(&open.to_write().expect("open")), Value::Integer(2));
    for sql in [
        "PRAGMA temp_store = FILE",
        "SELECT 1; PRAGMA main.temp_store(1)",
        "EXPLAIN PRAGMA temp_store = 1",
    ] {
        assert!(open.run(sql, None).is_err(), "{sql}");
        assert_eq!(room(&open), Value::Integer(2), "{sql}");
    }
}

#[test]
fn a_transaction_by_itself_isnt_said_to_be_done() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    for sql in ["BEGIN", "COMMIT;", "BEGIN; END"] {
        assert!(matches!(open.may_write(sql), Err(NotRun::Transaction(_))), "{sql}");
        assert!(matches!(open.run(sql, None), Err(NotRun::Transaction(_))), "{sql}");
    }
}

#[test]
fn rows_that_go_with_others_are_told() {
    let folder = Folder::new();
    let (_other, _) = folder.made(&[
        "CREATE TABLE orders(id INTEGER PRIMARY KEY)",
        "CREATE TABLE lines(of REFERENCES orders ON DELETE CASCADE)",
        "INSERT INTO orders VALUES (1), (2)",
        "INSERT INTO lines VALUES (1), (1), (2)",
    ]);
    let open = Open::for_sql(&folder.path()).expect("the database");
    let told = |sql| {
        let outcome = open.run(sql, None).expect("run");
        (outcome.changed, outcome.besides)
    };
    assert_eq!(told("DELETE FROM orders WHERE id = 1"), (Some(1), 2));
    assert_eq!(told("DROP TABLE orders"), (Some(2), 0));
}

#[test]
fn a_script_that_begins_with_settings_runs() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let script = "\u{feff}PRAGMA synchronous = OFF; PRAGMA cache_size = 500; PRAGMA foreign_keys = OFF; BEGIN; \
                  CREATE TRIGGER t AFTER INSERT ON items BEGIN SELECT 1; END; DELETE FROM items WHERE id = 1; COMMIT; \
                  PRAGMA foreign_keys = ON;";
    let outcome = open.run(script, None).expect("run");
    assert_eq!(outcome.changed, Some(1));
    assert_eq!(names(&other), "b,c");
    let trigger = "\u{feff}CREATE TRIGGER u AFTER INSERT ON items BEGIN SELECT 1; END";
    assert!(open.run(trigger, None).is_ok());
}

#[test]
fn what_is_large_is_cut_and_a_file_that_cant_be_written_is_read() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let large =
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 8) SELECT zeroblob(50000000) FROM n";
    let result = open.run(large, None).expect("run").result.expect("rows");
    assert_eq!((result.rows.len(), result.is_cut), (6, true));
    drop((other, open));
    let mut may = std::fs::metadata(folder.path()).expect("the file").permissions();
    may.set_readonly(true);
    std::fs::set_permissions(folder.path(), may.clone()).expect("set");
    let open = Open::for_sql(&folder.path()).expect("the database");
    assert!(open.run("SELECT * FROM items", None).is_ok());
    assert!(open.run("DELETE FROM items", None).is_err());
    drop(open);
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "it is Windows' own mark, and the test's file"
    )]
    may.set_readonly(false);
    std::fs::set_permissions(folder.path(), may).expect("set");
}

/// Stops `open` in a moment, while something else is done with it.
fn stop_soon(open: &Open) -> std::thread::JoinHandle<()> {
    let stop = stop_of(open);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
    })
}

#[test]
fn it_stops_while_another_program_reads() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    for sql in [
        "UPDATE items SET name = name || '!'",
        "PRAGMA user_version = 5",
        "VACUUM",
    ] {
        // As long as it reads, nothing can be written into the file, and only the end of the transaction needs that.
        let mut reading = other.prepare("SELECT * FROM items").expect("prepared");
        assert_eq!(reading.step(), Ok(true));
        let stopping = stop_soon(&open);
        let since = Instant::now();
        assert!(stopped(&open.run(sql, None)), "{sql}");
        assert!(since.elapsed() < Duration::from_secs(4), "{sql}");
        stopping.join().expect("stopped");
        drop(reading);
        assert_eq!(names(&other), "a,b,c");
        assert_eq!(
            other.rows("PRAGMA user_version", &[]),
            Ok(vec![vec![Value::Integer(0)]])
        );
        // And one that isn't stopped waits for it.
        stop_of(&open);
    }
    // The one that waits looks at the file again and again.
    other.wait_for_locks(Duration::from_secs(4));
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            let open = Open::for_sql(&folder.path()).expect("the database");
            open.run("DELETE FROM items WHERE id = 1", None).map(|ran| ran.changed)
        });
        std::thread::sleep(Duration::from_millis(400));
        other.run("COMMIT", &[]).expect("unlocked");
        assert_eq!(waits.join().expect("run"), Ok(Some(1)));
    });
}

#[test]
fn what_cant_be_taken_back_is_run_by_itself() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let mode = |connection: &Connection| {
        // It only looks again once something is read.
        names(connection);
        text_of(&connection.rows("PRAGMA journal_mode", &[]).expect("read")[0][0])
    };
    for sql in [
        "PRAGMA journal_mode = WAL; UPDATE items SET id = id + 10; CREATE TABLE items(a)",
        "DELETE FROM items; VACUUM",
        "PRAGMA synchronous = OFF; VACUUM",
    ] {
        assert!(matches!(open.may_write(sql), Err(NotRun::Alone(_))), "{sql}");
        assert!(matches!(open.run(sql, None), Err(NotRun::Alone(_))), "{sql}");
    }
    assert_eq!((mode(&other), names(&other)), ("delete".into(), "a,b,c".into()));
    open.run("PRAGMA journal_mode = WAL", None).expect("run");
    assert_eq!(mode(&other), "wal");
    // Going back needs the database for itself.
    let back = "PRAGMA journal_mode = DELETE";
    assert!(matches!(open.run(back, None), Err(NotRun::InUse(_))));
    drop(other);
    open.run(back, None).expect("run");
}

#[test]
fn settings_of_a_script_that_fails_dont_stay() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let value = |name: &str| open.connection.rows(&format!("PRAGMA {name}"), &[]).expect("read")[0][0].clone();
    let names = [
        "ignore_check_constraints",
        "recursive_triggers",
        "synchronous",
        "cache_size",
    ];
    let before: Vec<_> = names.iter().map(|name| value(name)).collect();
    let set = "PRAGMA synchronous = 0; PRAGMA ignore_check_constraints = 1; PRAGMA recursive_triggers = 1; \
               PRAGMA cache_size = 77; UPDATE items SET name = 'x' WHERE id = 1;";
    assert!(
        open.run(&format!("{set} INSERT INTO items VALUES (1, 'y')"), None)
            .is_err()
    );
    assert_eq!(names.iter().map(|name| value(name)).collect::<Vec<_>>(), before);
    open.run(set, None).expect("run");
    let after = [1, 1, 0, 77].map(Value::Integer);
    assert_eq!(names.iter().map(|name| value(name)).collect::<Vec<_>>(), after);
}

#[test]
fn foreign_keys_that_are_only_looked_at_in_the_end_may_be_broken_meanwhile() {
    let folder = Folder::new();
    let (other, _) = folder.made(&[
        "CREATE TABLE orders(id INTEGER PRIMARY KEY)",
        "CREATE TABLE lines(of REFERENCES orders)",
    ]);
    let open = Open::for_sql(&folder.path()).expect("the database");
    let script = "PRAGMA cache_size = 500; PRAGMA synchronous = OFF; PRAGMA defer_foreign_keys = ON; \
                  INSERT INTO lines VALUES (1); INSERT INTO orders VALUES (1);";
    other.wait_for_locks(Duration::from_secs(4));
    run(&other, &["BEGIN IMMEDIATE"]);
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            let open = Open::for_sql(&folder.path()).expect("the database");
            open.run(script, None).map(|ran| ran.changed)
        });
        std::thread::sleep(Duration::from_millis(400));
        run(&other, &["COMMIT"]);
        assert_eq!(waits.join().expect("run"), Ok(Some(2)));
    });
    // Asked to explain it, `SQLite` would set it.
    assert_eq!(open.may_write("EXPLAIN PRAGMA foreign_keys = OFF"), Ok(false));
    assert_eq!(
        open.connection.rows("PRAGMA foreign_keys", &[]),
        Ok(vec![vec![Value::Integer(1)]])
    );
}
