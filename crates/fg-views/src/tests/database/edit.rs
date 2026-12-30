//! Changing what is in a database: with the keyboard and the mouse, and what becomes of it when it is saved.

use super::*;
use crate::database::has_unsaved;
use crate::locked;
use glint_model::location::Location;
use gpui_kit::test::TestWindowExt;

const PEOPLE: &[&str] = &[
    "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, age INT, note DEFAULT 'none')",
    "INSERT INTO people VALUES (1, 'Meier', 30, 'x'), (2, 'Schulz', NULL, 'y'), (3, 'Abel', 50, 'z')",
];
const BEFORE: &[&str] = &["1|Meier|30|x", "2|Schulz|NULL|y", "3|Abel|50|z"];

/// A window with the people, the keyboard in its table.
struct Opened {
    copies: PathBuf,
    /// Another program that has the database open, until the end.
    other: Option<Connection>,
    visual: VisualTestContext,
    view: Option<Entity<DatabaseWindow>>,
    folder: Folder,
}

impl Opened {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(cx, PEOPLE, BEFORE)
    }

    fn with(cx: &mut TestAppContext, sql: &[&str], shown: &[&str]) -> Self {
        let folder = Folder::new();
        let (path, other) = made(&folder, sql);
        let copies = folder.path().join("copies").join("of it");
        let host = Rc::new(FakeHost {
            copies: Some(copies.clone()),
            ..FakeHost::default()
        });
        let (visual, view) = opened(cx, path, &host);
        let mut this = Self {
            copies,
            other: Some(other),
            visual,
            view: Some(view),
            folder,
        };
        this.shows(shown);
        this
    }

    #[track_caller]
    fn shows(&mut self, expected: &[&str]) {
        let view = self.view();
        shows(&mut self.visual, &view, expected);
    }

    fn rows(&mut self) -> Entity<Rows> {
        let view = self.view();
        rows(&mut self.visual, &view).expect("a table is shown")
    }

    /// Selects from one cell to another, and has the keyboard there.
    fn select(&mut self, from: (usize, usize), to: (usize, usize)) {
        let rows = self.rows();
        self.visual.update(|window, cx| {
            rows.update(cx, |rows, cx| {
                rows.select(from, to, window, cx);
                rows.focus(window, cx);
            });
        });
        frame(&mut self.visual);
    }

    fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            glint::press(&mut self.visual, key);
            frame(&mut self.visual);
        }
    }

    fn type_in(&mut self, text: &str) {
        for letter in text.chars() {
            self.visual
                .update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
        }
        frame(&mut self.visual);
    }

    /// Writes `text` into the cell at `at`, and ends with Enter.
    fn write(&mut self, at: (usize, usize), text: &str) {
        self.select(at, at);
        self.press("f2");
        self.type_in(text);
        self.press("enter");
    }

    /// Goes on until the button to save says that so many rows are changed.
    #[track_caller]
    fn counts(&mut self, count: usize) {
        let expected = if count == 0 {
            "Save".into()
        } else {
            format!("Save ({count})")
        };
        until(&mut self.visual, |visual| label(visual, "fg-database-save") == expected);
    }

    /// What is in the database, as another program sees it.
    fn there(&self) -> Vec<String> {
        let rows = self
            .other()
            .rows("SELECT * FROM people ORDER BY id", &[])
            .expect("read");
        rows.iter()
            .map(|row| Vec::from_iter(row.iter().map(fg_database::text_of)).join("|"))
            .collect()
    }

    #[track_caller]
    fn becomes(&mut self, expected: &[&str]) {
        let since = Instant::now();
        loop {
            frame(&mut self.visual);
            let there = self.there();
            if there == expected {
                return;
            }
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "{there:?} instead of {expected:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn view(&self) -> Entity<DatabaseWindow> {
        self.view.clone().expect("it is there until the end")
    }

    fn other(&self) -> &Connection {
        self.other.as_ref().expect("it is open until the end")
    }

    fn run(&self, sql: &str) {
        self.other().run(sql, &[]).expect(sql);
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.other = None;
        if let Some(view) = self.view.take()
            && !std::thread::panicking()
        {
            close(&mut self.visual, view, &self.folder);
        }
    }
}

