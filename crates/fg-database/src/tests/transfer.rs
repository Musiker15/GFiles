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
    assert_eq!(
        fields,
        [
            ("Nr", "INTEGER", false),
            ("Betrag", "REAL", true),
            ("PLZ", "TEXT", false),
            ("Name", "TEXT", false),
            ("c5", "TEXT", false),
            ("name 2", "TEXT", false),
            ("c7", "TEXT", false),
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
        ("1e3", "REAL"),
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
        (at, field.has_comma, column)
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
    let count = open.import(text, &import(text, "it's new", None), Some(&copy));
    assert_eq!(count, Ok(2));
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
    assert!(open.import("a\nb", &import("a\nb", "log", None), None).is_err());
}

#[test]
fn a_row_that_doesnt_fit_keeps_out_all_of_them() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let items = table(&open, "items");
    let text = "id,name\n7,x\n8,y\n1,z";
    let refused = open.import(text, &import(text, "", Some(items.clone())), None);
    let Err(NotImported::Row(4, refused)) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(refused.kind, Kind::Rule);
    assert_eq!(all(&other, "SELECT * FROM items").len(), 3);
    let text = "id,name\n7,x\n8,y";
    let wanted = import(text, "", Some(items));
    assert_eq!(open.import(text, &wanted, None), Ok(2));
    assert_eq!(all(&other, "SELECT * FROM log").len(), 5, "the triggers have run");
    run(&other, &["ALTER TABLE items ADD COLUMN more"]);
    let anew = open.import(text, &wanted, None);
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
    assert_eq!(open.import(csv, &wanted, None), Ok(4));
    assert_eq!(all(&other, "SELECT * FROM two"), all(&other, "SELECT * FROM one"));
}

#[test]
fn it_stops_while_it_reads_and_writes() {
    let folder = Folder::new();
    let (other, open) = made(&folder);
    let stop = Arc::new(AtomicBool::new(true));
    open.stop_with(stop);
    let mut out = Vec::new();
    let written = open.export(&table(&open, "items"), &Asked::default(), Format::Csv, &mut out);
    assert!(written.is_err_and(|error| error.is_stopped()));
    let text = "a\nb";
    assert!(open.import(text, &import(text, "new", None), None).is_err());
    let drop = Alter::DropTrigger("added".into());
    assert!(open.alter(&drop, None, false).is_err());
    assert!(open.compact(None).is_err());
    assert_eq!(
        all(&other, "SELECT * FROM sqlite_schema WHERE name IN ('new', 'added')").len(),
        1
    );
}
