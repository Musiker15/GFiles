//! What a database is made of, seen and changed: nothing but what is asked for is another afterwards.

use super::*;

const SHOP: &[&str] = &[
    "CREATE TABLE people(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL /* as it's said */ COLLATE NOCASE, \
     born VARCHAR(10) DEFAULT 'then, or', CHECK (length(name) > 0))",
    "CREATE UNIQUE INDEX by_name ON people(name, lower(born)) WHERE id > 0",
    "CREATE TABLE orders(id INTEGER PRIMARY KEY, of INTEGER REFERENCES people(id) ON DELETE CASCADE, sum)",
    "CREATE TABLE told(what)",
    "CREATE TRIGGER gone AFTER DELETE ON people BEGIN INSERT INTO told VALUES (old.name); END",
    "CREATE VIEW names AS SELECT name FROM people",
    "INSERT INTO people VALUES (1, 'Ä', '1970'), (2, 'b', '007'), (9, 'c', NULL)",
    "DELETE FROM people WHERE id = 9",
    "INSERT INTO orders VALUES (1, 1, 5), (2, 2, 6)",
    "DELETE FROM told",
];

fn made(folder: &Folder, sql: &[&str]) -> (Connection, Open) {
    let (other, _) = folder.made(sql);
    (other, Open::for_sql(&folder.path()).expect("the database"))
}

/// All that `sql` gives, as text.
fn all(connection: &Connection, sql: &str) -> String {
    let rows = connection.rows(sql, &[]).expect(sql);
    let line = |row: &Vec<Value>| row.iter().map(text_of).collect::<Vec<_>>().join("|");
    rows.iter().map(line).collect::<Vec<_>>().join(";")
}

/// Everything the database is made of but `name`.
fn rest(connection: &Connection, name: &str) -> String {
    all(
        connection,
        &format!("SELECT name, sql FROM sqlite_schema WHERE name <> '{name}' ORDER BY name"),
    )
}

fn boxed(open: &Open, name: &str) -> Box<Table> {
    Box::new(table(open, name))
}

fn column(name: &str, declared: &str) -> NewColumn {
    NewColumn {
        name: name.into(),
        declared: declared.into(),
        ..NewColumn::default()
    }
}

fn change(open: &Open, of: &str, column: &str, to: Option<&str>, anew: Anew) -> Alter {
    Alter::ChangeColumn {
        table: boxed(open, of),
        column: column.into(),
        to: to.map(Into::into),
        anew,
    }
}

/// The first trigger of the table `of`.
fn trigger(open: &Open, of: &str) -> Trigger {
    let triggers = open.structure(of).expect("read").triggers;
    triggers.into_iter().next().expect("a trigger")
}

fn typed_as(declared: &str) -> Anew {
    Anew {
        declared: Some(declared.into()),
        ..Anew::default()
    }
}

#[test]
fn it_says_how_a_table_is_made() {
    let folder = Folder::new();
    let (_other, open) = made(&folder, SHOP);
    let people = open.structure("people").expect("read");
    assert!(people.sql.starts_with("CREATE TABLE people(id INTEGER"));
    let [index] = people.indexes.as_slice() else {
        panic!("{:?}", people.indexes)
    };
    assert_eq!(index.columns, [Some("name".to_owned()), None]);
    assert!(index.is_unique && index.is_partial && index.sql.is_some());
    assert_eq!(people.triggers.len(), 1);
    assert_eq!(people.triggers[0].name, "gone");
    let orders = open.structure("orders").expect("read");
    let link = Link {
        columns: vec![("of".into(), Some("id".into()))],
        table: "people".into(),
        on_update: "NO ACTION".into(),
        on_delete: "CASCADE".into(),
    };
    assert_eq!(orders.links, [link]);
    assert!(open.can_be_made_anew(&table(&open, "people")).expect("read"));
    assert!(!open.can_be_made_anew(&table(&open, "names")).expect("read"));
}

