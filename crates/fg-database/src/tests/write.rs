//! What is written, what isn't, and that it is all of it or nothing.

use super::*;
use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

const PEOPLE: &[&str] = &[
    "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, age INT CHECK (age > 0), since DEFAULT 'now')",
    "INSERT INTO people VALUES (1, 'a', 10, NULL), (2, 'b', 20, NULL), (3, 'c', 30, NULL)",
];

/// The rows of the first page, with their keys.
fn keys(open: &Open, table: &Table) -> Keys {
    match open.page(table, &Asked::default(), 0).expect("a page") {
        Page::Keys(keys) => keys,
        Page::Cells(_) => panic!("no keys"),
    }
}

fn key(open: &Open, table: &Table, at: usize) -> Key {
    keys(open, table).get(at).expect("a row")
}

/// Changes the cell at `column` of the row at `at` as the window does.
fn change(open: &Open, changes: &mut Changes, table: &Table, (at, column): (usize, usize), now: Value) {
    let key = key(open, table, at);
    let before = open
        .row(table, &key, &[column])
        .expect("read")
        .expect("a row")
        .remove(0);
    let set = Set {
        row: RowId::There(key),
        column,
        before,
        now,
    };
    changes.edit(&table.name, vec![set], Vec::new());
}

fn delete(open: &Open, changes: &mut Changes, table: &Table, at: usize) {
    let key = key(open, table, at);
    let digest = open.digests(table, std::slice::from_ref(&key)).expect("read")[0].expect("a row");
    changes.delete(&table.name, vec![(RowId::There(key), digest)]);
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

/// Writes `changes` to `table`, and over nobody.
///
/// # Errors
///
/// As [`Open::write`].
fn write(open: &Open, changes: &Changes, table: &Table) -> Result<(), NotWritten> {
    open.write(changes, std::slice::from_ref(table), &How::default())
}

#[test]
fn cells_rows_and_new_rows_are_written_together() {
    for journal in ["DELETE", "WAL"] {
        let folder = Folder::new();
        let (_other, open) = folder.made(&[&[&*format!("PRAGMA journal_mode = {journal}")], PEOPLE].concat());
        let people = table(&open, "people");
        let version = open.version().expect("a version");
        let mut changes = Changes::default();
        delete(&open, &mut changes, &people, 0);
        change(&open, &mut changes, &people, (1, 1), text("B"));
        change(&open, &mut changes, &people, (1, 2), Value::Null);
        // The name of the row that goes is free again.
        let new = BTreeMap::from([(1, text("a")), (2, Value::Integer(5))]);
        changes.edit("people", Vec::new(), vec![new]);
        assert_eq!(write(&open, &changes, &people), Ok(()), "{journal}");
        assert_eq!(
            shown(&open, &people, &Asked::default()),
            ["2|B|NULL|NULL", "3|c|30|NULL", "4|a|5|now"],
            "{journal}"
        );
        assert_ne!(open.version(), Ok(version), "the window hears of it as of anyone's");
    }
}

#[test]
fn a_row_that_breaks_a_rule_keeps_all_of_it_from_being_written() {
    let folder = Folder::new();
    let (_other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    for (at, now, says) in [
        ((2, 1), text("a"), "UNIQUE constraint failed: people.name"),
        ((2, 1), Value::Null, "NOT NULL constraint failed: people.name"),
        ((2, 2), Value::Integer(-1), "CHECK constraint failed: age > 0"),
    ] {
        let mut changes = Changes::default();
        delete(&open, &mut changes, &people, 1);
        change(&open, &mut changes, &people, at, now);
        let row = RowId::There(key(&open, &people, 2));
        match write(&open, &changes, &people) {
            Err(NotWritten::Row { row: bad, refused, .. }) => {
                assert_eq!((bad, refused.kind, refused.says.as_str()), (row, Kind::Rule, says));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            shown(&open, &people, &Asked::default()),
            ["1|a|10|NULL", "2|b|20|NULL", "3|c|30|NULL"],
            "{says}"
        );
    }
    let mut changes = Changes::default();
    let new = changes.edit("people", Vec::new(), vec![BTreeMap::new()]).remove(0);
    let refused = write(&open, &changes, &people);
    assert!(matches!(refused, Err(NotWritten::Row { row, .. }) if row == new));
}

#[test]
fn rows_that_depend_on_each_other_are_kept_together() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE a(id INTEGER PRIMARY KEY)",
        "CREATE TABLE b(id INTEGER PRIMARY KEY, a REFERENCES a(id) DEFERRABLE INITIALLY DEFERRED)",
        "INSERT INTO a VALUES (1), (2)",
        "INSERT INTO b VALUES (1, 1)",
    ]);
    let (a, b) = (table(&open, "a"), table(&open, "b"));
    let mut changes = Changes::default();
    delete(&open, &mut changes, &a, 0);
    // It only shows at the end of the transaction.
    match open.write(&changes, &[a.clone(), b.clone()], &How::default()) {
        Err(NotWritten::Refused(refused)) => assert_eq!(refused.kind, Kind::Rule),
        other => panic!("{other:?}"),
    }
    assert_eq!(shown(&open, &a, &Asked::default()), ["1", "2"]);
    change(&open, &mut changes, &b, (0, 1), Value::Integer(2));
    assert_eq!(open.write(&changes, &[a.clone(), b], &How::default()), Ok(()));
    assert_eq!(shown(&open, &a, &Asked::default()), ["2"]);
}