#[gpui_kit::test]
fn cells_are_changed_with_the_keyboard_and_written_together(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 1), "Maier");
    it.counts(1);
    // Enter goes to the cell under it and doesn't open that one.
    it.press("f2");
    it.type_in("Schultze");
    it.press("tab");
    // Tab opens the next one.
    it.type_in("44");
    it.press("tab");
    it.type_in("never");
    it.press("escape");
    it.shows(&["1|Maier|30|x", "2|Schultze|44|y", "3|Abel|50|z"]);
    it.counts(2);
    assert_eq!(
        it.there(),
        ["1|Meier|30|x", "2|Schulz||y", "3|Abel|50|z"],
        "nothing is written yet"
    );
    assert!(it.visual.update(|_, cx| has_unsaved(cx)));
    it.press("ctrl-s");
    it.becomes(&["1|Maier|30|x", "2|Schultze|44|y", "3|Abel|50|z"]);
    it.counts(0);
    let types = it
        .other()
        .rows("SELECT typeof(age) FROM people WHERE id = 2", &[])
        .expect("read");
    assert_eq!(types, [[Value::Text("integer".into())]]);
    assert!(!it.visual.update(|_, cx| has_unsaved(cx)));
    it.shows(&["1|Maier|30|x", "2|Schultze|44|y", "3|Abel|50|z"]);
}

#[gpui_kit::test]
fn a_box_that_is_left_as_it_was_changes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    for at in [(1, 2), (0, 1)] {
        it.select(at, at);
        it.press("f2 enter");
    }
    it.shows(BEFORE);
    it.counts(0);
    // A click somewhere else takes what was written.
    it.select((0, 1), (0, 1));
    it.press("f2");
    it.type_in("Q");
    let rows = it.rows();
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.focus(window, cx)));
    it.counts(1);
    it.shows(&["1|Q|30|x", BEFORE[1], BEFORE[2]]);
}

#[gpui_kit::test]
fn a_double_click_opens_the_box(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let at = glint::element(&mut it.visual, "Abel")
        .expect("a cell")
        .bounds()
        .center();
    glint::press_at(&mut it.visual, at, 1);
    glint::press_at(&mut it.visual, at, 2);
    frame(&mut it.visual);
    it.type_in("Kain");
    it.press("enter");
    it.shows(&[BEFORE[0], BEFORE[1], "3|Kain|50|z"]);
}

#[gpui_kit::test]
fn steps_are_taken_back_and_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 1), "A");
    it.select((1, 2), (2, 3));
    it.press("delete");
    let all = ["1|A|30|x", "2|Schulz|NULL|NULL", "3|Abel|NULL|NULL"];
    it.shows(&all);
    it.press("ctrl-z");
    it.shows(&["1|A|30|x", BEFORE[1], BEFORE[2]]);
    it.press("ctrl-z");
    it.shows(BEFORE);
    it.counts(0);
    it.press("ctrl-y ctrl-y");
    it.shows(&all);
    it.counts(3);
    glint::click(&mut it.visual, "fg-database-discard");
    glint::click(&mut it.visual, "confirm-ok");
    it.shows(BEFORE);
    it.counts(0);
    assert!(greyed(&mut it.visual, "fg-database-undo"));
}