#[test]
fn another_type_leaves_all_else_as_it_was() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let before = rest(&other, "people");
    let copy = folder.0.join("copy.db");
    let anew = Anew {
        declared: Some("TEXT".into()),
        is_required: Some(false),
        default: Some(Some("'now'".into())),
    };
    open.alter(&change(&open, "people", "born", None, anew), Some(&copy), false)
        .expect("changed");
    assert_eq!(rest(&other, "people"), before);
    assert_eq!(all(&other, "SELECT * FROM people"), "1|Ä|1970;2|b|007");
    assert_eq!(
        all(&other, "SELECT * FROM orders"),
        "1|1|5;2|2|6",
        "no row went with the old table"
    );
    assert_eq!(all(&other, "SELECT * FROM told"), "", "and no trigger ran");
    let sql = all(&other, "SELECT sql FROM sqlite_schema WHERE name = 'people'");
    assert!(
        sql.contains("/* as it's said */ COLLATE NOCASE") && sql.contains("born TEXT"),
        "{sql}"
    );
    // A number that was given once isn't given again.
    run(&other, &["INSERT INTO people(name) VALUES ('d')"]);
    assert_eq!(all(&other, "SELECT id, born FROM people WHERE name = 'd'"), "10|now");
    // Foreign keys are looked after again, and nothing can be written by itself.
    assert_eq!(all(&open.connection, "PRAGMA foreign_keys"), "1");
    assert_eq!(all(&open.connection, "PRAGMA legacy_alter_table"), "0");
    assert!(open.connection.run("DELETE FROM people", &[]).is_err());
    let copied = Open::new(&copy).expect("the copy");
    assert!(copied.structure("people").expect("read").sql.contains("VARCHAR(10)"));
}

#[test]
fn values_that_would_be_others_are_told_first() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let sql = "SELECT sql FROM sqlite_schema ORDER BY name";
    let before = all(&other, sql);
    let alter = change(&open, "people", "born", None, typed_as("INTEGER"));
    // `1970` is the same as a number, and `007` isn't.
    let differs = NotAltered::Differs {
        count: 1,
        example: ("007".into(), "7".into()),
    };
    assert_eq!(open.alter(&alter, None, false), Err(differs));
    assert_eq!(all(&other, sql), before);
    assert_eq!(open.alter(&alter, None, true), Ok(()));
    assert_eq!(
        all(&other, "SELECT born, typeof(born) FROM people"),
        "1970|integer;7|integer"
    );
}

#[test]
fn a_rule_that_rows_break_changes_nothing() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    run(&other, &["INSERT INTO people VALUES (3, 'e', NULL)"]);
    let anew = Anew {
        is_required: Some(true),
        ..Anew::default()
    };
    let refused = open.alter(&change(&open, "people", "born", Some("birth"), anew), None, true);
    // It says the name that people know.
    let Err(NotAltered::Refused(Refused { says, .. })) = refused else {
        panic!("{refused:?}")
    };
    assert_eq!(says, "NOT NULL constraint failed: people.birth");
    // The other name is taken back too.
    assert_eq!(all(&other, "SELECT count(born) FROM people"), "2");
}

#[test]
fn a_column_gets_another_name_everywhere() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let alter = change(&open, "people", "name", Some("called"), Anew::default());
    open.alter(&alter, None, false).expect("changed");
    assert_eq!(all(&other, "SELECT * FROM names"), "Ä;b");
    run(&other, &["DELETE FROM people WHERE id = 1"]);
    assert_eq!(all(&other, "SELECT * FROM told"), "Ä");
}

#[test]
fn rows_without_a_number_column_keep_their_numbers() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE plain(a INT, b AS (a * 2))",
            "INSERT INTO plain(rowid, a) VALUES (7, 1), (9, 2)",
            "CREATE TABLE keyed(a TEXT, b INT, c, PRIMARY KEY (a, b)) WITHOUT ROWID",
            "INSERT INTO keyed VALUES ('x', 1, '1'), ('x', 2, 'z')",
            "CREATE TABLE tree(id INTEGER PRIMARY KEY, parent REFERENCES tree(id))",
            "INSERT INTO tree VALUES (1, NULL), (2, 1)",
        ],
    );
    open.alter(&change(&open, "plain", "a", None, typed_as("BIGINT")), None, false)
        .expect("changed");
    assert_eq!(all(&other, "SELECT rowid, a, b FROM plain"), "7|1|2;9|2|4");
    open.alter(&change(&open, "keyed", "c", None, typed_as("NUMERIC")), None, false)
        .expect("changed");
    assert_eq!(all(&other, "SELECT * FROM keyed"), "x|1|1;x|2|z");
    open.alter(&change(&open, "tree", "parent", None, typed_as("INTEGER")), None, false)
        .expect("changed");
    assert_eq!(all(&other, "SELECT * FROM tree"), "1|;2|1");
    assert_eq!(open.structure("tree").expect("read").links[0].table, "tree");
}

