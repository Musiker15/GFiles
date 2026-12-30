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
    let unseen = changes.of(&table.name).expect("the changes").unseen();
    let rows: Vec<_> = unseen.into_iter().map(|key| (key, None)).collect();
    let digests = open.digests_as_seen(table, &rows).expect("read");
    let keys = rows.into_iter().map(|(key, _)| key);
    changes.saw(
        &table.name,
        keys.zip(digests.into_iter().map(|digest| digest.expect("a row"))),
    );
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

/// What others have written, that keeps `changes` to `tables` from being written over `over`.
fn conflicts(open: &Open, changes: &Changes, tables: &[Table], over: &[Conflict]) -> Vec<Conflict> {
    let how = How {
        over: over.to_vec(),
        ..How::default()
    };
    match open.write(changes, tables, &how) {
        Err(NotWritten::Conflicts(conflicts)) => conflicts,
        other => panic!("{other:?}"),
    }
}

/// Writes `changes` to `table`, also over what others have written.
fn write_over(open: &Open, changes: &Changes, table: &Table, over: Vec<Conflict>) {
    let how = How { over, ..How::default() };
    assert_eq!(open.write(changes, std::slice::from_ref(table), &how), Ok(()));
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
    run(
        &other,
        &[
            "UPDATE people SET age = 11 WHERE id = 1",
            "UPDATE people SET name = 'theirs' WHERE id = 2",
            "UPDATE people SET age = 31 WHERE id = 3",
        ],
    );
    let tables = std::slice::from_ref(&people);
    let mut told = conflicts(&open, &changes, tables, &[]);
    told.sort_by_key(|conflict| rows.iter().position(|row| *row == conflict.row));
    let what: Vec<_> = told
        .iter()
        .map(|conflict| (&conflict.row, conflict.cell.clone(), conflict.is_deletion))
        .collect();
    let theirs = Some((1, text("theirs"), text("too")));
    assert_eq!(
        what,
        [
            (&rows[0], None, false),
            (&rows[1], theirs, false),
            (&rows[2], None, true)
        ]
    );
    assert_eq!(
        shown(&open, &people, &Asked::default()),
        ["1|a|11|NULL", "2|theirs|20|NULL", "3|c|31|NULL"]
    );
    // What they write while someone thinks about it is asked about too.
    run(&other, &["UPDATE people SET name = 'again' WHERE id = 2"]);
    let more = conflicts(&open, &changes, tables, &told);
    assert_eq!(more.len(), 1);
    assert_eq!(more[0].cell, Some((1, text("again"), text("too"))));
    told.extend(more);
    write_over(&open, &changes, &people, told);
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
    let told = conflicts(&open, &changes, std::slice::from_ref(&people), &[]);
    assert!(told.len() == 1 && told[0].now.is_none());
    write_over(&open, &changes, &people, told);
    assert_eq!(shown(&open, &people, &Asked::default()), ["3|c|30|NULL"]);
}

#[test]
fn another_row_with_the_same_number_isnt_taken_for_it() {
    let folder = Folder::new();
    let (other, open) = folder.made(&[
        "CREATE TABLE a(id INTEGER PRIMARY KEY, name, paid)",
        "INSERT INTO a VALUES (1, 'Meier', 0), (2, 'Schulz', 0)",
        "CREATE TABLE b(name, paid)",
        "INSERT INTO b VALUES ('x', 0), ('y', 0), ('z', 0)",
    ]);
    let tables = [table(&open, "a"), table(&open, "b")];
    let mut changes = Changes::default();
    change(&open, &mut changes, &tables[0], (1, 2), Value::Integer(1));
    change(&open, &mut changes, &tables[1], (1, 1), Value::Integer(1));
    run(
        &other,
        &[
            "DELETE FROM a WHERE id = 2",
            "INSERT INTO a(name, paid) VALUES ('Abel', 0)",
            "DELETE FROM b WHERE name = 'x'",
            // It counts the rows anew.
            "VACUUM",
        ],
    );
    let told = conflicts(&open, &changes, &tables, &[]);
    assert_eq!(told.len(), 2);
    assert!(
        told.iter()
            .all(|conflict| conflict.cell.is_none() && conflict.now.is_some())
    );
    // The same goes for one that was another already when it was clicked, as the window showed what was there before.
    let a = &tables[0];
    let two = Key(vec![Value::Integer(2)]);
    let seen = |name: &str| {
        let cells = [Value::Integer(2), text(name), Value::Integer(0)];
        let cells = cells.map(|value| Cell::of(&Value::Null, value)).to_vec();
        let digests = open.digests_as_seen(a, &[(two.clone(), Some(cells))]);
        digests.expect("read")[0].expect("a row")
    };
    for (name, is_there) in [("Abel", true), ("Schulz", false)] {
        let mut changes = Changes::default();
        changes.delete("a", vec![(RowId::There(two.clone()), seen(name))]);
        assert_eq!(write(&open, &changes, a).is_ok(), is_there, "{name}");
        if is_there {
            run(&other, &["INSERT INTO a VALUES (2, 'Abel', 0)"]);
        }
    }
}

