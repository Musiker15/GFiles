//! What a database is made of is changed in the window, files are read into it and written from it, and it is checked.

use super::*;
use crate::database::write_whole;
use fg_database::NotExported;
use std::io::Write as _;

/// A window with a database open.
struct Opened {
    copies: PathBuf,
    /// Another program that has the database open, until the end.
    other: Option<Connection>,
    visual: VisualTestContext,
    view: Option<Entity<DatabaseWindow>>,
    folder: Folder,
}

impl Opened {
    fn new(cx: &mut TestAppContext, host: impl FnOnce(&Path) -> FakeHost) -> Self {
        Self::within(cx, Folder::new(), host)
    }

    fn within(cx: &mut TestAppContext, folder: Folder, host: impl FnOnce(&Path) -> FakeHost) -> Self {
        let (path, other) = made(&folder, SHOP);
        let copies = folder.path().join("copies");
        let host = Rc::new(FakeHost {
            copies: Some(copies.clone()),
            ..host(&folder.path())
        });
        let (mut visual, view) = opened(cx, path, &host);
        until(&mut visual, |visual| glint::has_id(visual, "fg-database-tab-structure"));
        glint::click(&mut visual, table("people"));
        Self {
            copies,
            other: Some(other),
            visual,
            view: Some(view),
            folder,
        }
    }

    /// Shows what the table `people` is made of.
    fn structure(&mut self) {
        glint::click(&mut self.visual, "fg-database-tab-structure");
        self.wait_for("fg-database-columns");
    }