#[test]
fn columns_come_and_go() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let add = |column: NewColumn| {
        let table = boxed(&open, "people");
        open.alter(&Alter::AddColumn { table, column }, None, false)
    };
    let required = NewColumn {
        is_required: true,
        default: Some("5".into()),
        ..column("it's \"new\"", "INT")
    };
    assert_eq!(add(required), Ok(()));
    // This is one that `SQLite` doesn't add to a table with rows by itself.
    let when = NewColumn {
        default: Some("CURRENT_DATE".into()),
        ..column("since", "TEXT")
    };
    assert_eq!(add(when), Ok(()));
    assert_eq!(
        all(&other, "SELECT \"it's \"\"new\"\"\", length(since) FROM people"),
        "5|10;5|10"
    );
    let required = NewColumn {
        is_required: true,
        ..column("must", "INT")
    };
    assert!(add(required).is_err(), "there is no value for the rows");
    assert!(add(column("NAME", "")).is_err(), "there is one already");
    let drop = |column: &str| {
        let alter = Alter::DropColumn {
            table: boxed(&open, "people"),
            column: column.into(),
        };
        open.alter(&alter, None, false)
    };
    assert_eq!(drop("since"), Ok(()));
    assert_eq!(drop("it's \"new\""), Ok(()));
    assert!(drop("name").is_err(), "an index and a view need it");
    assert_eq!(all(&other, "SELECT * FROM people"), "1|Ä|1970;2|b|007");
    assert_eq!(all(&other, "SELECT count(*) FROM orders"), "2");
}

#[test]
fn a_table_is_made_renamed_and_deleted() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let key = |name, declared| NewColumn {
        is_key: true,
        ..column(name, declared)
    };
    let new = |name: &str, columns| Alter::NewTable {
        name: name.into(),
        columns,
    };
    open.alter(&new("one", vec![key("id", "INTEGER"), column("a b", "")]), None, false)
        .expect("made");
    open.alter(&new("two", vec![key("a", "TEXT"), key("b", "INTEGER")]), None, false)
        .expect("made");
    assert_eq!(table(&open, "one").number_column(), Some(0));
    assert_eq!(
        all(&other, "SELECT count(*) FROM pragma_table_info('two') WHERE pk > 0"),
        "2"
    );
    let to = "PEOPLE two".to_owned();
    let people = boxed(&open, "people");
    open.alter(&Alter::RenameTable { table: people, to }, None, false)
        .expect("renamed");
    assert_eq!(all(&other, "SELECT * FROM names"), "Ä;b", "the view goes with it");
    let gone = |name: &str| Alter::DropTable(boxed(&open, name));
    open.alter(&gone("names"), None, false).expect("deleted");
    // The rows that go with it are said first.
    assert_eq!(
        open.alter(&gone("PEOPLE two"), None, false),
        Err(NotAltered::Reaches(vec!["orders".into()]))
    );
    assert_eq!(all(&other, "SELECT count(*) FROM orders"), "2");
    open.alter(&gone("PEOPLE two"), None, true).expect("deleted");
    assert_eq!(all(&other, "SELECT count(*) FROM orders"), "0", "as their rule says");
}

