//! Rows that go into a file and come out of one: what is read is what was there, and all of it or nothing.

use super::*;
use glint_model::delimited::Delimiter;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const SHOP: &[&str] = &[
    "CREATE TABLE items(id INTEGER PRIMARY KEY, name TEXT UNIQUE, price REAL, twice AS (price * 2), raw BLOB) -- end",
    "CREATE INDEX by_price ON items(price)",
    "CREATE TABLE log(what)",
    "CREATE TRIGGER added AFTER INSERT ON items BEGIN INSERT INTO log VALUES (new.name); END",
    "INSERT INTO items VALUES (1, 'it''s; \"a\", b', 1.0, NULL), (2, 'ä\r\nö', 9e999, X'00FF'), (3, NULL, -0.5, 'a' || char(0) || 'b')",
    "CREATE VIEW dear AS SELECT name, price FROM items WHERE price > 0",
];

fn made(folder: &Folder) -> (Connection, Open) {
    let (other, _) = folder.made(SHOP);
    (other, Open::for_sql(&folder.path()).expect("the database"))
}

fn all(connection: &Connection, sql: &str) -> Vec<Vec<Value>> {
    connection.rows(sql, &[]).expect(sql)
}

fn exported(open: &Open, name: &str, asked: &Asked, format: Format) -> (usize, String) {
    let mut out = Vec::new();
    let count = open.export(&table(open, name), asked, format, &mut out);
    let count = count.expect("written");
    (count, String::from_utf8(out).expect("a text"))
}

#[test]
fn a_table_as_csv_and_json_has_what_is_in_it() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let (count, csv) = exported(&open, "items", &Asked::default(), Format::Csv);
    assert_eq!(count, 3);
    assert_eq!(
        csv,
        "\u{feff}id,name,price,twice,raw\r\n1,\"it's; \"\"a\"\", b\",1.0,2.0,\r\n\
         2,\"ä\r\nö\",9e999,9e999,X'00FF'\r\n3,,-0.5,-1.0,a\0b\r\n"
    );
    let (_, json) = exported(&open, "items", &Asked::default(), Format::Json);
    let json: serde_json::Value = serde_json::from_str(&json).expect("JSON");
    assert_eq!(json[0]["name"], "it's; \"a\", b");
    assert_eq!(json[1]["price"], serde_json::Value::Null);
    assert_eq!((&json[2]["id"], &json[2]["raw"]), (&3.into(), &"a\0b".into()));
    assert_eq!(exported(&open, "log", &Asked::default(), Format::Json).0, 3);
}

#[test]
fn only_the_rows_that_are_asked_for_are_written() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let asked = Asked {
        conditions: vec![Condition {
            column: Some(0),
            test: Test::More,
            value: "1".into(),
        }],
        sort: Some((0, true)),
    };
    let (count, csv) = exported(&open, "items", &asked, Format::Csv);
    assert_eq!(count, 2);
    assert!(csv.find("\r\n3,").expect("the third") < csv.find("\r\n2,").expect("the second"));
    let (_, sql) = exported(&open, "items", &asked, Format::Sql);
    // What isn't all of the table brings no trigger along.
    assert!(!sql.contains("TRIGGER") && sql.contains("CREATE TABLE"), "{sql}");
}

#[test]
fn sql_makes_the_same_table_again() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let (_, sql) = exported(&open, "items", &Asked::default(), Format::Sql);
    let (_, log) = exported(&open, "log", &Asked::default(), Format::Sql);
    let (_, view) = exported(&open, "dear", &Asked::default(), Format::Sql);
    let there = Folder::new();
    Open::make(&there.path()).expect("made");
    let again = Open::for_sql(&there.path()).expect("the database");
    for sql in [&log, &sql, &view] {
        again.run(sql, None).expect(sql);
    }
    let everything = "SELECT *, typeof(raw), typeof(price) FROM items";
    assert_eq!(all(&again.connection, everything), all(&other, everything));
    assert_eq!(all(&again.connection, "SELECT * FROM dear").len(), 2);
    // The trigger comes after the rows, or each would be in the log twice.
    assert_eq!(all(&again.connection, "SELECT * FROM log").len(), 3);
    let made = |open: &Open| open.structure("items").expect("read");
    assert_eq!(made(&again), made(&open));
}