    #[track_caller]
    fn wait_for(&mut self, id: impl Into<ElementId>) {
        let (id, since) = (id.into(), Instant::now());
        while !glint::has_id(&mut self.visual, id.clone()) {
            let trouble = label(&mut self.visual, "fg-database-trouble");
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "{id:?} doesn't come; {trouble}"
            );
            frame(&mut self.visual);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the lines `id` are these.
    #[track_caller]
    fn lines(&mut self, id: &'static str, expected: &[&str]) {
        let since = Instant::now();
        loop {
            frame(&mut self.visual);
            let mut lines = Vec::new();
            while glint::has_id(&mut self.visual, (id, lines.len())) {
                lines.push(label(&mut self.visual, (id, lines.len())));
            }
            if lines == expected {
                return;
            }
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "{lines:?} instead of {expected:?}; {}",
                label(&mut self.visual, "fg-database-trouble")
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[track_caller]
    fn says(&mut self, expected: &str) {
        self.wait_for("fg-database-trouble");
        assert_eq!(label(&mut self.visual, "fg-database-trouble"), expected);
    }

    /// Writes into the box that has the keyboard, and presses Enter.
    fn enter(&mut self, text: &str) {
        self.visual.run_until_parked();
        self.visual.simulate_input(text);
        frame(&mut self.visual);
        glint::press(&mut self.visual, "enter");
        frame(&mut self.visual);
    }

    /// What `sql` gives, to another program.
    fn asks(&self, sql: &str) -> String {
        let rows = self.other.as_ref().expect("it is open").rows(sql, &[]).expect(sql);
        let rows = rows.iter().map(|row| {
            row.iter()
                .map(|value| {
                    if *value == Value::Null {
                        "NULL".into()
                    } else {
                        fg_database::text_of(value)
                    }
                })
                .collect::<Vec<_>>()
                .join("|")
        });
        rows.collect::<Vec<_>>().join("\n")
    }

    fn count_copies(&self) -> usize {
        std::fs::read_dir(&self.copies).map_or(0, Iterator::count)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.other = None;
        if let Some(view) = self.view.take() {
            close(&mut self.visual, view, &self.folder);
        }
    }
}

const PEOPLE: &[&str] = &["id, INTEGER, primary key", "name, TEXT", "city, TEXT"];

#[gpui_kit::test]
fn what_a_table_is_made_of_is_shown(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    let other = it.other.as_ref().expect("it is open");
    for sql in [
        "CREATE TABLE lines(id INTEGER PRIMARY KEY, person INTEGER NOT NULL DEFAULT 1 REFERENCES people(id) ON DELETE CASCADE, \
         code TEXT UNIQUE)",
        "CREATE INDEX of_person ON lines(person, code) WHERE person > 1",
        "CREATE TRIGGER watch AFTER INSERT ON lines BEGIN SELECT 1; END",
    ] {
        other.run(sql, &[]).expect(sql);
    }
    it.structure();
    it.lines("fg-database-column", PEOPLE);
    glint::press(&mut it.visual, "f5");
    it.wait_for(table("lines"));
    // The table is another one, and it still shows what it is made of.
    glint::click(&mut it.visual, table("lines"));
    it.lines(
        "fg-database-column",
        &[
            "id, INTEGER, primary key",
            "person, INTEGER, NOT NULL, default 1",
            "code, TEXT",
        ],
    );
    it.lines(
        "fg-database-index",
        &[
            "sqlite_autoindex_lines_1, code, unique, part of the table",
            "of_person, person, code, only some rows",
        ],
    );
    it.lines("fg-database-link", &["person, people (id), ON DELETE CASCADE"]);
    it.lines("fg-database-trigger", &["watch"]);
    // What the table has asked for goes only with it.
    assert!(!glint::has_id(&mut it.visual, ("fg-database-index-drop", 0_usize)));
    assert!(glint::has_id(&mut it.visual, ("fg-database-index-drop", 1_usize)));
}

#[gpui_kit::test]
fn a_table_is_made_renamed_and_deleted(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    glint::click(&mut it.visual, "fg-database-new-table");
    // The name of another one in other letters is taken.
    it.enter("People");
    assert_eq!(
        label(&mut it.visual, "fg-database-form-wrong"),
        "There is one of this name already."
    );
    it.enter("2");
    it.wait_for(table("People2"));
    // It is the one that is shown now.
    glint::click(&mut it.visual, "fg-database-tab-structure");
    it.lines("fg-database-column", &["id, INTEGER, primary key"]);
    assert_eq!(it.count_copies(), 1);
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("People23");
    it.wait_for(table("People23"));
    assert!(!glint::has_id(&mut it.visual, table("People2")));
    it.lines("fg-database-column", &["id, INTEGER, primary key"]);
    glint::click(&mut it.visual, "fg-database-drop");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "confirm-cancel");
    frame(&mut it.visual);
    assert!(glint::has_id(&mut it.visual, table("People23")));
    glint::click(&mut it.visual, "fg-database-drop");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "confirm-ok");
    until(&mut it.visual, |visual| !glint::has_id(visual, table("People23")));
    // Only the first copy leads back.
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn columns_and_indexes_are_changed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    it.structure();
    glint::click(&mut it.visual, "fg-database-column-add");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-required");
    frame(&mut it.visual);
    assert_eq!(
        label(&mut it.visual, "fg-database-form-wrong"),
        "A new column that can't be NULL needs a default, as the rows that are there get it."
    );
    assert!(greyed(&mut it.visual, "fg-database-form-ok"));
    glint::click(&mut it.visual, "fg-database-form-required");
    it.visual.simulate_input("age");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-ok");
    it.lines(
        "fg-database-column",
        &["id, INTEGER, primary key", "name, TEXT", "city, TEXT", "age, TEXT"],
    );
    // The name is changed, and the table is made anew for the rest.
    glint::click(&mut it.visual, ("fg-database-column-change", 1_usize));
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-required");
    it.enter("names");
    it.lines(
        "fg-database-column",
        &[
            "id, INTEGER, primary key",
            "names, TEXT, NOT NULL",
            "city, TEXT",
            "age, TEXT",
        ],
    );
    assert_eq!(it.asks("SELECT id, names FROM people"), "1|Meier\n2|Schulz\n3|Abel");
    // There is a row without a city.
    glint::click(&mut it.visual, ("fg-database-column-change", 2_usize));
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-required");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-ok");
    it.wait_for("fg-database-trouble");
    assert!(label(&mut it.visual, "fg-database-trouble").starts_with("Nothing was changed: "));
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    // What the table is made of is read again first.
    it.wait_for(("fg-database-column-change", 0_usize));
    // Of what numbers the rows only the name can be changed.
    glint::click(&mut it.visual, ("fg-database-column-change", 0_usize));
    frame(&mut it.visual);
    assert!(greyed(&mut it.visual, "fg-database-form-required"));
    glint::press(&mut it.visual, "escape");
    frame(&mut it.visual);
    glint::click(&mut it.visual, ("fg-database-column-drop", 3_usize));
    frame(&mut it.visual);
    glint::click(&mut it.visual, "confirm-ok");
    it.lines(
        "fg-database-column",
        &["id, INTEGER, primary key", "names, TEXT, NOT NULL", "city, TEXT"],
    );
    glint::click(&mut it.visual, "fg-database-index-add");
    frame(&mut it.visual);
    assert!(greyed(&mut it.visual, "fg-database-form-ok"));
    glint::click(&mut it.visual, ("fg-database-form-column", 2_usize));
    glint::click(&mut it.visual, ("fg-database-form-column", 1_usize));
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-form-ok");
    it.lines("fg-database-index", &["people_city_names, city, names"]);
    glint::click(&mut it.visual, ("fg-database-index-drop", 0_usize));
    frame(&mut it.visual);
    glint::click(&mut it.visual, "confirm-ok");
    it.lines("fg-database-index", &[]);
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn nothing_is_changed_while_something_is_unsaved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        to: Some(folder.join("rows.csv")),
        ..FakeHost::default()
    });
    let view = it.view.clone().expect("it is there");
    shows(
        &mut it.visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    let shown = rows(&mut it.visual, &view).expect("a table is shown");
    it.visual.update(|window, cx| {
        shown.update(cx, |rows, cx| {
            rows.focus(window, cx);
            rows.select((0, 1), (0, 1), window, cx);
        });
    });
    glint::press(&mut it.visual, "delete");
    drop((shown, view));
    it.structure();
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.says("Save or discard your changes first.");
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    // What only reads can be done, and has what is in the database.
    glint::click(&mut it.visual, "fg-database-tab-data");
    frame(&mut it.visual);
    glint::click(&mut it.visual, "fg-database-export");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "CSV, also for Excel");
    let to = it.folder.path().join("rows.csv");
    until(&mut it.visual, |_| to.exists());
    let text = std::fs::read_to_string(&to).expect("the file");
    assert!(text.contains("Meier"), "{text}");
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
}