#[test]
fn indexes_and_triggers_come_and_go() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let index = |is_unique| Alter::NewIndex {
        name: "by born".into(),
        table: boxed(&open, "people"),
        columns: vec!["born".into(), "id".into()],
        is_unique,
    };
    open.alter(&index(false), None, false).expect("made");
    assert!(
        open.alter(&index(true), None, false).is_err(),
        "there is one of this name"
    );
    assert_eq!(open.structure("people").expect("read").indexes.len(), 2);
    let born = open.structure("people").expect("read").indexes;
    let born = born.into_iter().find(|index| index.name == "by born").expect("it");
    open.alter(&Alter::DropIndex(Box::new(born)), None, false)
        .expect("deleted");
    open.alter(&Alter::DropTrigger(trigger(&open, "people")), None, false)
        .expect("deleted");
    let people = open.structure("people").expect("read");
    assert_eq!((people.indexes.len(), people.triggers.len()), (1, 0));
    run(&other, &["DELETE FROM people WHERE id = 1"]);
    assert_eq!(all(&other, "SELECT * FROM told"), "");
}

#[test]
fn a_table_that_others_have_changed_isnt_touched() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let alter = change(&open, "people", "born", None, typed_as("TEXT"));
    run(&other, &["ALTER TABLE people ADD COLUMN mail"]);
    assert_eq!(
        open.alter(&alter, None, true),
        Err(NotAltered::Structure("people".into()))
    );
}

/// The rules of a table can drop a row without a word while it is made anew, and what a value becomes can cut it off from others.
#[test]
fn a_change_that_would_cost_something_else_isnt_made() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE codes(code TEXT UNIQUE ON CONFLICT IGNORE)",
            "INSERT INTO codes VALUES ('1'), ('01')",
            "CREATE TABLE parts(code INTEGER UNIQUE)",
            "INSERT INTO parts VALUES (7)",
            "CREATE TABLE used(part TEXT REFERENCES parts(code))",
            "INSERT INTO used VALUES ('007')",
            "CREATE TABLE places(town)",
            "CREATE VIEW both AS SELECT town FROM places, used",
        ],
    );
    let everything = "SELECT name, sql FROM sqlite_schema ORDER BY name";
    let before = all(&other, everything);
    let says = |alter: &Alter| match open.alter(alter, None, true) {
        Err(NotAltered::Refused(refused)) => refused.says,
        done => panic!("{done:?} for {alter:?}"),
    };
    let codes = says(&change(&open, "codes", "code", None, typed_as("INTEGER")));
    assert_eq!(codes, "not all rows would be there");
    assert_eq!(all(&other, "SELECT code FROM codes"), "1;01");
    // As a number both are the same, as a text they aren't.
    let parts = says(&change(&open, "parts", "code", None, typed_as("TEXT")));
    assert_eq!(parts, "rows would point to others that aren't there");
    assert_eq!(all(&other, "SELECT code FROM parts"), "7");
    // The view wouldn't know which of the two towns is meant.
    let town = NewColumn {
        default: Some("CURRENT_TIMESTAMP".into()),
        ..column("town", "TEXT")
    };
    let used = says(&Alter::AddColumn {
        table: boxed(&open, "used"),
        column: town,
    });
    assert!(used.contains("ambiguous"), "{used}");
    assert_eq!(all(&other, everything), before);
}

#[test]
fn a_very_wide_table_loses_nothing() {
    let folder = Folder::new();
    let columns: Vec<_> = (0..950).map(|at| format!("c{at}")).collect();
    let make = format!("CREATE TABLE wide({})", columns.join(", "));
    let (other, open) = made(&folder, &[&make, "INSERT INTO wide(c949) VALUES ('here')"]);
    let alter = change(&open, "wide", "c1", None, typed_as("TEXT"));
    assert_eq!(open.alter(&alter, None, true), Err(NotAltered::Unknown("wide".into())));
    assert_eq!(all(&other, "SELECT c949 FROM wide"), "here");
    let mut out = Vec::new();
    let written = open.export(&table(&open, "wide"), &Asked::default(), Format::Csv, &mut out);
    assert!(matches!(written, Err(NotExported::TooWide)) && out.is_empty());
}

