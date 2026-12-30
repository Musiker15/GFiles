use super::*;
use std::ops::ControlFlow;

fn asked(conditions: &[(Option<usize>, Test, &str)], sort: Option<(usize, bool)>) -> Asked {
    let conditions = conditions
        .iter()
        .map(|(column, test, value)| Condition {
            column: *column,
            test: *test,
            value: (*value).into(),
        })
        .collect();
    Asked { conditions, sort }
}

#[test]
fn what_is_in_the_cells_keeps_its_type_and_long_ones_are_cut() {
    let folder = Folder::new();
    let long = "ü".repeat(SHORT + 1);
    let (other, open) = folder.made(&["CREATE TABLE t(a, b)"]);
    for value in [
        Value::Null,
        Value::Integer(7),
        Value::Real(7.0),
        Value::Text("7".into()),
        Value::Text(String::new()),
        Value::Text(long.clone()),
        Value::Blob(vec![1; 70_000], 70_000),
    ] {
        other.run("INSERT INTO t VALUES (?, 'x')", &[value]).expect("a row");
    }
    let t = table(&open, "t");
    let Page::Keys(keys) = open.page(&t, &Asked::default(), 0).expect("a page") else {
        panic!("they have keys");
    };
    let rows = open.cells(&t, &keys).expect("the cells");
    let firsts: Vec<_> = rows
        .into_iter()
        .map(|row| {
            let cell = row.expect("a row").swap_remove(0);
            (cell.content, cell.is_whole)
        })
        .collect();
    let expected = [
        (Content::Null, true),
        (Content::Integer(7), true),
        (Content::Real(7.0), true),
        (Content::Text("7".into()), true),
        (Content::Text(String::new()), true),
        (Content::Text("ü".repeat(SHORT)), false),
        (Content::Blob(70_000), false),
    ];
    assert_eq!(firsts, expected);
    // The whole of one is read when it is looked at.
    let mut wholes = Vec::new();
    let which = Which::Keys(keys.part(4..7));
    let read = open.whole(&t, &which, &[0], |row| {
        wholes.push(row.with_bytes(0, <[u8]>::to_vec));
        ControlFlow::Continue(())
    });
    assert_eq!(read, Ok(()));
    assert_eq!(wholes, [Vec::new(), long.into_bytes(), vec![1; 70_000]]);
}

#[test]
fn rows_without_keys_are_read_whole_by_their_places() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(a, b)",
        "INSERT INTO t VALUES (3, 'x'), (1, 'a' || char(9) || 'b'), (2, NULL), (9, x'00ff')",
        "CREATE VIEW v AS SELECT * FROM t",
    ]);
    let v = table(&open, "v");
    let which = Which::Places {
        asked: asked(&[(Some(0), Test::Less, "9")], Some((0, true))),
        places: 1..3,
    };
    assert_eq!(open.copied(&v, &which, &[0, 1], false), Ok("2\t\r\n1\t\"a\tb\"".into()));
    let all = Which::Places {
        asked: Asked::default(),
        places: 3..4,
    };
    assert_eq!(open.copied(&v, &all, &[1], false), Ok("X'00FF'".into()));
    assert_eq!(open.copied(&v, &all, &[1, 0], true), Ok("b\ta\r\nX'00FF'\t9".into()));
}

#[test]
fn rows_are_sorted_by_the_database_and_the_same_ones_keep_their_order() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(a INTEGER, b TEXT)",
        "INSERT INTO t VALUES (10, 'x'), (9, 'y'), (NULL, 'z'), (10, 'w')",
    ]);
    let t = table(&open, "t");
    let sorted = |sort| shown(&open, &t, &asked(&[], sort));
    assert_eq!(sorted(None), ["10|x", "9|y", "NULL|z", "10|w"]);
    assert_eq!(sorted(Some((0, false))), ["NULL|z", "9|y", "10|x", "10|w"]);
    assert_eq!(sorted(Some((0, true))), ["10|x", "10|w", "9|y", "NULL|z"]);
}

#[test]
fn a_table_without_numbers_goes_by_its_key() {
    let folder = Folder::new();
    let (other, open) = folder.made(&[
        "CREATE TABLE t(name TEXT COLLATE NOCASE, part BLOB, n, PRIMARY KEY (part, name)) WITHOUT ROWID",
        "INSERT INTO t VALUES ('b', x'01', 1), ('A', x'01', 2), ('a', x'00', 3)",
    ]);
    let t = table(&open, "t");
    assert_eq!(shown(&open, &t, &Asked::default()), ["a|[1]|3", "A|[1]|2", "b|[1]|1"]);
    let Page::Keys(keys) = open.page(&t, &Asked::default(), 0).expect("a page") else {
        panic!("they have keys");
    };
    // Another program takes one away before it is read.
    run(&other, &["DELETE FROM t WHERE n = 2"]);
    let rows = open.cells(&t, &keys).expect("the cells");
    assert_eq!(
        rows.iter().map(Option::is_some).collect::<Vec<_>>(),
        [true, false, true]
    );
}