#[test]
fn what_others_have_changed_isnt_written_over() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    change(&open, &mut changes, &people, (1, 1), text("too"));
    delete(&open, &mut changes, &people, 2);
    let rows: Vec<RowId> = (0..3).map(|at| RowId::There(key(&open, &people, at))).collect();
    // Another column of the same row is nobody's loss.
    run(&other, &["UPDATE people SET age = 11 WHERE id = 1"]);
    run(
        &other,
        &[
            "UPDATE people SET name = 'theirs' WHERE id = 2",
            "UPDATE people SET age = 31 WHERE id = 3",
        ],
    );
    let Err(NotWritten::Conflicts(mut conflicts)) = write(&open, &changes, &people) else {
        panic!("it was written over");
    };
    conflicts.sort_by_key(|conflict| rows.iter().position(|row| *row == conflict.row));
    let of = |at: usize, cell| Conflict {
        table: "people".into(),
        row: rows[at].clone(),
        cell,
        is_gone: false,
    };
    assert_eq!(conflicts, [of(1, Some((1, text("theirs"), text("too")))), of(2, None)]);
    assert_eq!(
        shown(&open, &people, &Asked::default()),
        ["1|a|11|NULL", "2|theirs|20|NULL", "3|c|31|NULL"]
    );
    let how = How {
        is_over_others: true,
        ..How::default()
    };
    assert_eq!(open.write(&changes, std::slice::from_ref(&people), &how), Ok(()));
    assert_eq!(
        shown(&open, &people, &Asked::default()),
        ["1|mine|11|NULL", "2|too|20|NULL"]
    );
}

#[test]
fn a_row_that_others_deleted_is_told_and_doesnt_come_back() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    delete(&open, &mut changes, &people, 1);
    run(&other, &["DELETE FROM people WHERE id < 3"]);
    match write(&open, &changes, &people) {
        Err(NotWritten::Conflicts(conflicts)) => assert!(conflicts.len() == 1 && conflicts[0].is_gone),
        other => panic!("{other:?}"),
    }
    let how = How {
        is_over_others: true,
        ..How::default()
    };
    assert_eq!(open.write(&changes, std::slice::from_ref(&people), &how), Ok(()));
    assert_eq!(shown(&open, &people, &Asked::default()), ["3|c|30|NULL"]);
}

#[test]
fn a_table_that_is_another_one_now_isnt_written_to() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    run(&other, &["ALTER TABLE people RENAME COLUMN name TO title"]);
    assert_eq!(
        write(&open, &changes, &people),
        Err(NotWritten::Structure("people".into()))
    );
}