#[test]
fn a_result_is_written_with_a_name_for_each_column() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    let outcome = open.run("SELECT 1 AS a, 'x' AS A, name FROM items WHERE id = 1", None);
    let rows = outcome.expect("run").result.expect("rows");
    let written = |format| {
        let mut out = Vec::new();
        assert_eq!(rows.export("mine", format, &mut out).expect("written"), 1);
        String::from_utf8(out).expect("a text")
    };
    assert_eq!(
        written(Format::Json),
        "[\n  {\"a\": 1, \"A 2\": \"x\", \"name\": \"it's; \\\"a\\\", b\"}\n]\n"
    );
    open.run(&written(Format::Sql), None).expect("run");
    assert_eq!(
        all(&open.connection, "SELECT \"A 2\" FROM mine"),
        [[Value::Text("x".into())]]
    );
}

#[test]
fn it_is_seen_what_is_in_a_text() {
    let text = "\"Nr\";Betrag;PLZ;Name;;name\n1;1.234,50;01234;Ä;2026-01-01;x\n\n2;-3,5;68535;;;\n3;;;;;;more";
    let seen = preview(text, None, None).expect("records");
    assert_eq!(
        (seen.delimiter, seen.has_names, seen.rows),
        (Delimiter::Semicolon, true, 3)
    );
    let fields: Vec<_> = seen
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.declared, field.has_comma))
        .collect();
    // The comma is before the decimals wherever there is a semicolon between the fields.
    assert_eq!(
        fields,
        [
            ("Nr", "INTEGER", true),
            ("Betrag", "REAL", true),
            ("PLZ", "TEXT", true),
            ("Name", "TEXT", true),
            ("c5", "TEXT", true),
            ("name 2", "TEXT", true),
            ("c7", "TEXT", true),
        ]
    );
    assert_eq!(seen.fields[1].sample, ["1.234,50", "-3,5", ""]);
    // Numbers aren't names, and one line alone is a row.
    assert!(!preview("1,2\n3,4", None, None).expect("records").has_names);
    assert!(!preview("a,b", None, None).expect("a record").has_names);
    assert!(preview("a,b\nc,d", None, Some(false)).is_some_and(|seen| seen.rows == 2));
    assert_eq!(preview(" \n", None, None), None);
    for (text, declared) in [
        ("+49123", "TEXT"),
        ("9223372036854775808", "TEXT"),
        ("1.2345678901234567", "TEXT"),
        ("-0", "TEXT"),
        ("0.5", "REAL"),
        ("1e3", "TEXT"),
        ("1E5", "TEXT"),
        ("1.5e3", "REAL"),
        ("1e+3", "REAL"),
        ("1234567890123456\n0.5", "TEXT"),
        ("inf", "TEXT"),
        ("9007199254740993", "INTEGER"),
    ] {
        let seen = preview(text, Some(Delimiter::Comma), Some(false)).expect("a record");
        assert_eq!(seen.fields[0].declared, declared, "{text}");
    }
}

fn import(text: &str, name: &str, table: Option<Table>) -> Import {
    let seen = preview(text, None, None).expect("records");
    let fields = seen.fields.iter().enumerate().map(|(at, field)| {
        let declared = table
            .as_ref()
            .map_or_else(|| field.declared.to_owned(), |table| table.columns[at].declared.clone());
        let column = NewColumn {
            name: field.name.clone(),
            declared,
            ..NewColumn::default()
        };
        Taken {
            at,
            has_comma: field.has_comma,
            is_unclear: field.is_unclear,
            column,
        }
    });
    Import {
        delimiter: seen.delimiter,
        has_names: seen.has_names,
        fields: fields.collect(),
        table: table.map(Box::new),
        name: name.into(),
    }
}