#[gpui_kit::test]
fn the_rows_shown_are_written_to_a_file(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        to: Some(folder.join("rows.json")),
        ..FakeHost::default()
    });
    let view = it.view.clone().expect("it is there");
    shows(
        &mut it.visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    filter(&mut it.visual, &view, "ma");
    shows(&mut it.visual, &view, &["1|Meier|Mannheim", "3|Abel|Mainz"]);
    drop(view);
    glint::click(&mut it.visual, "fg-database-export");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "JSON");
    let to = it.folder.path().join("rows.json");
    until(&mut it.visual, |_| to.exists());
    let text = std::fs::read_to_string(&to).expect("the file");
    assert!(
        text.contains("Meier") && text.contains("Abel") && !text.contains("Schulz"),
        "{text}"
    );
    assert_eq!(it.count_copies(), 0, "nothing was written to it");
}

#[gpui_kit::test]
fn a_file_is_read_into_a_new_table_and_into_one_that_is_there(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        rows: Some(folder.join("guests.csv")),
        ..FakeHost::default()
    });
    let file = it.folder.path().join("guests.csv");
    std::fs::write(&file, "Name;City;Age\nWeiß;Köln;41\nLang;;7\n").expect("written");
    let import = |it: &mut Opened| {
        glint::click(&mut it.visual, "fg-database-more");
        frame(&mut it.visual);
        glint::click_label(&mut it.visual, "Import rows…");
        it.wait_for("fg-database-import-names");
        until(&mut it.visual, |visual| !greyed(visual, "fg-database-form-ok"));
        glint::click(&mut it.visual, "fg-database-form-ok");
    };
    import(&mut it);
    it.wait_for(table("guests"));
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    assert_eq!(
        it.asks("SELECT Name, City, Age, typeof(Age) FROM guests"),
        "Weiß|Köln|41|integer\nLang|NULL|7|integer"
    );
    let view = it.view.clone().expect("it is there");
    shows(&mut it.visual, &view, &["Weiß|Köln|41", "Lang|NULL|7"]);
    // Into the table `people` its columns of the same names are read, and the age is left out.
    visual_menu(&mut it, "people", "Import rows…");
    it.wait_for("fg-database-import-names");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-form-ok"));
    glint::click(&mut it.visual, "fg-database-form-ok");
    until(&mut it.visual, |visual| glint::notices(visual) == 2);
    assert_eq!(it.asks("SELECT * FROM people WHERE id > 3"), "4|Weiß|Köln\n5|Lang|NULL");
    // A row that doesn't fit is said, and none is added.
    let other = it.other.as_ref().expect("it is open");
    other
        .run("CREATE UNIQUE INDEX once ON people(name)", &[])
        .expect("an index");
    visual_menu(&mut it, "people", "Import rows…");
    it.wait_for("fg-database-import-names");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-form-ok"));
    glint::click(&mut it.visual, "fg-database-form-ok");
    it.says("Nothing was imported. Row 2 doesn't fit: UNIQUE constraint failed: people.name");
    assert_eq!(it.asks("SELECT count(*) FROM people"), "5");
}

