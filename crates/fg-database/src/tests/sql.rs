//! SQL that someone has written: what it gives, what it may do, and that it is all of it or nothing.

use super::*;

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
            changed: None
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
    assert_eq!((outcome.changed, outcome.result), (Some(3), None));
    assert_eq!(names(&other), "b!,c!");
    let outcome = open
        .run("INSERT INTO items(name) VALUES ('d'), ('e') RETURNING id", None)
        .expect("run");
    assert_eq!(outcome.changed, Some(2));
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
    for sql in [
        format!("ATTACH '{path}' AS other"),
        "ATTACH 'out' || '.db' AS other".into(),
        format!("VACUUM INTO '{path}'"),
        format!("PRAGMA temp_store_directory = '{path}'"),
        "PRAGMA query_only = OFF".into(),
        "PRAGMA trusted_schema = ON".into(),
        "SELECT load_extension('x')".into(),
    ] {
        assert!(open.run(&sql, None).is_err(), "{sql}");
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