#[test]
fn a_new_table_has_all_of_the_file() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let text = "id;sum;plz;when\r\n1;1.234,5;01234;\"a\r\nb\"\r\n2;;;\r\n";
    let copy = folder.0.join("copy.db");
    let count = open.import(text, &import(text, "it's new", None), Some(&copy), false);
    assert_eq!(count, Ok(Imported { read: 2, added: 2 }));
    assert!(copy.exists());
    let text = |text: &str| Value::Text(text.into());
    assert_eq!(
        all(&other, "SELECT * FROM \"it's new\""),
        [
            vec![Value::Integer(1), Value::Real(1234.5), text("01234"), text("a\r\nb")],
            vec![Value::Integer(2), Value::Null, Value::Null, Value::Null],
        ]
    );
    // Nothing is read into one of that name by mistake.
    assert!(open.import("a\nb", &import("a\nb", "log", None), None, false).is_err());
}

#[test]
fn a_row_that_doesnt_fit_keeps_out_all_of_them() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let items = table(&open, "items");
    let text = "id,name\n7,x\n8,y\n1,z";
    let refused = open.import(text, &import(text, "", Some(items.clone())), None, false);
    let Err(NotImported::Row(4, refused)) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(refused.kind, Kind::Rule);
    assert_eq!(all(&other, "SELECT * FROM items").len(), 3);
    let text = "id,name\n7,x\n8,y";
    let wanted = import(text, "", Some(items));
    assert_eq!(
        open.import(text, &wanted, None, false),
        Ok(Imported { read: 2, added: 2 })
    );
    assert_eq!(all(&other, "SELECT * FROM log").len(), 5, "the triggers have run");
    run(&other, &["ALTER TABLE items ADD COLUMN more"]);
    let anew = open.import(text, &wanted, None, false);
    assert_eq!(
        anew,
        Err(NotImported::NotAltered(NotAltered::Structure("items".into())))
    );
}

#[test]
fn what_was_written_as_csv_comes_back() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE one(a TEXT)",
            "INSERT INTO one VALUES (' x '), (NULL), ('007'), ('X''00''')",
        ],
    );
    let (_, csv) = exported(&open, "one", &Asked::default(), Format::Csv);
    let csv = csv.trim_start_matches('\u{feff}');
    let wanted = import(csv, "two", None);
    assert_eq!(
        open.import(csv, &wanted, None, false),
        Ok(Imported { read: 4, added: 4 })
    );
    assert_eq!(all(&other, "SELECT * FROM two"), all(&other, "SELECT * FROM one"));
}

#[test]
fn it_stops_while_it_reads_and_writes() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let added = open.structure("items").expect("read").triggers.remove(0);
    let items = table(&open, "items");
    open.stop_with(Arc::new(AtomicBool::new(true)));
    let mut out = Vec::new();
    let written = open.export(&items, &Asked::default(), Format::Csv, &mut out);
    assert!(written.is_err_and(|error| error.is_stopped()));
    let text = "a\nb";
    assert!(open.import(text, &import(text, "new", None), None, false).is_err());
    let drop = Alter::DropTrigger(added);
    assert!(open.alter(&drop, None, false).is_err());
    assert!(open.compact(None).is_err());
    assert_eq!(
        all(&other, "SELECT * FROM sqlite_schema WHERE name IN ('new', 'added')").len(),
        1
    );
}

/// What the columns of a table are counts, and not what the file looks like.
#[test]
fn a_table_that_is_there_gets_values_of_its_types() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &["CREATE TABLE sums(label TEXT, sum REAL, much DECIMAL(10, 2), raw)"],
    );
    let text = "label;sum;much;raw\nX'41';1.234,50;2,5;X'41'\n12;3;4;x";
    let mut wanted = import(text, "", Some(table(&open, "sums")));
    for taken in &mut wanted.fields {
        taken.column.declared = String::new();
    }
    let done = open.import(text, &wanted, None, false);
    assert_eq!(done, Ok(Imported { read: 2, added: 2 }));
    let text = |text: &str| Value::Text(text.into());
    assert_eq!(
        all(&other, "SELECT * FROM sums"),
        [
            vec![
                text("X'41'"),
                Value::Real(1234.5),
                Value::Real(2.5),
                Value::Blob(vec![0x41], 1)
            ],
            vec![text("12"), Value::Real(3.0), Value::Integer(4), text("x")],
        ]
    );
}