/// Chooses `item` in the menu of the table `name`.
fn visual_menu(it: &mut Opened, name: &str, item: &str) {
    let at = glint::by_id(&mut it.visual, table(name)).bounds().center();
    it.visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    it.visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, item);
}

#[gpui_kit::test]
fn a_database_is_checked_and_made_smaller(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    let choose = |it: &mut Opened, item: &str| {
        glint::click(&mut it.visual, "fg-database-more");
        frame(&mut it.visual);
        glint::click_label(&mut it.visual, item);
    };
    choose(&mut it, "Check the database");
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    let other = it.other.as_ref().expect("it is open");
    for sql in [
        "CREATE TABLE lines(person REFERENCES people)",
        "PRAGMA foreign_keys = OFF",
        "INSERT INTO lines VALUES (77)",
        "CREATE TABLE much AS SELECT randomblob(400000) AS bytes",
        "DROP TABLE much",
    ] {
        other.run(sql, &[]).expect(sql);
    }
    choose(&mut it, "Check the database");
    it.wait_for("fg-database-checked");
    assert_eq!(it.count_copies(), 0);
    glint::click(&mut it.visual, "fg-database-checked");
    frame(&mut it.visual);
    let path = it.folder.path().join("shop.sqlite");
    let size = || std::fs::metadata(&path).expect("the file").len();
    let before = size();
    choose(&mut it, "Make the database smaller");
    until(&mut it.visual, |_| size() < before);
    until(&mut it.visual, |visual| {
        glint::notices(visual) >= 1 && !glint::has_id(visual, "fg-database-job")
    });
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn a_change_that_waits_is_stopped_and_closing_ends_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    it.structure();
    let lock = |it: &Opened, sql: &str| it.other.as_ref().expect("it is open").run(sql, &[]).expect(sql);
    lock(&it, "BEGIN IMMEDIATE");
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-job") && !greyed(visual, "fg-database-job-stop")
    });
    glint::click(&mut it.visual, "fg-database-job-stop");
    it.says("It was stopped. Nothing was changed.");
    assert_eq!(it.count_copies(), 0);
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-job") && !greyed(visual, "fg-database-job-stop")
    });
    glint::press(&mut it.visual, "ctrl-w");
    TestAppContext::update(&it.visual, |_| {});
    lock(&it, "COMMIT");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    assert_eq!(it.count_copies(), 0, "a copy that leads back from nothing is gone");
}

#[test]
fn a_file_is_there_once_it_is_whole() {
    let folder = Folder::new();
    let to = folder.path().join("rows.csv");
    std::fs::write(&to, "before").expect("written");
    let failed = write_whole(&to, |out| {
        out.write_all(b"half")?;
        Err::<(), _>(NotExported::TooWide)
    });
    assert!(failed.is_err());
    assert_eq!(std::fs::read(&to).expect("the file"), b"before");
    let count = || std::fs::read_dir(folder.path()).expect("the folder").count();
    assert_eq!(count(), 1, "nothing is left of it");
    write_whole(&to, |out| Ok(out.write_all(b"after")?)).expect("written");
    assert_eq!(std::fs::read(&to).expect("the file"), b"after");
    assert_eq!(count(), 1);
    // Another window can write the same file meanwhile.
    write_whole(&to, |out| {
        out.write_all(b"one")?;
        write_whole(&to, |out| Ok(out.write_all(b"the other")?)).map_err(|_| NotExported::TooWide)?;
        Ok(out.write_all(b" and all of it")?)
    })
    .expect("written");
    assert_eq!(std::fs::read(&to).expect("the file"), b"one and all of it");
    assert_eq!(count(), 1);
}