#[test]
fn what_gives_way_to_others_is_only_what_they_changed() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    change(&open, &mut changes, &people, (0, 2), Value::Integer(11));
    change(&open, &mut changes, &people, (1, 1), text("too"));
    delete(&open, &mut changes, &people, 2);
    run(
        &other,
        &[
            "UPDATE people SET name = 'theirs' WHERE id < 2",
            "UPDATE people SET name = 'other' WHERE id = 2",
            "UPDATE people SET age = 31 WHERE id = 3",
        ],
    );
    let told = conflicts(&open, &changes, std::slice::from_ref(&people), &[]);
    let before = changes.clone();
    changes.give_way(&told);
    assert_eq!(changes.count(), 1);
    assert_eq!(write(&open, &changes, &people), Ok(()));
    assert_eq!(
        shown(&open, &people, &Asked::default()),
        ["1|theirs|11|NULL", "2|other|20|NULL", "3|c|31|NULL"]
    );
    // It is one step.
    changes.undo();
    assert_eq!(changes.count(), before.count());
}

#[test]
fn rows_that_wait_for_each_other_are_written_whatever_the_order() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE a_orders(id INTEGER PRIMARY KEY, name)",
        "CREATE TABLE b_lines(id INTEGER PRIMARY KEY, of INT REFERENCES a_orders(id), place INT UNIQUE)",
        "INSERT INTO a_orders VALUES (1, 'one'), (2, 'two')",
        "INSERT INTO b_lines VALUES (1, 1, 1), (2, 2, 2), (3, 2, 3), (4, 2, 4)",
    ]);
    let tables = [table(&open, "a_orders"), table(&open, "b_lines")];
    let [orders, lines] = &tables;
    let mut changes = Changes::default();
    // An order with its line, and one that a line moves to, which is added last.
    delete(&open, &mut changes, orders, 0);
    delete(&open, &mut changes, lines, 0);
    changes.edit("a_orders", Vec::new(), vec![BTreeMap::from([(0, Value::Integer(9))])]);
    change(&open, &mut changes, lines, (1, 1), Value::Integer(9));
    // Each place is only free once the next line has moved on.
    for (at, place) in [(1, 3), (2, 4), (3, 5)] {
        change(&open, &mut changes, lines, (at, 2), Value::Integer(place));
    }
    assert_eq!(open.write(&changes, &tables, &How::default()), Ok(()));
    assert_eq!(shown(&open, orders, &Asked::default()), ["2|two", "9|NULL"]);
    assert_eq!(shown(&open, lines, &Asked::default()), ["2|9|3", "3|2|4", "4|2|5"]);
    // What can't be is still named.
    let mut changes = Changes::default();
    delete(&open, &mut changes, orders, 0);
    let two = RowId::There(key(&open, orders, 0));
    assert!(matches!(
        open.write(&changes, &tables, &How::default()),
        Err(NotWritten::Row { row, .. }) if row == two
    ));
}