#[gpui_kit::test]
fn rows_are_added_doubled_and_deleted(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    glint::click(&mut it.visual, "fg-database-add");
    it.counts(1);
    // The new row is selected, behind its number.
    it.press("f2");
    it.type_in("Neu");
    it.press("enter");
    it.shows(&[BEFORE[0], BEFORE[1], BEFORE[2], "Automatic|Neu|NULL|'none'"]);
    let menu = |it: &mut Opened, cell: &str, wish: &str| {
        let at = glint::element(&mut it.visual, cell).expect(cell).bounds().center();
        it.visual
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        it.visual
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        frame(&mut it.visual);
        glint::click_label(&mut it.visual, wish);
        frame(&mut it.visual);
    };
    menu(&mut it, "Meier", "Duplicate rows");
    it.counts(2);
    it.write((4, 1), "Copy");
    menu(&mut it, "Schulz", "Delete rows");
    it.counts(3);
    // The keyboard does the same.
    it.select((2, 1), (2, 1));
    it.press("ctrl-d");
    it.counts(4);
    it.press("ctrl-delete");
    it.counts(3);
    it.press("ctrl-s");
    it.becomes(&["1|Meier|30|x", "3|Abel|50|z", "4|Neu||none", "5|Copy|30|x"]);
    it.shows(&["1|Meier|30|x", "3|Abel|50|z", "4|Neu|NULL|none", "5|Copy|30|x"]);
}

#[gpui_kit::test]
fn what_is_pasted_fills_cells_and_new_rows(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.select((2, 1), (2, 1));
    let rows = it.rows();
    let paste = |it: &mut Opened, text: &str| {
        it.visual
            .update(|window, cx| rows.update(cx, |rows, cx| rows.write(text, window, cx)));
        frame(&mut it.visual);
    };
    paste(&mut it, "B\t\tn\tleft out\r\nC\t7\t\r\n");
    it.shows(&[BEFORE[0], BEFORE[1], "3|B|NULL|n", "Automatic|C|7|NULL"]);
    it.select((0, 2), (1, 2));
    paste(&mut it, "9");
    it.shows(&["1|Meier|9|x", "2|Schulz|9|y", "3|B|NULL|n", "Automatic|C|7|NULL"]);
    // What is copied has the changes.
    it.select((1, 1), (3, 2));
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.copy(false, window, cx)));
    until(&mut it.visual, |visual| {
        glint::clipboard_text(visual).as_deref() == Some("Schulz\t9\r\nB\t\r\nC\t7")
    });
}

#[gpui_kit::test]
fn a_row_that_breaks_a_rule_is_shown_and_nothing_is_written(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 2), "31");
    it.write((2, 1), "Schulz");
    let view = it.view();
    filter(&mut it.visual, &view, "Meier");
    drop(view);
    it.shows(&["1|Meier|31|x"]);
    it.press("ctrl-s");
    let says =
        "Nothing was saved. The database doesn't take the row 3 of people: UNIQUE constraint failed: people.name";
    until(&mut it.visual, |visual| label(visual, "fg-database-trouble") == says);
    // The filter that hid it is gone.
    it.shows(&["1|Meier|31|x", BEFORE[1], "3|Schulz|50|z"]);
    assert_eq!(it.there(), ["1|Meier|30|x", "2|Schulz||y", "3|Abel|50|z"]);
    assert_eq!(
        std::fs::read_dir(&it.copies).expect("the folder").count(),
        0,
        "no copy is left"
    );
    it.press("ctrl-z");
    it.counts(1);
    it.press("ctrl-s");
    it.becomes(&["1|Meier|31|x", "2|Schulz||y", "3|Abel|50|z"]);
    until(&mut it.visual, |visual| label(visual, "fg-database-trouble").is_empty());
}

#[gpui_kit::test]
fn what_others_wrote_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 1), "Mine");
    it.write((0, 2), "31");
    it.write((1, 1), "Too");
    it.run("UPDATE people SET name = 'Theirs' WHERE id = 1");
    it.press("ctrl-s");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-theirs"));
    let said = glint::by_id(&mut it.visual, "confirm");
    let said = said.description().unwrap_or_default().to_string();
    assert!(
        said.contains("people, row 1, name: theirs is “Theirs”, yours is “Mine”."),
        "{said}"
    );
    assert!(!said.contains("Too"));
    assert_eq!(it.there()[1], "2|Schulz||y");
    glint::click(&mut it.visual, "fg-database-theirs");
    // Only the cell that is about gives way.
    it.shows(&["1|Theirs|31|x", "2|Too|NULL|y", BEFORE[2]]);
    it.write((0, 1), "Mine");
    it.run("UPDATE people SET name = 'Again' WHERE id = 1");
    it.press("ctrl-s");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-mine"));
    glint::click(&mut it.visual, "fg-database-mine");
    it.becomes(&["1|Mine|31|x", "2|Too||y", "3|Abel|50|z"]);
}