/// Writes a workbook with the sheets "Notes" and "Guests" to `path`.
fn write_workbook(path: &Path) {
    const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
    let cell = |text: &str| format!("<c t=\"inlineStr\"><is><t>{text}</t></is></c>");
    let sheet = |rows: String| format!("<worksheet xmlns=\"{MAIN}\"><sheetData>{rows}</sheetData></worksheet>");
    let relations = |lines: &str| format!("<Relationships xmlns=\"{PACKAGE}\">{lines}</Relationships>");
    let guests = [("Name; town", cell("Age")), ("Weiß; Köln", "<c><v>41</v></c>".into())];
    let guests = guests
        .map(|(name, age)| format!("<row>{}{age}</row>", cell(name)))
        .concat();
    let parts = [
        ("xl/worksheets/sheet1.xml", sheet(format!("<row>{}</row>", cell("Later")))),
        ("xl/worksheets/sheet2.xml", sheet(guests)),
        (
            "xl/workbook.xml",
            format!(
                "<workbook xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE}\"><sheets><sheet name=\"Notes\" sheetId=\"1\" r:id=\"rId1\"/>\
                 <sheet name=\"Guests\" sheetId=\"2\" r:id=\"rId2\"/></sheets></workbook>"
            ),
        ),
        (
            "_rels/.rels",
            relations(&format!(
                "<Relationship Id=\"rId1\" Type=\"{OFFICE}/officeDocument\" Target=\"xl/workbook.xml\"/>"
            )),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            relations(
                &[1, 2]
                    .map(|n| {
                        format!("<Relationship Id=\"rId{n}\" Type=\"{OFFICE}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>")
                    })
                    .concat(),
            ),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).expect("a file"));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in parts {
        zip.start_file(name, options).expect("begun");
        zip.write_all(text.as_bytes()).expect("written");
    }
    zip.finish().expect("whole");
}

#[gpui_kit::test]
fn a_sheet_of_a_workbook_is_read(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        rows: Some(folder.join("book.xlsx")),
        ..FakeHost::default()
    });
    write_workbook(&it.folder.path().join("book.xlsx"));
    glint::click(&mut it.visual, "fg-database-more");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "Import rows…");
    it.wait_for("fg-database-import-names");
    glint::click_label(&mut it.visual, "Sheet");
    frame(&mut it.visual);
    for key in ["down", "enter"] {
        glint::press(&mut it.visual, key);
    }
    until(&mut it.visual, |visual| {
        glint::has_id(visual, ("fg-database-import-take", 1_usize)) && !greyed(visual, "fg-database-form-ok")
    });
    glint::click(&mut it.visual, "fg-database-form-ok");
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    let name = it.asks("SELECT name FROM sqlite_schema WHERE sql LIKE '%Age%'");
    assert_eq!(it.asks(&format!("SELECT * FROM \"{name}\"")), "Weiß; Köln|41");
}

#[gpui_kit::test]
fn values_that_would_be_others_are_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    let other = it.other.as_ref().expect("it is open");
    other
        .run("UPDATE people SET city = '007' WHERE id = 1", &[])
        .expect("changed");
    it.structure();
    let change = |it: &mut Opened| {
        glint::click(&mut it.visual, ("fg-database-column-change", 2_usize));
        frame(&mut it.visual);
        glint::click_label(&mut it.visual, "Type");
        frame(&mut it.visual);
        for key in ["up", "up", "up", "enter"] {
            glint::press(&mut it.visual, key);
        }
        frame(&mut it.visual);
        glint::click(&mut it.visual, "fg-database-form-ok");
        it.wait_for("fg-database-sure");
    };
    change(&mut it);
    glint::click(&mut it.visual, "fg-database-sure-cancel");
    frame(&mut it.visual);
    assert_eq!(
        it.asks("SELECT typeof(city), city FROM people WHERE id = 1"),
        "text|007"
    );
    assert_eq!(it.count_copies(), 0, "nothing was changed yet");
    change(&mut it);
    glint::click(&mut it.visual, "fg-database-sure");
    it.lines(
        "fg-database-column",
        &["id, INTEGER, primary key", "name, TEXT", "city, INTEGER"],
    );
    assert_eq!(
        it.asks("SELECT typeof(city), city FROM people WHERE id = 1"),
        "integer|7"
    );
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn no_copy_of_a_folder_with_a_password_is_made_for_a_change(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    cx.update(|cx| sql::lock(&folder, cx));
    let mut it = Opened::within(cx, folder, |_| FakeHost::default());
    it.structure();
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.wait_for("fg-database-copy-cancel");
    glint::click(&mut it.visual, "fg-database-copy-cancel");
    frame(&mut it.visual);
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.wait_for("fg-database-without-copy");
    glint::click(&mut it.visual, "fg-database-without-copy");
    it.wait_for(table("2"));
    assert_eq!(it.count_copies(), 0);
}