#[test]
fn a_long_row_of_places_moves_on_in_a_moment() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(id INTEGER PRIMARY KEY, place INT UNIQUE)",
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000) INSERT INTO t SELECT i, i FROM n",
    ]);
    let t = table(&open, "t");
    let mut changes = Changes::default();
    let sets = (0..3000).map(|at| Set {
        row: RowId::There(Key(vec![Value::Integer(at + 1)])),
        column: 1,
        before: Value::Integer(at + 1),
        now: Value::Integer(at + 2),
    });
    changes.edit("t", sets.collect(), Vec::new());
    let unseen = changes.of("t").expect("the changes").unseen();
    let digests = open.digests(&t, &unseen).expect("read").into_iter();
    changes.saw(
        "t",
        unseen.into_iter().zip(digests.map(|digest| digest.expect("a row"))),
    );
    assert_eq!(write(&open, &changes, &t), Ok(()));
}

#[test]
fn a_rule_of_the_table_doesnt_cost_another_row() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(id INTEGER PRIMARY KEY, mail UNIQUE ON CONFLICT REPLACE, name UNIQUE ON CONFLICT ROLLBACK)",
        "INSERT INTO t VALUES (1, 'a', 'x'), (2, 'b', 'y')",
    ]);
    let t = table(&open, "t");
    for (column, value) in [(1, "b"), (2, "y")] {
        let mut changes = Changes::default();
        change(&open, &mut changes, &t, (0, column), text(value));
        assert!(matches!(write(&open, &changes, &t), Err(NotWritten::Row { .. })));
        let mut changes = Changes::default();
        changes.edit("t", Vec::new(), vec![BTreeMap::from([(column, text(value))])]);
        assert!(matches!(write(&open, &changes, &t), Err(NotWritten::Row { .. })));
    }
    assert_eq!(shown(&open, &t, &Asked::default()), ["1|a|x", "2|b|y"]);
}

#[test]
fn a_trigger_that_keeps_a_row_or_ends_it_all_is_told() {
    for (of, does) in [
        ("DELETE", "IGNORE"),
        ("UPDATE", "IGNORE"),
        ("INSERT", "IGNORE"),
        ("DELETE", "ROLLBACK, 'no'"),
        ("UPDATE", "ROLLBACK, 'no'"),
    ] {
        let folder = Folder::new();
        let trigger = format!("CREATE TRIGGER keeps BEFORE {of} ON t WHEN 1 BEGIN SELECT RAISE({does}); END");
        let (_other, open) = folder.made(&[
            "CREATE TABLE t(id INTEGER PRIMARY KEY, a)",
            "INSERT INTO t VALUES (1, 'a'), (2, 'b'), (3, 'c')",
            "CREATE TABLE u(id INTEGER PRIMARY KEY, a)",
            "INSERT INTO u VALUES (1, 'a')",
            &trigger,
        ]);
        let tables = [table(&open, "t"), table(&open, "u")];
        let mut changes = Changes::default();
        match of {
            "DELETE" => delete(&open, &mut changes, &tables[0], 1),
            "UPDATE" => change(&open, &mut changes, &tables[0], (1, 1), text("z")),
            _ => {
                changes.edit("t", Vec::new(), vec![BTreeMap::new()]);
            }
        }
        // It would be written by itself if the transaction were over without anyone knowing.
        change(&open, &mut changes, &tables[1], (0, 1), text("z"));
        let written = open.write(&changes, &tables, &How::default());
        assert!(
            matches!(written, Err(NotWritten::Row { .. })),
            "{of} {does}: {written:?}"
        );
        assert_eq!(shown(&open, &tables[0], &Asked::default()), ["1|a", "2|b", "3|c"]);
        assert_eq!(shown(&open, &tables[1], &Asked::default()), ["1|a"], "{of} {does}");
    }
}

#[test]
fn a_line_that_goes_with_its_order_is_no_trouble() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE a(id INTEGER PRIMARY KEY)",
        "CREATE TABLE b(id INTEGER PRIMARY KEY, a REFERENCES a(id) ON DELETE CASCADE, n)",
        "INSERT INTO a VALUES (1), (2)",
        "INSERT INTO b VALUES (1, 1, 'x'), (2, 2, 'y')",
    ]);
    let tables = [table(&open, "a"), table(&open, "b")];
    let mut changes = Changes::default();
    delete(&open, &mut changes, &tables[0], 0);
    change(&open, &mut changes, &tables[1], (0, 2), text("z"));
    change(&open, &mut changes, &tables[1], (1, 2), text("z"));
    assert_eq!(open.write(&changes, &tables, &How::default()), Ok(()));
    assert_eq!(shown(&open, &tables[1], &Asked::default()), ["2|2|z"]);
}