#[gpui_kit::test]
fn another_row_with_the_same_number_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    // The window still shows the one that was there before.
    it.run("DELETE FROM people WHERE id = 3");
    it.run("INSERT INTO people VALUES (3, 'Kain', 50, 'z')");
    it.write((2, 2), "51");
    it.select((1, 0), (1, 0));
    it.press("ctrl-s");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-theirs"));
    let said = glint::by_id(&mut it.visual, "confirm");
    let said = said.description().unwrap_or_default().to_string();
    assert!(
        said.contains("people, row 3: something else in it was changed"),
        "{said}"
    );
    glint::click(&mut it.visual, "fg-database-theirs");
    it.shows(&[BEFORE[0], BEFORE[1], "3|Kain|50|z"]);
    it.counts(0);
}

#[gpui_kit::test]
fn a_box_stays_open_when_the_rows_are_read_anew(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.select((1, 1), (1, 1));
    it.press("f2");
    it.type_in("Sch");
    // Its row is another place further down then.
    it.run("INSERT INTO people VALUES (0, 'First', 1, 'a')");
    it.press("f5");
    it.shows(&["0|First|1|a", BEFORE[0], BEFORE[1], BEFORE[2]]);
    it.type_in("ulze");
    it.press("enter");
    it.shows(&["0|First|1|a", BEFORE[0], "2|Schulze|NULL|y", BEFORE[2]]);
    // What was written isn't lost with the row either.
    it.select((3, 1), (3, 1));
    it.press("f2");
    it.type_in("Kain");
    it.run("DELETE FROM people WHERE id = 3");
    it.press("f5");
    it.shows(&["0|First|1|a", BEFORE[0], "2|Schulze|NULL|y"]);
    it.counts(2);
}

#[gpui_kit::test]
fn what_cant_be_changed_is_told_and_nothing_else_is_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let long = "x".repeat(600);
    let sql = [
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT)",
        &format!("INSERT INTO people VALUES (1, '{long}'), (2, CAST(x'4de4' AS TEXT))"),
    ];
    let mut it = Opened::with(
        cx,
        &sql,
        &[&format!("1|{}", "x".repeat(fg_database::SHORT)), "2|M\u{fffd}"],
    );
    it.run("DELETE FROM people WHERE id = 1");
    it.select((0, 1), (0, 1));
    it.press("delete");
    until(&mut it.visual, |visual| glint::notices(visual) == 1);
    it.counts(0);
    // A letter of it is lost once it is read as UTF-8, so nothing of it is written back.
    it.select((1, 1), (1, 1));
    it.press("f2");
    it.type_in("A");
    it.press("enter");
    it.counts(0);
    it.press("ctrl-d");
    until(&mut it.visual, |visual| glint::notices(visual) == 2);
    it.counts(0);
}