#[test]
fn values_that_a_column_would_change_are_told_first() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(&other, &["CREATE TABLE numbers(n INTEGER)"]);
    let text = "n\n007\n12345678901234567890\n5\n1234567890123456";
    let wanted = import(text, "", Some(table(&open, "numbers")));
    let differs = NotAltered::Differs {
        count: 2,
        example: ("007".into(), "7".into()),
    };
    assert_eq!(
        open.import(text, &wanted, None, false),
        Err(NotImported::NotAltered(differs))
    );
    assert_eq!(all(&other, "SELECT * FROM numbers"), [[Value::Null; 0]; 0]);
    let done = open.import(text, &wanted, None, true);
    assert_eq!(done, Ok(Imported { read: 4, added: 4 }));
}

/// `1,234` is a little more than one here, and more than a thousand there.
#[test]
fn what_can_be_read_in_two_ways_is_no_number_by_itself() {
    let seen = |text: &str, delimiter| {
        let seen = preview(text, Some(delimiter), Some(false)).expect("records");
        let field = &seen.fields[0];
        (field.declared, field.has_comma, field.is_unclear)
    };
    assert_eq!(seen("1,234\n12,500", Delimiter::Semicolon), ("TEXT", true, true));
    assert_eq!(seen("1.234\n12.500", Delimiter::Semicolon), ("TEXT", true, true));
    assert_eq!(seen("1,234\n12,5", Delimiter::Semicolon), ("REAL", true, false));
    assert_eq!(seen("\"1,234\"", Delimiter::Comma), ("TEXT", false, true));
    // Between commas a point is before the decimals.
    assert_eq!(seen("1.234\n12.500", Delimiter::Comma), ("REAL", false, false));
    assert_eq!(seen("0,125\n0,250", Delimiter::Semicolon), ("REAL", true, false));
    // Text out of a spreadsheet has the comma or the point of its country.
    assert_eq!(seen("1.234\n12.500", Delimiter::Tab), ("TEXT", false, true));
    assert_eq!(seen("1.234\n12.5", Delimiter::Tab), ("REAL", false, false));
    // The others say it, whatever a word among them is.
    assert_eq!(seen("0.125\n1.234\nn/a", Delimiter::Semicolon), ("TEXT", false, false));
    assert_eq!(seen("\"1,234\"\n\"2,5\"\nn/a", Delimiter::Comma), ("TEXT", true, false));
    assert_eq!(seen("\"1,234.50\"", Delimiter::Comma), ("REAL", false, false));
    // One of each kind says nothing.
    assert_eq!(seen("0.125\n2,5\n1.234", Delimiter::Semicolon), ("TEXT", true, true));
}

#[test]
fn a_word_among_numbers_doesnt_change_them() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    for (text, expected) in [
        (
            "v;w\n0.125;a\n1.234;b\n12.5;c\nn/a;d",
            ["0.125", "1.234", "12.5", "n/a"],
        ),
        (
            "v,w\n\"1,234\",a\n\"2,5\",b\nn/a,c\n7,d",
            ["1.234", "2.5", "n/a", "7.0"],
        ),
    ] {
        run(&other, &["DROP TABLE IF EXISTS mixed", "CREATE TABLE mixed(v REAL, w)"]);
        let wanted = import(text, "", Some(table(&open, "mixed")));
        open.import(text, &wanted, None, false).expect("read");
        let values = all(&other, "SELECT CAST(v AS TEXT) FROM mixed");
        assert_eq!(values, expected.map(|value| [Value::Text(value.into())]));
    }
    // Where nothing says which it is, it is asked.
    let text = "v;w\n1.234;a\nn/a;b";
    let wanted = import(text, "", Some(table(&open, "mixed")));
    let differs = NotAltered::Differs {
        count: 1,
        example: ("1.234".into(), "1234".into()),
    };
    assert_eq!(
        open.import(text, &wanted, None, false),
        Err(NotImported::NotAltered(differs))
    );
}