#[test]
fn without_a_copy_nothing_is_changed() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let nowhere = folder.0.join("nowhere").join("copy.db");
    let alter = Alter::DropTrigger(trigger(&open, "people"));
    assert!(matches!(
        open.alter(&alter, Some(&nowhere), false),
        Err(NotAltered::NoCopy(_))
    ));
    assert!(matches!(open.compact(Some(&nowhere)), Err(NotAltered::NoCopy(_))));
    assert_eq!(
        all(&other, "SELECT count(*) FROM sqlite_schema WHERE name = 'gone'"),
        "1"
    );
}

#[test]
fn it_is_checked_and_made_smaller() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    assert_eq!(open.check(), Ok((Vec::new(), 0)));
    run(
        &other,
        &[
            "PRAGMA foreign_keys = OFF",
            "INSERT INTO orders VALUES (3, 77, 1)",
            "INSERT INTO told VALUES (zeroblob(1000000))",
            "DELETE FROM told",
        ],
    );
    assert_eq!(open.check(), Ok((Vec::new(), 1)));
    let length = || std::fs::metadata(folder.path()).expect("the file").len();
    let before = length();
    let (was, is) = open.compact(None).expect("written anew");
    assert_eq!((was, is), (before, length()));
    assert!(is < before / 10);
    assert_eq!(all(&other, "SELECT count(*) FROM orders"), "3");
}

#[test]
fn an_empty_one_is_made_and_nothing_is_written_over() {
    let folder = Folder::new();
    let path = folder.path();
    Open::make(&path).expect("made");
    assert!(
        std::fs::read(&path)
            .expect("the file")
            .starts_with(b"SQLite format 3\0")
    );
    assert_eq!(names_in(&folder.0), ["a base.db"]);
    let open = Open::new(&path).expect("the database");
    assert_eq!(open.catalog(), Ok(Catalog::default()));
    drop(open);
    // Where it can't be written, nothing is left of it.
    std::fs::create_dir(folder.0.join("b.db-journal")).expect("in the way");
    assert!(Open::make(&folder.0.join("b.db")).is_err());
    assert!(!folder.0.join("b.db").exists());
    std::fs::write(folder.0.join("text.txt"), "mine").expect("written");
    assert!(Open::make(&folder.0.join("text.txt")).is_err());
    assert_eq!(std::fs::read(folder.0.join("text.txt")).expect("the file"), b"mine");
}

/// Another program may have put something else there under the same name meanwhile.
#[test]
fn only_what_was_shown_is_renamed_indexed_or_deleted() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let orders = boxed(&open, "orders");
    let index = open.structure("people").expect("read").indexes.remove(0);
    let alters = [
        Alter::RenameTable {
            table: orders.clone(),
            to: "x".into(),
        },
        Alter::NewIndex {
            name: "x".into(),
            table: orders.clone(),
            columns: vec!["sum".into()],
            is_unique: false,
        },
        Alter::DropTable(orders),
    ];
    let parts = [
        Alter::DropTrigger(trigger(&open, "people")),
        Alter::DropIndex(Box::new(index)),
    ];
    run(
        &other,
        &[
            "ALTER TABLE orders RENAME COLUMN sum TO total",
            "DROP TRIGGER gone",
            "CREATE TRIGGER gone AFTER DELETE ON people BEGIN SELECT 1; END",
            "DROP INDEX by_name",
            "CREATE INDEX by_name ON people(born)",
        ],
    );
    let everything = "SELECT name, sql FROM sqlite_schema ORDER BY name";
    let before = all(&other, everything);
    for (alter, name) in alters
        .iter()
        .map(|alter| (alter, "orders"))
        .chain(parts.iter().zip(["gone", "by_name"]))
    {
        assert_eq!(
            open.alter(alter, None, true),
            Err(NotAltered::Structure(name.into())),
            "{alter:?}"
        );
    }
    assert_eq!(all(&other, everything), before);
}