#[gpui_kit::test]
fn without_a_copy_nothing_is_changed_unless_someone_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    // There is a file where the folder should be.
    std::fs::write(&it.copies, "in the way").expect("written");
    it.structure();
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.wait_for("fg-database-without-copy");
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    glint::click(&mut it.visual, "fg-database-without-copy");
    it.wait_for(table("2"));
}

#[gpui_kit::test]
fn rows_are_never_written_over_the_database_itself(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        to: Some(folder.join("shop.sqlite")),
        ..FakeHost::default()
    });
    glint::click(&mut it.visual, "fg-database-export");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "JSON");
    it.says("The rows can't be written over the database they are from.");
    assert_eq!(it.asks("SELECT count(*) FROM people"), "3");
    assert_eq!(std::fs::read_dir(it.folder.path()).expect("the folder").count(), 1);
}

#[gpui_kit::test]
fn what_a_statement_gave_is_written_to_a_file(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        to: Some(folder.join("names.csv")),
        ..FakeHost::default()
    });
    glint::click(&mut it.visual, "fg-database-tab-sql");
    frame(&mut it.visual);
    it.visual
        .simulate_input("SELECT upper(name) AS big FROM people WHERE id < 3");
    frame(&mut it.visual);
    glint::press(&mut it.visual, "escape");
    glint::press(&mut it.visual, "ctrl-enter");
    it.wait_for("fg-database-sql-export");
    glint::click(&mut it.visual, "fg-database-sql-export");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "CSV, also for Excel");
    let to = it.folder.path().join("names.csv");
    until(&mut it.visual, |_| to.exists());
    let text = std::fs::read_to_string(&to).expect("the file");
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(lines, ["big", "MEIER", "SCHULZ"]);
}

#[gpui_kit::test]
fn one_thing_is_done_at_a_time(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    it.structure();
    let other = it.other.as_ref().expect("it is open");
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.wait_for("fg-database-job");
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("3");
    it.says("Something else is being done with the database. Try again once that is done.");
    glint::click(&mut it.visual, "fg-database-tab-sql");
    frame(&mut it.visual);
    it.visual.simulate_input("DELETE FROM files WHERE name = 'a'");
    glint::press(&mut it.visual, "escape");
    glint::press(&mut it.visual, "ctrl-enter");
    // It has asked by then whether that writes.
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-sql-said")
            && label(visual, "fg-database-sql-said").starts_with("Something else is being done")
    });
    let other = it.other.as_ref().expect("it is open");
    other.run("COMMIT", &[]).expect("free");
    it.wait_for(table("2"));
    assert_eq!(it.asks("SELECT count(*) FROM files"), "2");
}

/// A new window with a file to read that has `text` in it.
fn with_rows(cx: &mut TestAppContext, text: &str) -> Opened {
    let it = Opened::new(cx, |folder| FakeHost {
        rows: Some(folder.join("rows.csv")),
        ..FakeHost::default()
    });
    std::fs::write(it.folder.path().join("rows.csv"), text).expect("written");
    it
}