#[gpui_kit::test]
fn someone_who_goes_on_writing_after_saving_is_asked_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let sql = [
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT, age INT)",
        "INSERT INTO people VALUES (1, 'one\ntwo', 1), (2, 'b', 2)",
    ];
    let mut it = Opened::with(cx, &sql, &["1|one\ntwo|1", "2|b|2"]);
    let rows = it.rows();
    it.select((0, 1), (0, 1));
    it.press("f2");
    for (text, name) in [("three\nfour", "1|three\nfour|1"), ("five\nsix", "1|five\nsix|1")] {
        until(&mut it.visual, |visual| {
            visual.update(|_, cx| rows.read(cx).cell_text(cx)).is_some()
        });
        it.visual
            .update(|window, cx| rows.update(cx, |rows, cx| rows.type_in_cell(text, window, cx)));
        it.press("ctrl-s");
        it.becomes(&[name, "2|b|2"]);
    }
    it.counts(0);
    // In the table it is the same, however soon it is.
    for (text, age) in [("7", "7"), ("8", "8")] {
        it.select((0, 2), (0, 2));
        until(&mut it.visual, |visual| {
            glint::press(visual, "f2");
            frame(visual);
            visual.update(|_, cx| rows.read(cx).is_editing(cx))
        });
        it.type_in(text);
        it.press("enter");
        it.press("ctrl-s");
        it.becomes(&[&format!("1|five\nsix|{age}"), "2|b|2"]);
    }
    // A box that is open while it is written knows nothing newer, and doesn't take that for another program's.
    it.select((1, 2), (1, 2));
    until(&mut it.visual, |visual| {
        glint::press(visual, "f2");
        frame(visual);
        visual.update(|_, cx| rows.read(cx).is_editing(cx))
    });
    it.run("UPDATE people SET age = 3 WHERE id = 2");
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.was_saved(window, cx)));
    it.type_in("4");
    it.press("enter");
    it.press("ctrl-s");
    it.becomes(&["1|five\nsix|8", "2|b|4"]);
    assert!(!glint::has_id(&mut it.visual, "fg-database-theirs"));
}

#[gpui_kit::test]
fn beside_the_table_another_row_isnt_taken_for_it_either(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let rows = it.rows();
    it.run("DELETE FROM people WHERE id = 3");
    it.run("INSERT INTO people VALUES (3, 'Kain', 50, 'z')");
    it.select((2, 3), (2, 3));
    until(&mut it.visual, |visual| {
        visual.update(|_, cx| rows.read(cx).cell_text(cx)).as_deref() == Some("z")
    });
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.type_in_cell("mine", window, cx)));
    it.press("ctrl-s");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-theirs"));
    glint::click(&mut it.visual, "fg-database-theirs");
    it.shows(&[BEFORE[0], BEFORE[1], "3|Kain|50|z"]);
    assert_eq!(it.there()[2], "3|Kain|50|z");
}

#[gpui_kit::test]
fn the_same_row_stays_selected_when_others_come_before_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.select((1, 1), (1, 1));
    it.run("INSERT INTO people VALUES (0, 'First', 1, 'a')");
    it.press("f5");
    it.shows(&["0|First|1|a", BEFORE[0], BEFORE[1], BEFORE[2]]);
    it.press("ctrl-delete");
    it.counts(1);
    it.press("ctrl-s");
    it.becomes(&["0|First|1|a", BEFORE[0], BEFORE[2]]);
}

#[gpui_kit::test]
fn a_copied_cell_is_one_cell_and_bytes_stay_bytes(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let sql = [
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT, data)",
        "INSERT INTO people VALUES (1, '\"one\"' || char(13, 10) || 'a' || char(9) || 'b', x'00FF'), (2, 'two', NULL)",
        "INSERT INTO people VALUES (3, 'three', 7)",
    ];
    let mut it = Opened::with(cx, &sql, &["1|\"one\"\r\na\tb|2 B", "2|two|NULL", "3|three|7"]);
    let copy = |it: &mut Opened, from, to, expected: &str| {
        it.select(from, to);
        it.press("ctrl-c");
        until(&mut it.visual, |visual| {
            glint::clipboard_text(visual).as_deref() == Some(expected)
        });
    };
    copy(&mut it, (0, 1), (0, 1), "\"one\"\r\na\tb");
    it.select((1, 1), (1, 1));
    it.press("ctrl-v");
    it.counts(1);
    copy(&mut it, (0, 1), (0, 2), "\"\"\"one\"\"\r\na\tb\"\tX'00FF'");
    it.select((2, 1), (2, 1));
    it.press("ctrl-v");
    it.counts(2);
    it.press("ctrl-s");
    it.counts(0);
    let rows = it.other().rows("SELECT name, data FROM people", &[]).expect("read");
    let one = Value::Text("\"one\"\r\na\tb".into());
    let bytes = Value::Blob(vec![0, 255], 2);
    assert_eq!(
        rows,
        [[one.clone(), bytes.clone()], [one.clone(), Value::Null], [one, bytes]]
    );
}