#[test]
fn a_key_that_counts_down_isnt_the_number_of_the_row() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE down(id INTEGER PRIMARY KEY DESC, worth TEXT)",
            "INSERT INTO down(rowid, id, worth) VALUES (1, 30, '5'), (2, 20, '006'), (3, 10, '7')",
            "CREATE TABLE up(id INTEGER PRIMARY KEY, worth)",
        ],
    );
    assert_eq!(table(&open, "down").number_column(), None);
    assert_eq!(table(&open, "up").number_column(), Some(0));
    let alter = change(&open, "down", "worth", None, typed_as("INTEGER"));
    let differs = NotAltered::Differs {
        count: 1,
        example: ("006".into(), "6".into()),
    };
    assert_eq!(open.alter(&alter, None, false), Err(differs));
    open.alter(&alter, None, true).expect("changed");
    assert_eq!(
        all(&other, "SELECT rowid, id, worth FROM down ORDER BY rowid"),
        "1|30|5;2|20|6;3|10|7"
    );
}

#[test]
fn rows_that_cant_be_told_apart_arent_changed() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE odd(rowid, _rowid_, oid, worth TEXT)",
            "INSERT INTO odd VALUES (1, 1, 1, '007'), (1, 1, 1, '8')",
            "CREATE TABLE pairs(a TEXT, b INTEGER, worth TEXT, PRIMARY KEY (a, b)) WITHOUT ROWID",
            "INSERT INTO pairs VALUES ('x', 1, '1'), ('x', 2, '02'), ('y', 1, '3')",
        ],
    );
    let alter = change(&open, "odd", "worth", None, typed_as("INTEGER"));
    assert_eq!(open.alter(&alter, None, false), Err(NotAltered::Unknown("odd".into())));
    assert_eq!(all(&other, "SELECT worth FROM odd"), "007;8");
    let alter = change(&open, "pairs", "worth", None, typed_as("INTEGER"));
    let differs = NotAltered::Differs {
        count: 1,
        example: ("02".into(), "2".into()),
    };
    assert_eq!(open.alter(&alter, None, false), Err(differs));
}

/// It is another table then, whose rows have other numbers.
#[test]
fn a_key_that_becomes_the_number_of_the_row_is_refused() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE codes(code TEXT PRIMARY KEY, x)",
            "INSERT INTO codes VALUES ('7', 'a')",
        ],
    );
    let alter = change(&open, "codes", "code", None, typed_as("INTEGER"));
    assert_eq!(open.alter(&alter, None, true), Err(NotAltered::Unknown("codes".into())));
    assert_eq!(all(&other, "SELECT typeof(code) FROM codes"), "text");
}

#[test]
fn a_foreign_key_that_leads_nowhere_is_a_finding_and_in_nobodys_way() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE places(town)",
            "CREATE TABLE trips(town REFERENCES places(town))",
            "INSERT INTO trips VALUES ('Köln')",
            "CREATE TABLE people(id INTEGER PRIMARY KEY, age TEXT)",
            "CREATE TABLE notes(of INTEGER REFERENCES people)",
            "INSERT INTO people VALUES (1, '5')",
            "PRAGMA foreign_keys = OFF",
            "INSERT INTO notes VALUES (1), (2)",
        ],
    );
    let (says, broken) = open.check().expect("looked at");
    assert!(
        says.len() == 1 && says[0].contains("foreign key mismatch") && broken == 1,
        "{says:?} {broken}"
    );
    let alter = change(&open, "people", "age", None, typed_as("INTEGER"));
    open.alter(&alter, None, false).expect("changed");
    assert_eq!(all(&other, "SELECT typeof(age) FROM people"), "integer");
}

#[test]
fn triggers_and_statistics_are_as_before() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "CREATE TABLE t(a TEXT, b)",
            "CREATE TABLE told(what)",
            "CREATE TRIGGER z AFTER INSERT ON t BEGIN INSERT INTO told VALUES ('z'); END",
            "CREATE TRIGGER a AFTER INSERT ON t BEGIN INSERT INTO told VALUES ('a'); END",
            "CREATE INDEX by_b ON t(b)",
            "INSERT INTO t VALUES ('1', 1), ('2', 1)",
            "DELETE FROM told",
            "ANALYZE",
        ],
    );
    run(&other, &["INSERT INTO t VALUES ('3', 3)"]);
    let before = all(&other, "SELECT what FROM told");
    run(&other, &["DELETE FROM told"]);
    // Something of the name that the table has meanwhile is there already.
    run(&other, &["CREATE TABLE \"t (new)\"(mine)"]);
    let alter = change(&open, "t", "a", None, typed_as("integer"));
    open.alter(&alter, None, false).expect("changed");
    run(&other, &["INSERT INTO t VALUES ('4', 4)"]);
    assert_eq!(all(&other, "SELECT what FROM told"), before);
    assert_eq!(all(&other, "SELECT idx FROM sqlite_stat1 WHERE tbl = 't'"), "by_b");
    assert_eq!(all(&other, "SELECT count(*) FROM \"t (new)\""), "0");
}