#[test]
fn every_test_of_a_filter_takes_the_rows_it_says() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(id INTEGER PRIMARY KEY, city TEXT, n INTEGER, free)",
        "INSERT INTO t VALUES
            (1, 'Mannheim', 5, 5),
            (2, 'MÜNCHEN', 50, '5'),
            (3, '100%', NULL, x'35'),
            (4, NULL, -1, 'five'),
            (5, '05', 7, 5.5)",
    ]);
    let t = table(&open, "t");
    let ids = |column: Option<usize>, test: Test, value: &str| -> String {
        let asked = asked(&[(column, test, value)], None);
        let rows = shown(&open, &t, &asked);
        let counted = open.count(&t, &asked.conditions).expect("a count");
        assert_eq!(counted, rows.len() as u64);
        rows.iter()
            .map(|row| row.split('|').next().unwrap_or_default())
            .collect()
    };
    let (city, n, free) = (Some(1), Some(2), Some(3));
    assert_eq!(ids(city, Test::Contains, "mann"), "1");
    assert_eq!(ids(city, Test::Contains, "ü"), "2");
    assert_eq!(
        ids(city, Test::Contains, "%"),
        "3",
        "a sign of LIKE is a letter like others"
    );
    assert_eq!(
        ids(city, Test::ContainsNot, "m"),
        "345",
        "what is NULL doesn't contain it"
    );
    assert_eq!(ids(city, Test::Begins, "m"), "12");
    assert_eq!(ids(city, Test::Ends, "heim"), "1");
    assert_eq!(ids(city, Test::Is, "5"), "", "a text isn't the number it looks like");
    assert_eq!(ids(city, Test::IsNot, "05"), "1234");
    assert_eq!(ids(n, Test::Is, "5"), "1");
    assert_eq!(ids(free, Test::Is, "5"), "12", "a column of any type has both");
    assert_eq!(ids(n, Test::More, "5"), "25");
    assert_eq!(ids(n, Test::Less, "5"), "4");
    assert_eq!(ids(free, Test::More, "5"), "5", "texts aren't more than a number");
    assert_eq!(ids(city, Test::More, "a"), "", "large letters come before small ones");
    assert_eq!(ids(city, Test::IsNull, ""), "4");
    assert_eq!(ids(n, Test::IsNotNull, ""), "1245");
    assert_eq!(ids(None, Test::Contains, "5"), "125", "bytes aren't searched");
    assert_eq!(ids(None, Test::Contains, "' OR 1 --"), "");
    assert_eq!(ids(None, Test::Sql, "n > 5 -- and more"), "25");
    let refused = open.count(&t, &asked(&[(None, Test::Sql, "nonsense =")], None).conditions);
    assert_eq!(refused.expect_err("no condition").kind, Kind::Other);
    let both = asked(&[(city, Test::Contains, "m"), (n, Test::More, "5")], None);
    assert_eq!(shown(&open, &t, &both).len(), 1);
}

#[test]
fn a_condition_in_sql_changes_nothing() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&["CREATE TABLE t(a)", "INSERT INTO t VALUES (1)"]);
    let t = table(&open, "t");
    let tried = asked(&[(None, Test::Sql, "1); DELETE FROM t; --")], None);
    let _ = open.count(&t, &tried.conditions);
    assert_eq!(open.count(&t, &[]), Ok(1));
}

#[test]
fn a_page_ends_where_the_next_begins() {
    let folder = Folder::new();
    let fill = "INSERT INTO t(b) WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100001)
        SELECT 'same' FROM n";
    let (_other, open) = folder.made(&[
        "CREATE TABLE t(a INTEGER PRIMARY KEY, b)",
        fill,
        "CREATE VIEW v AS SELECT * FROM t",
    ]);
    let t = table(&open, "t");
    let by_b = asked(&[], Some((1, true)));
    let page = |table: &Table, at| open.page(table, &by_b, at).expect("a page");
    let (first, second) = (page(&t, 0), page(&t, 1));
    assert_eq!((first.len(), second.len(), page(&t, 2).len()), (PAGE, 1, 0));
    assert_eq!(second, Page::Keys(Keys::Numbers(vec![100_001])));
    // A view gives what is in its rows at once, and fewer of them.
    let v = table(&open, "v");
    assert_eq!(page(&v, 0).len(), PAGE_WITHOUT_KEYS);
    assert_eq!(open.count(&v, &[]), Ok(100_001));
}