#[test]
fn a_lock_is_waited_for() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    let (locked, is_locked) = mpsc::channel();
    let busy = std::thread::spawn(move || {
        run(&other, &["BEGIN IMMEDIATE", "UPDATE people SET age = 1 WHERE id = 3"]);
        locked.send(()).expect("someone waits");
        std::thread::sleep(Duration::from_millis(300));
        run(&other, &["COMMIT"]);
    });
    is_locked.recv().expect("locked");
    assert_eq!(write(&open, &changes, &people), Ok(()));
    busy.join().expect("done");
    let expected = ["1|mine|10|NULL", "2|b|20|NULL", "3|c|1|NULL"];
    assert_eq!(shown(&open, &people, &Asked::default()), expected);
}

#[test]
fn a_copy_is_made_first_and_leads_back() {
    for journal in ["DELETE", "WAL"] {
        let folder = Folder::new();
        let (other, open) = folder.made(&[&[&*format!("PRAGMA journal_mode = {journal}")], PEOPLE].concat());
        let people = table(&open, "people");
        let copy = folder.0.join("the copy.db");
        let mut changes = Changes::default();
        change(&open, &mut changes, &people, (0, 1), text("mine"));
        let how = How {
            copy: Some(copy.clone()),
            ..How::default()
        };
        assert_eq!(open.write(&changes, std::slice::from_ref(&people), &how), Ok(()));
        let before = ["1|a|10|NULL", "2|b|20|NULL", "3|c|30|NULL"];
        let copied = Open::new(&copy).expect("the copy");
        assert_eq!(shown(&copied, &people, &Asked::default()), before, "{journal}");
        drop(copied);
        assert_eq!(open.back_to(&copy), Ok(()));
        assert_eq!(shown(&open, &people, &Asked::default()), before, "{journal}");
        // The program that has it open goes on with it.
        run(&other, &["UPDATE people SET age = 12 WHERE id = 1"]);
        assert_eq!(shown(&open, &people, &Asked::default())[0], "1|a|12|NULL");
        // There is one already, which isn't written over, and then nothing else is either.
        assert!(matches!(
            open.write(&changes, std::slice::from_ref(&people), &how),
            Err(NotWritten::NoCopy(_))
        ));
        assert!(copy.exists(), "and it stays");
        assert_eq!(shown(&open, &people, &Asked::default())[0], "1|a|12|NULL");
    }
}

#[test]
fn rows_are_copied_with_what_is_to_become_of_them() {
    let folder = Folder::new();
    let (_other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    assert_eq!(people.number_column(), Some(0));
    let lines = [
        Line::There(key(&open, &people, 1), BTreeMap::from([(2, Value::Null)])),
        Line::There(Key(vec![Value::Integer(99)]), BTreeMap::new()),
        Line::New(BTreeMap::from([(1, text("new"))])),
    ];
    let rows = open.lines(&people, &lines, &[1, 2, 3]).expect("read");
    assert_eq!(
        rows,
        [
            vec![Some(text("b")), Some(Value::Null), Some(Value::Null)],
            vec![Some(text("new")), None, None]
        ]
    );
    let copied = open.copied_lines(&people, &lines, &[2, 1], true);
    assert_eq!(copied, Ok("age\tname\r\n\tb\r\n\tnew".into()));
}

#[test]
fn rows_without_numbers_are_told_by_their_keys_which_can_change() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(a TEXT, b, c AS (a || b), PRIMARY KEY (a, b)) WITHOUT ROWID",
        "INSERT INTO t VALUES ('x', 1), ('x', '1'), ('y', x'00')",
    ]);
    let t = table(&open, "t");
    let mut changes = Changes::default();
    change(&open, &mut changes, &t, (1, 0), text("z"));
    delete(&open, &mut changes, &t, 2);
    assert_eq!(write(&open, &changes, &t), Ok(()));
    assert_eq!(shown(&open, &t, &Asked::default()), ["x|1|x1", "z|1|z1"]);
}