#[test]
fn a_line_that_was_moved_doesnt_go_with_its_old_order() {
    for to in [2, 3] {
        let folder = Folder::new();
        let (_other, open) = folder.made(&[
            "CREATE TABLE a(id INTEGER PRIMARY KEY)",
            "CREATE TABLE b(id INTEGER PRIMARY KEY, a REFERENCES a(id) ON DELETE CASCADE)",
            "INSERT INTO a VALUES (1), (2)",
            "INSERT INTO b VALUES (7, 1), (8, 1)",
        ]);
        let tables = [table(&open, "a"), table(&open, "b")];
        let mut changes = Changes::default();
        delete(&open, &mut changes, &tables[0], 0);
        change(&open, &mut changes, &tables[1], (0, 1), Value::Integer(to));
        changes.edit("a", Vec::new(), vec![BTreeMap::from([(0, Value::Integer(3))])]);
        assert_eq!(open.write(&changes, &tables, &How::default()), Ok(()));
        assert_eq!(shown(&open, &tables[1], &Asked::default()), [format!("7|{to}")]);
        assert_eq!(shown(&open, &tables[0], &Asked::default()), ["2", "3"]);
    }
}

#[test]
fn a_change_isnt_lost_when_its_row_gets_another_key() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE a(id INTEGER PRIMARY KEY, code UNIQUE)",
        "CREATE TABLE b(a REFERENCES a(id) ON UPDATE CASCADE, p, n, PRIMARY KEY(a, p)) WITHOUT ROWID",
        "CREATE TABLE c(code REFERENCES a(code) ON UPDATE CASCADE, p, n, PRIMARY KEY(code, p)) WITHOUT ROWID",
        "INSERT INTO a VALUES (1, 'x')",
        "INSERT INTO b VALUES (1, 1, 'old')",
        "INSERT INTO c VALUES ('x', 1, 'old')",
    ]);
    let tables = ["a", "b", "c"].map(|name| table(&open, name));
    let mut changes = Changes::default();
    change(&open, &mut changes, &tables[0], (0, 0), Value::Integer(9));
    change(&open, &mut changes, &tables[1], (0, 2), text("new"));
    assert_eq!(open.write(&changes, &tables, &How::default()), Ok(()));
    assert_eq!(shown(&open, &tables[1], &Asked::default()), ["9|1|new"]);
    // Where that can't be seen from the changes, nothing is written, and it is told.
    let mut changes = Changes::default();
    change(&open, &mut changes, &tables[0], (0, 1), text("y"));
    change(&open, &mut changes, &tables[2], (0, 2), text("new"));
    let written = open.write(&changes, &tables, &How::default());
    assert!(matches!(written, Err(NotWritten::Row { .. })), "{written:?}");
    assert_eq!(shown(&open, &tables[2], &Asked::default()), ["x|1|old"]);
    assert_eq!(shown(&open, &tables[0], &Asked::default()), ["9|x"]);
}

#[test]
fn a_row_that_is_tried_again_is_there_once() {
    let folder = Folder::new();
    // The lines are written first, as their table's name comes first.
    let (_other, open) = folder.made(&[
        "CREATE TABLE lines(id INTEGER PRIMARY KEY, of)",
        "CREATE TABLE orders(id INTEGER PRIMARY KEY)",
        // Unlike other ways to refuse a row, this one leaves it there.
        "CREATE TRIGGER needs AFTER INSERT ON lines WHEN NOT EXISTS (SELECT 1 FROM orders WHERE id = NEW.of) \
         BEGIN SELECT RAISE(FAIL, 'no such order'); END",
    ]);
    let tables = [table(&open, "lines"), table(&open, "orders")];
    let mut changes = Changes::default();
    changes.edit("lines", Vec::new(), vec![BTreeMap::from([(1, Value::Integer(5))])]);
    changes.edit("orders", Vec::new(), vec![BTreeMap::from([(0, Value::Integer(5))])]);
    assert_eq!(open.write(&changes, &tables, &How::default()), Ok(()));
    assert_eq!(shown(&open, &tables[0], &Asked::default()), ["1|5"]);
}