#[gpui_kit::test]
fn a_step_isnt_taken_again_in_a_table_that_is_another_one(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 2), "31");
    it.press("ctrl-z");
    it.counts(0);
    it.run("ALTER TABLE people DROP COLUMN age");
    it.press("f5");
    it.shows(&["1|Meier|x", "2|Schulz|y", "3|Abel|z"]);
    assert!(greyed(&mut it.visual, "fg-database-redo"));
    it.press("ctrl-y");
    it.counts(0);
}

#[gpui_kit::test]
fn a_locked_database_is_told_with_who_has_it_open(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 1), "Mine");
    it.run("BEGIN IMMEDIATE");
    it.press("ctrl-s");
    until(&mut it.visual, |visual| {
        label(visual, "fg-database-trouble").ends_with("These have it open: Another")
    });
    it.counts(1);
    it.run("COMMIT");
    it.press("ctrl-s");
    it.becomes(&["1|Mine|30|x", "2|Schulz||y", "3|Abel|50|z"]);
}

#[gpui_kit::test]
fn the_state_before_the_first_save_comes_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    assert!(!glint::has_id(&mut it.visual, "fg-database-back"));
    for (count, name) in [(1, "One"), (2, "Two")] {
        it.write((0, 1), name);
        it.press("ctrl-s");
        it.becomes(&[&format!("1|{name}|30|x"), "2|Schulz||y", "3|Abel|50|z"]);
        it.counts(0);
        let copies = std::fs::read_dir(&it.copies).expect("the folder").count();
        assert_eq!(copies, 1, "only the first time, and this is number {count}");
    }
    glint::click(&mut it.visual, "fg-database-back");
    glint::click_label(&mut it.visual, "Put back");
    it.becomes(&["1|Meier|30|x", "2|Schulz||y", "3|Abel|50|z"]);
    it.shows(BEFORE);
}

#[gpui_kit::test]
fn no_copy_leaves_a_folder_with_a_password(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let place = it.folder.path().to_str().expect("a name").to_uppercase();
    let open = locked::Open {
        folder: "C:\\encrypted".into(),
        name: "Mine".into(),
        place: Location::from_path(place),
    };
    it.visual.update(|_, cx| locked::show(vec![open], cx));
    it.write((0, 1), "Mine");
    it.press("ctrl-s");
    glint::click(&mut it.visual, "fg-database-copy-cancel");
    assert_eq!(it.there()[0], "1|Meier|30|x");
    it.press("ctrl-s");
    glint::click(&mut it.visual, "fg-database-without-copy");
    it.becomes(&["1|Mine|30|x", "2|Schulz||y", "3|Abel|50|z"]);
    // It asks only once.
    it.write((1, 1), "Too");
    it.press("ctrl-s");
    it.becomes(&["1|Mine|30|x", "2|Too||y", "3|Abel|50|z"]);
    assert!(!it.copies.exists());
}

#[gpui_kit::test]
fn a_window_with_changes_asks_before_it_closes(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    // What is still in the box counts too.
    it.select((0, 1), (0, 1));
    it.press("f2");
    it.type_in("Mine");
    it.press("ctrl-w");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-close-save"));
    glint::click(&mut it.visual, "fg-database-close-cancel");
    assert_eq!(it.visual.windows().len(), 1);
    let main = it.visual.update(crate::closing::may_close);
    assert!(!main, "the main window asks too");
    it.press("escape");
    it.press("ctrl-w");
    glint::click(&mut it.visual, "fg-database-close-save");
    let since = Instant::now();
    while it.there()[0] != "1|Mine|30|x" || !it.visual.windows().is_empty() {
        it.visual.run_until_parked();
        assert!(since.elapsed() < Duration::from_secs(20), "{:?}", it.there());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!cx.update(|cx| has_unsaved(cx)));
}

