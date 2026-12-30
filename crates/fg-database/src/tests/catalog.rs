use super::*;

#[test]
fn tables_come_before_views_and_what_is_inside_sqlite_is_left_out() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE zoo(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL DEFAULT 'x', twice AS (id * 2))",
        "CREATE TABLE Ant(a, b, PRIMARY KEY (b, a)) WITHOUT ROWID",
        "CREATE VIEW bee AS SELECT name FROM zoo",
        "CREATE VIRTUAL TABLE words USING fts5(said)",
        "INSERT INTO zoo(name) VALUES ('y')",
    ]);
    let catalog = open.catalog().expect("what is in it");
    let names: Vec<_> = catalog.tables.iter().map(|table| (&*table.name, table.kind)).collect();
    let expected = [
        ("Ant", TableKind::Table),
        ("words", TableKind::Virtual),
        ("zoo", TableKind::Table),
        ("bee", TableKind::View),
    ];
    assert_eq!(names, expected);
    let zoo = catalog.table("zoo").expect("a table");
    let columns: Vec<_> = zoo
        .columns
        .iter()
        .map(|column| {
            (
                &*column.name,
                &*column.declared,
                column.is_required,
                column.key,
                column.is_generated,
            )
        })
        .collect();
    let expected = [
        ("id", "INTEGER", false, Some(1), false),
        ("name", "TEXT", true, None, false),
        ("twice", "", false, None, true),
    ];
    assert_eq!(columns, expected);
    assert_eq!(zoo.columns[1].default.as_deref(), Some("'x'"));
    let has_keys = |name: &str| catalog.table(name).expect(name).has_keys();
    assert_eq!(
        (has_keys("Ant"), has_keys("words"), has_keys("bee")),
        (true, true, false)
    );
}

#[test]
fn names_with_quotes_and_the_names_of_the_number_are_no_trouble() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        r#"CREATE TABLE "a ""b"" [c]; --"("select" TEXT, "rowid" TEXT, "it's ""so""")"#,
        r#"INSERT INTO "a ""b"" [c]; --" VALUES ('one', 'two', 'three')"#,
        "CREATE TABLE hidden(rowid, _ROWID_, oid)",
        "INSERT INTO hidden VALUES (1, 1, 1)",
    ]);
    let odd = table(&open, "a \"b\" [c]; --");
    assert!(odd.has_keys());
    assert_eq!(shown(&open, &odd, &Asked::default()), ["one|two|three"]);
    // Nothing is left to tell its rows by.
    let hidden = table(&open, "hidden");
    assert!(!hidden.has_keys());
    assert_eq!(shown(&open, &hidden, &Asked::default()), ["1|1|1"]);
}

#[test]
fn a_view_of_what_is_gone_says_so_and_the_others_can_be_read() {
    let folder = Folder::new();
    let (_other, open) = folder.made(&[
        "CREATE TABLE gone(a)",
        "CREATE VIEW broken AS SELECT a FROM gone",
        "CREATE TABLE there(a)",
        "DROP TABLE gone",
    ]);
    let broken = table(&open, "broken");
    let refused = open.page(&broken, &Asked::default(), 0).expect_err("there is nothing");
    assert!(refused.says.contains("gone"), "{refused}");
    assert_eq!(open.count(&table(&open, "there"), &[]), Ok(0));
}