#[test]
fn a_name_changes_only_in_its_capitals() {
    let folder = Folder::new();
    let (other, open) = made(&folder, SHOP);
    let alter = Alter::RenameTable {
        table: boxed(&open, "people"),
        to: "People".into(),
    };
    open.alter(&alter, None, false).expect("renamed");
    assert_eq!(
        all(
            &other,
            "SELECT name FROM sqlite_schema WHERE sql LIKE 'CREATE TABLE%peo%(id INTEGER PRIMARY KEY A%'"
        ),
        "People"
    );
    assert_eq!(all(&other, "SELECT * FROM names"), "Ä;b");
    run(&other, &["PRAGMA foreign_keys = ON", "DELETE FROM People WHERE id = 1"]);
    assert_eq!(all(&other, "SELECT id FROM orders"), "2", "the foreign key leads to it");
}

/// Only those whose rows would be others are named, also through a table between them.
#[test]
fn the_tables_that_go_with_one_are_found() {
    let folder = Folder::new();
    let (_other, open) = made(
        &folder,
        &[
            "CREATE TABLE a(id INTEGER PRIMARY KEY)",
            "CREATE TABLE b(id INTEGER PRIMARY KEY, a REFERENCES A ON DELETE CASCADE)",
            "CREATE TABLE c(b REFERENCES b ON DELETE SET NULL)",
            "CREATE TABLE empty(a REFERENCES a ON DELETE CASCADE)",
            "CREATE TABLE codes(code UNIQUE REFERENCES a ON DELETE SET NULL)",
            "CREATE TABLE uses(code REFERENCES codes(code) ON UPDATE CASCADE)",
            "CREATE TABLE only_deletes(code REFERENCES codes(code) ON DELETE CASCADE)",
            "CREATE TABLE points_nowhere(a REFERENCES a ON DELETE CASCADE)",
            "CREATE TABLE kept(a REFERENCES a)",
            "INSERT INTO a VALUES (1)",
            "INSERT INTO b VALUES (1, 1)",
            "INSERT INTO codes VALUES (1)",
            "INSERT INTO uses VALUES (1)",
            "INSERT INTO only_deletes VALUES (1)",
            "INSERT INTO c VALUES (1)",
            "INSERT INTO points_nowhere VALUES (NULL)",
        ],
    );
    let gone = |name: &str| open.alter(&Alter::DropTable(boxed(&open, name)), None, false);
    let names = ["b", "codes", "c", "uses"].map(Into::into).to_vec();
    assert_eq!(gone("a"), Err(NotAltered::Reaches(names)));
    assert_eq!(gone("c"), Ok(()));
}

#[test]
fn with_a_log_it_is_made_smaller_too() {
    let folder = Folder::new();
    let (other, open) = made(
        &folder,
        &[
            "PRAGMA journal_mode = WAL",
            "CREATE TABLE much(bytes)",
            "INSERT INTO much VALUES (zeroblob(1000000))",
            "DELETE FROM much",
        ],
    );
    let (before, after) = open.compact(None).expect("written anew");
    assert!(after < before / 10, "{before} {after}");
    // Another program that reads keeps the log, and isn't waited for.
    run(&other, &["BEGIN", "SELECT * FROM much"]);
    let since = std::time::Instant::now();
    open.compact(None).expect("written anew");
    assert!(since.elapsed().as_secs() < 3, "{:?}", since.elapsed());
    run(&other, &["COMMIT"]);
    assert_eq!(std::fs::metadata(folder.path()).expect("the file").len(), after);
    assert_eq!(all(&other, "SELECT count(*) FROM much"), "0");
}