#[gpui_kit::test]
fn rows_go_into_a_table_with_the_types_that_it_has(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = with_rows(cx, "sum;count\n1.234,50;007\n2,5;8\n");
    let other = it.other.as_ref().expect("it is open");
    other
        .run("CREATE TABLE sums(sum REAL, count INTEGER)", &[])
        .expect("made");
    glint::press(&mut it.visual, "f5");
    it.wait_for(table("sums"));
    let import = |it: &mut Opened| {
        visual_menu(it, "sums", "Import rows…");
        it.wait_for("fg-database-import-names");
        until(&mut it.visual, |visual| !greyed(visual, "fg-database-form-ok"));
        glint::click(&mut it.visual, "fg-database-form-ok");
        it.wait_for("fg-database-sure");
    };
    // A number doesn't keep the zeros.
    import(&mut it);
    glint::click(&mut it.visual, "fg-database-sure-cancel");
    frame(&mut it.visual);
    assert_eq!(
        (it.asks("SELECT count(*) FROM sums"), it.count_copies()),
        ("0".into(), 0)
    );
    import(&mut it);
    glint::click(&mut it.visual, "fg-database-sure");
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    assert_eq!(
        it.asks("SELECT sum, typeof(sum), count FROM sums"),
        "1234.5|real|7\n2.5|real|8"
    );
}

#[gpui_kit::test]
fn numbers_that_can_be_read_in_two_ways_are_pointed_out(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = with_rows(cx, "town;people\nA;12,500\nB;1,234\n");
    glint::click(&mut it.visual, "fg-database-more");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "Import rows…");
    it.wait_for("fg-database-import-unclear");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-form-ok"));
    glint::click(&mut it.visual, "fg-database-form-ok");
    it.wait_for(table("rows"));
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    assert_eq!(it.asks("SELECT people FROM rows"), "12,500\n1,234");
}

#[gpui_kit::test]
fn a_table_isnt_deleted_with_rows_of_others_before_that_is_said(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    let other = it.other.as_ref().expect("it is open");
    for sql in [
        "CREATE TABLE orders(person REFERENCES people ON DELETE CASCADE)",
        "INSERT INTO orders VALUES (1), (2)",
    ] {
        other.run(sql, &[]).expect(sql);
    }
    it.structure();
    let delete = |it: &mut Opened| {
        glint::click(&mut it.visual, "fg-database-drop");
        frame(&mut it.visual);
        glint::click(&mut it.visual, "confirm-ok");
        it.wait_for("fg-database-sure");
    };
    delete(&mut it);
    glint::click(&mut it.visual, "fg-database-sure-cancel");
    frame(&mut it.visual);
    assert_eq!(it.asks("SELECT count(*) FROM people, orders"), "6");
    assert_eq!(it.count_copies(), 0);
    delete(&mut it);
    glint::click(&mut it.visual, "fg-database-sure");
    until(&mut it.visual, |visual| !glint::has_id(visual, table("people")));
    assert_eq!(it.asks("SELECT count(*) FROM orders"), "0");
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn a_result_that_was_cut_is_written_with_a_warning(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |folder| FakeHost {
        to: Some(folder.join("numbers.csv")),
        ..FakeHost::default()
    });
    glint::click(&mut it.visual, "fg-database-tab-sql");
    frame(&mut it.visual);
    it.visual.simulate_input(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100001) SELECT i FROM n",
    );
    frame(&mut it.visual);
    glint::press(&mut it.visual, "escape");
    glint::press(&mut it.visual, "ctrl-enter");
    it.wait_for("fg-database-sql-export");
    glint::click(&mut it.visual, "fg-database-sql-export");
    frame(&mut it.visual);
    glint::click_label(&mut it.visual, "CSV, also for Excel");
    it.wait_for("fg-database-trouble");
    let said = label(&mut it.visual, "fg-database-trouble");
    assert!(said.contains("aren't in the file"), "{said}");
    let text = std::fs::read_to_string(it.folder.path().join("numbers.csv")).expect("the file");
    assert_eq!(text.lines().count(), 100_001);
}

#[gpui_kit::test]
fn nothing_is_changed_while_sql_runs(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx, |_| FakeHost::default());
    let other = it.other.as_ref().expect("it is open");
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    glint::click(&mut it.visual, "fg-database-tab-sql");
    frame(&mut it.visual);
    it.visual.simulate_input("UPDATE files SET name = 'c' WHERE name = 'a'");
    frame(&mut it.visual);
    glint::press(&mut it.visual, "escape");
    glint::press(&mut it.visual, "ctrl-enter");
    it.wait_for("fg-database-sql-stop");
    it.structure();
    glint::click(&mut it.visual, "fg-database-rename");
    it.enter("2");
    it.says("Something else is being done with the database. Try again once that is done.");
    let other = it.other.as_ref().expect("it is open");
    other.run("COMMIT", &[]).expect("free");
}