/// `SQLite` makes numbers of texts for every type that it doesn't know.
#[test]
fn a_type_that_isnt_one_is_asked_about_too() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    for (declared, is_asked) in [
        ("STRING", true),
        ("DATE", true),
        ("TEXT", false),
        ("BLOB", false),
        ("", false),
    ] {
        run(
            &other,
            &[
                "DROP TABLE IF EXISTS odd",
                &format!("CREATE TABLE odd(v {declared}, w)"),
            ],
        );
        let text = "v;w\n007;a\n1E5;b\n2026-01-01;c";
        let wanted = import(text, "", Some(table(&open, "odd")));
        let done = open.import(text, &wanted, None, false);
        if is_asked {
            let differs = NotAltered::Differs {
                count: 2,
                example: ("007".into(), "7".into()),
            };
            assert_eq!(done, Err(NotImported::NotAltered(differs)), "{declared}");
        } else {
            assert_eq!(done, Ok(Imported { read: 3, added: 3 }), "{declared}");
            assert_eq!(all(&other, "SELECT v FROM odd")[0], [Value::Text("007".into())]);
        }
    }
}

/// A full disk isn't the fault of a row.
#[test]
fn a_full_disk_is_said_as_one() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    open.connection.stay_within(false).expect("set");
    let pages = all(&open.connection, "PRAGMA page_count")[0][0].clone();
    let limit = format!("PRAGMA max_page_count = {}", text_of(&pages));
    open.connection.rows(&limit, &[]).expect("set");
    open.connection.stay_within(true).expect("set");
    let text = format!("what,b\n{}", "0123456789,x\n".repeat(5000));
    let mut wanted = import(&text, "", None);
    wanted.fields.truncate(1);
    wanted.table = Some(Box::new(table(&open, "log")));
    let full = open.import(&text, &wanted, None, false);
    assert!(
        matches!(&full, Err(NotImported::NotAltered(NotAltered::Refused(refused))) if refused.kind == Kind::Full),
        "{full:?}"
    );
}

#[test]
fn rows_that_the_table_leaves_out_are_counted() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(&other, &["CREATE TABLE once(a TEXT UNIQUE ON CONFLICT IGNORE)"]);
    let text = "a\nx\ny\nx";
    let wanted = import(text, "", Some(table(&open, "once")));
    let done = open.import(text, &wanted, None, false);
    assert_eq!(done, Ok(Imported { read: 3, added: 2 }));
    assert_eq!(all(&other, "SELECT * FROM once").len(), 2);
}

#[test]
fn the_row_that_doesnt_fit_is_counted_with_the_empty_ones() {
    let folder = Folder::new();
    let (_other, open) = made(&folder);
    for (text, expected) in [
        ("id,name\r\n\r\n7,\"x\r\ny\"\r\n\r\n1,z\r\n", 5),
        ("\nid,name\n7,x\n\n\n1,z", 6),
        ("id,name\r7,x\r\r1,z", 4),
    ] {
        let wanted = import(text, "", Some(table(&open, "items")));
        let refused = open.import(text, &wanted, None, false);
        assert!(
            matches!(refused, Err(NotImported::Row(at, _)) if at == expected),
            "{refused:?} {text:?}"
        );
    }
}

#[test]
fn nothing_is_written_of_a_table_that_is_another_one_now() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE trips(id INTEGER PRIMARY KEY, city)",
            "INSERT INTO trips VALUES (1, 'Köln')",
        ],
    );
    let before = table(&open, "trips");
    run(&other, &["ALTER TABLE trips RENAME COLUMN city TO town"]);
    let mut out = Vec::new();
    let written = open.export(&before, &Asked::default(), Format::Csv, &mut out);
    assert!(matches!(written, Err(NotExported::Structure(name)) if name == "trips"));
    assert_eq!(out, [0; 0]);
    assert!(!open.connection.is_in_transaction());
    // Nor are the names of its columns shown as if they were in its rows.
    assert!(open.cells(&before, &Keys::Numbers(vec![1])).is_err());
    let asked = Asked {
        conditions: vec![Condition {
            column: Some(1),
            test: Test::Is,
            value: "city".into(),
        }],
        sort: None,
    };
    assert!(open.count(&before, &asked.conditions).is_err());
    assert!(open.page(&before, &asked, 0).is_err());
    let sorted = Asked {
        sort: Some((1, false)),
        ..Asked::default()
    };
    assert!(open.page(&before, &sorted, 0).is_err());
}