#[gpui_kit::test]
fn a_long_text_is_changed_beside_the_table(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let sql = [
        "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT)",
        "INSERT INTO people VALUES (1, 'one' || char(13, 10) || 'two'), (2, '{\"n\":1,' || char(10) || '\"m\":2}')",
    ];
    let mut it = Opened::with(cx, &sql, &["1|one\r\ntwo", "2|{\"n\":1,\n\"m\":2}"]);
    let rows = it.rows();
    let text = |visual: &mut VisualTestContext| visual.update(|_, cx| rows.read(cx).cell_text(cx));
    it.select((0, 1), (0, 1));
    it.press("f2");
    until(&mut it.visual, |visual| {
        text(visual).is_some_and(|text| text.starts_with("one"))
    });
    frame(&mut it.visual);
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.type_in_cell("one\nthree", window, cx)));
    // Another cell is looked at, so this one is done.
    it.select((1, 1), (1, 1));
    it.shows(&["1|one\r\nthree", "2|{\"n\":1,\n\"m\":2}"]);
    // JSON is changed as it is in the cell, not as it is laid out.
    it.press("f2");
    until(&mut it.visual, |visual| {
        text(visual).as_deref() == Some("{\"n\":1,\n\"m\":2}")
    });
    it.select((0, 0), (0, 0));
    it.counts(1);
    it.select((1, 1), (1, 1));
    it.press("f2");
    until(&mut it.visual, |visual| {
        text(visual).as_deref() == Some("{\"n\":1,\n\"m\":2}")
    });
    it.visual
        .update(|window, cx| rows.update(cx, |rows, cx| rows.type_in_cell("{\"n\":3}", window, cx)));
    glint::click(&mut it.visual, "fg-database-cell-json");
    it.counts(2);
    it.press("ctrl-s");
    it.becomes(&["1|one\r\nthree", "2|{\"n\":3}"]);
}

#[gpui_kit::test]
fn what_has_no_keys_or_is_a_view_isnt_changed(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let sql = [
        "CREATE VIEW cities AS SELECT 'Mannheim' AS name",
        "CREATE TABLE made(id INTEGER PRIMARY KEY, twice AS (id * 2))",
        "INSERT INTO made VALUES (4)",
        "CREATE VIRTUAL TABLE words USING fts5(word)",
        "INSERT INTO words VALUES ('Quadrat')",
    ];
    let mut it = Opened::with(cx, &sql, &["4|8"]);
    // What the database works out isn't changed either.
    it.write((0, 1), "9");
    it.counts(0);
    glint::click(&mut it.visual, table("cities"));
    it.shows(&["Mannheim"]);
    it.write((0, 0), "Mainz");
    it.press("delete");
    it.counts(0);
    assert!(greyed(&mut it.visual, "fg-database-add"));
    // A search for words may have an index that knows nothing of it.
    glint::click(&mut it.visual, table("words"));
    it.shows(&["Quadrat"]);
    it.write((0, 0), "Mainz");
    it.counts(0);
}

#[gpui_kit::test]
fn a_database_on_another_computer_is_told(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    for is_remote in [false, true] {
        let folder = Folder::new();
        let (path, other) = made(&folder, PEOPLE);
        drop(other);
        let host = Rc::new(FakeHost {
            is_remote,
            ..FakeHost::default()
        });
        let (mut visual, view) = opened(cx, path, &host);
        shows(&mut visual, &view, BEFORE);
        let said = glint::has_id(&mut visual, "fg-database-note");
        assert_eq!(said, is_remote);
        close(&mut visual, view, &folder);
    }
}

#[gpui_kit::test]
fn a_table_that_was_built_anew_keeps_the_changes_until_they_are_discarded(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.write((0, 1), "Mine");
    it.run("ALTER TABLE people DROP COLUMN age");
    it.press("f5");
    it.press("ctrl-s");
    until(&mut it.visual, |visual| {
        label(visual, "fg-database-trouble").contains("has changed how people is built")
    });
    it.counts(1);
    glint::click(&mut it.visual, "fg-database-discard");
    glint::click(&mut it.visual, "confirm-ok");
    it.shows(&["1|Meier|x", "2|Schulz|y", "3|Abel|z"]);
}