#[test]
fn what_gives_way_is_all_of_a_row_that_is_another_one() {
    let folder = Folder::new();
    let (other, open) = folder.made(&[
        "CREATE TABLE a(id INTEGER PRIMARY KEY, name, paid, city, twice AS (paid * 2))",
        "INSERT INTO a VALUES (1, 'Meier', 0, 'Mainz'), (2, 'Schulz', 0, 'Mainz')",
    ]);
    let a = table(&open, "a");
    let mut changes = Changes::default();
    change(&open, &mut changes, &a, (0, 1), text("Meyer"));
    change(&open, &mut changes, &a, (0, 2), Value::Integer(1));
    change(&open, &mut changes, &a, (1, 1), text("Schulze"));
    change(&open, &mut changes, &a, (1, 2), Value::Integer(1));
    run(
        &other,
        &[
            // What is worked out from a cell is no other thing in the row.
            "UPDATE a SET paid = 5 WHERE id = 1",
            "DELETE FROM a WHERE id = 2",
            "INSERT INTO a VALUES (2, 'Abel', 0, 'Worms')",
        ],
    );
    let told = conflicts(&open, &changes, std::slice::from_ref(&a), &[]);
    let of = |id| {
        let row = RowId::There(Key(vec![Value::Integer(id)]));
        let cells = told.iter().filter(|conflict| conflict.row == row);
        cells
            .map(|conflict| conflict.cell.as_ref().map(|cell| cell.0))
            .collect::<Vec<_>>()
    };
    assert_eq!((of(1), of(2)), (vec![Some(2)], vec![Some(1), None]));
    changes.give_way(&told);
    assert_eq!(write(&open, &changes, &a), Ok(()));
    let rows = ["1|Meyer|5|Mainz|10", "2|Abel|0|Worms|0"];
    assert_eq!(shown(&open, &a, &Asked::default()), rows);
}

#[test]
fn a_row_of_which_nothing_is_known_is_asked_about() {
    let folder = Folder::new();
    let (_other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    let set = Set {
        row: RowId::There(key(&open, &people, 0)),
        column: 2,
        before: open
            .row(&people, &key(&open, &people, 0), &[2])
            .expect("read")
            .expect("a row")
            .remove(0),
        now: Value::Integer(99),
    };
    changes.edit("people", vec![set], Vec::new());
    assert_eq!(conflicts(&open, &changes, std::slice::from_ref(&people), &[]).len(), 1);
}

#[test]
fn names_that_mean_something_else_in_sql_are_only_names() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE \"a\"\"b.\u{fc} ;\"(rowid, \"x\"\"y\")",
        "INSERT INTO \"a\"\"b.\u{fc} ;\" VALUES (3, 'a'), (1, 'b'), (2, 'c')",
    ]);
    let t = table(&open, "a\"b.\u{fc} ;");
    let mut changes = Changes::default();
    change(&open, &mut changes, &t, (0, 1), text("A"));
    delete(&open, &mut changes, &t, 1);
    changes.edit(&t.name, Vec::new(), vec![BTreeMap::from([(1, text("new"))])]);
    assert_eq!(write(&open, &changes, &t), Ok(()));
    assert_eq!(shown(&open, &t, &Asked::default()), ["3|A", "2|c", "NULL|new"]);
}

#[test]
fn a_file_that_cant_be_written_to_isnt_the_rows_fault() {
    let folder = Folder::new();
    let (other, open) = folder.made(PEOPLE);
    let people = table(&open, "people");
    let mut changes = Changes::default();
    change(&open, &mut changes, &people, (0, 1), text("mine"));
    drop(other);
    let path = open.path().to_path_buf();
    let set = |is_read_only| {
        let mut allowed = std::fs::metadata(&path).expect("the file").permissions();
        allowed.set_readonly(is_read_only);
        std::fs::set_permissions(&path, allowed).expect("set");
    };
    set(true);
    let written = write(&open, &changes, &people);
    set(false);
    assert!(
        matches!(&written, Err(NotWritten::Refused(refused)) if refused.kind == Kind::ReadOnly),
        "{written:?}"
    );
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