/// What a database says of itself may be written to do something else where the file is run.
#[test]
fn a_type_or_a_view_brings_no_statement_along() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE t(a \"INT); DROP TABLE items; --\", b VARCHAR(10), c DECIMAL(10, 2), d \"PRIMARY KEY\")",
            "INSERT INTO t VALUES (1, 'x', 2.5, 3)",
            "CREATE VIEW v AS SELECT * FROM t",
        ],
    );
    let mut out = Vec::new();
    let rows = open.run("SELECT * FROM t", None).expect("run").result.expect("rows");
    rows.export("mine", Format::Sql, &mut out).expect("written");
    let sql = String::from_utf8(out).expect("a text");
    assert_eq!(statements(&sql).len(), 5, "{sql}");
    assert!(sql.contains("\"b\" VARCHAR(10), \"c\" DECIMAL(10, 2)"), "{sql}");
    open.run(&sql, None).expect("run");
    assert_eq!(all(&other, "SELECT * FROM items").len(), 3);
    assert_eq!(all(&other, "SELECT * FROM mine"), all(&other, "SELECT * FROM t"));
    assert!(
        !sql.contains("PRIMARY KEY,") && table(&open, "mine").columns[3].key.is_none(),
        "{sql}"
    );
}

#[test]
fn a_text_with_bytes_that_say_nothing_is_the_same_afterwards() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE odd(a TEXT)",
            "INSERT INTO odd VALUES (CAST(X'61FF62' AS TEXT)), ('\u{fffd}')",
        ],
    );
    let (_, sql) = exported(&open, "odd", &Asked::default(), Format::Sql);
    assert!(sql.contains("'\u{fffd}'"), "{sql}");
    run(&other, &["ALTER TABLE odd RENAME TO before"]);
    open.run(&sql, None).expect("run");
    let bytes = |name: &str| all(&other, &format!("SELECT hex(a), typeof(a) FROM {name}"));
    assert_eq!(bytes("odd"), bytes("before"));
}

/// The bytes of a text depend on the encoding of the database.
#[test]
fn a_text_with_a_nul_is_the_same_in_another_encoding() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE nul(a TEXT)",
            "INSERT INTO nul VALUES ('ä''' || char(0) || 'b' || char(0))",
        ],
    );
    let (_, sql) = exported(&open, "nul", &Asked::default(), Format::Sql);
    let there = Folder::new();
    let (there, _) = there.made(&["PRAGMA encoding = 'UTF-16le'", "CREATE TABLE t(a)"]);
    for range in statements(&sql) {
        there.run(sql.get(range).expect("a statement"), &[]).expect("run");
    }
    assert_eq!(all(&there, "SELECT * FROM nul"), [[Value::Text("ä'\0b\0".into())]]);
}

/// Rows that point to others may come before those.
#[test]
fn a_file_of_sql_can_be_run_whatever_order_its_tables_have() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    run(
        &other,
        &[
            "CREATE TABLE notes(of REFERENCES items)",
            "INSERT INTO notes VALUES (1)",
        ],
    );
    let (_, sql) = exported(&open, "notes", &Asked::default(), Format::Sql);
    let there = Folder::new();
    let (there, _) = there.made(&["PRAGMA foreign_keys = ON", "CREATE TABLE items(id INTEGER PRIMARY KEY)"]);
    for range in statements(&sql) {
        there.run(sql.get(range).expect("a statement"), &[]).expect("run");
    }
    assert_eq!(all(&there, "SELECT * FROM notes").len(), 1);
}
