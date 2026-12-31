//! SQL that someone writes in the window, and what becomes of it.

use super::*;
use crate::locked;
use glint_model::location::Location;

/// A window with the box for SQL open.
struct Opened {
    copies: PathBuf,
    /// Another program that has the database open, until the end.
    other: Option<Connection>,
    host: Rc<FakeHost>,
    visual: VisualTestContext,
    view: Option<Entity<DatabaseWindow>>,
    folder: Folder,
}

impl Opened {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(cx, Folder::new(), &["SELECT 'before'"])
    }

    fn with(cx: &mut TestAppContext, folder: Folder, history: &[&str]) -> Self {
        let (path, other) = made(&folder, SHOP);
        let copies = folder.path().join("copies").join("of it");
        let host = Rc::new(FakeHost {
            copies: Some(copies.clone()),
            history: RefCell::new(history.iter().map(|sql| (*sql).to_owned()).collect()),
            ..FakeHost::default()
        });
        let (mut visual, view) = opened(cx, path, &host);
        until(&mut visual, |visual| glint::has_id(visual, "fg-database-tab-sql"));
        glint::click(&mut visual, "fg-database-tab-sql");
        frame(&mut visual);
        Self {
            copies,
            other: Some(other),
            host,
            visual,
            view: Some(view),
            folder,
        }
    }

    fn view(&self) -> Entity<DatabaseWindow> {
        self.view.clone().expect("it is there until the end")
    }

    fn sql<R>(&mut self, asks: impl FnOnce(&crate::database::SqlView, &mut App) -> R) -> R {
        let view = self.view();
        self.visual.update(|_, cx| {
            let sql = view.read(cx).sql().expect("the box is there");
            sql.update(cx, |sql, cx| asks(sql, cx))
        })
    }

    /// Puts `text` in the box, with the cursor where `|` is in it, and presses `keys`.
    fn run(&mut self, text: &str, keys: &str) {
        let at = text.find('|').unwrap_or(text.len());
        let view = self.view();
        self.visual.update(|window, cx| {
            let sql = view.read(cx).sql().expect("the box is there");
            let editor = sql.read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                editor.set_value(text.replace('|', ""), window, cx);
                editor.set_selected_range(at..at, cx);
                editor.focus(window, cx);
            });
        });
        frame(&mut self.visual);
        glint::press(&mut self.visual, keys);
        frame(&mut self.visual);
    }

    fn text(&mut self) -> String {
        self.sql(|sql, cx| sql.editor().read(cx).value().to_string())
    }

    #[track_caller]
    fn says(&mut self, expected: &str) {
        let since = Instant::now();
        let mut said = String::new();
        while said != expected {
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "it says {said:?} and not {expected:?}"
            );
            frame(&mut self.visual);
            if glint::has_id(&mut self.visual, "fg-database-sql-said") {
                said = label(&mut self.visual, "fg-database-sql-said");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn lines(&mut self) -> Option<Vec<String>> {
        self.sql(|sql, cx| sql.result().map(|result| result.read(cx).lines(cx)))
    }

    fn names(&self) -> String {
        let other = self.other.as_ref().expect("it is open until the end");
        let rows = other.rows("SELECT name FROM people ORDER BY id", &[]).expect("read");
        Vec::from_iter(rows.iter().map(|row| fg_database::text_of(&row[0]))).join(",")
    }

    fn count_copies(&self) -> usize {
        std::fs::read_dir(&self.copies).map_or(0, Iterator::count)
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
fn the_statement_with_the_cursor_is_run_or_all_of_them(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let sql = "SELECT 1; SELECT| name, id FROM people WHERE id < 3; SELECT 3 AS three";
    it.run(sql, "ctrl-enter");
    it.says("2 rows");
    assert_eq!(it.lines(), Some(vec!["Meier|1".into(), "Schulz|2".into()]));
    it.run(sql, "ctrl-shift-enter");
    it.says("1 row");
    assert_eq!(it.lines(), Some(vec!["3".into()]));
    // What was run last is the first of what was run before.
    let kept = it.host.history.borrow().clone();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[1], "SELECT name, id FROM people WHERE id < 3;");
    assert_eq!(kept[2], "SELECT 'before'");
    it.run(" -- nothing", "ctrl-enter");
    it.says("There is nothing to run.");
    assert_eq!(it.count_copies(), 0);
}

#[gpui_kit::test]
fn a_cell_of_the_result_is_shown_whole_and_copied(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run("SELECT hex(zeroblob(300)) AS long, 2 AS two", "ctrl-enter");
    it.says("1 row");
    let result = it.sql(|sql, _| sql.result().cloned()).expect("a result");
    it.visual
        .update(|window, cx| result.update(cx, |result, cx| result.select(0, 0, window, cx)));
    frame(&mut it.visual);
    let shown = it.visual.update(|_, cx| result.read(cx).cell_text(cx));
    assert_eq!(shown.map(|text| text.len()), Some(600));
    glint::press(&mut it.visual, "ctrl-c");
    until(&mut it.visual, |visual| {
        glint::clipboard_text(visual).is_some_and(|text| text.len() == 600)
    });
}

#[gpui_kit::test]
fn what_it_changes_is_in_the_tables_and_leads_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run("UPDATE people SET name = 'Maier' WHERE id = 1", "ctrl-enter");
    it.says("Rows changed: 1");
    assert_eq!((it.names().as_str(), it.count_copies()), ("Maier,Schulz,Abel", 1));
    // One copy is enough, as with saving.
    it.run("DELETE FROM people WHERE id = 3 RETURNING name", "ctrl-enter");
    it.says("Rows changed: 1 · 1 row");
    assert_eq!((it.names().as_str(), it.count_copies()), ("Maier,Schulz", 1));
    let view = it.view();
    // Its rows are shown once it is clicked, and not SQL any more.
    glint::click(&mut it.visual, table("people"));
    shows(&mut it.visual, &view, &["1|Maier|Mannheim", "2|Schulz|NULL"]);
    assert!(glint::has_id(&mut it.visual, "fg-database-back"));
}

#[gpui_kit::test]
fn what_deletes_everything_is_asked_about(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    for sql in [
        "DELETE FROM people",
        "UPDATE people SET name = 'x'",
        "DROP TABLE people",
    ] {
        it.run(sql, "ctrl-enter");
        until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-sql-cancel"));
        let said = glint::by_id(&mut it.visual, "confirm")
            .description()
            .unwrap_or_default()
            .to_string();
        assert!(said.contains(sql), "{said}");
        glint::click(&mut it.visual, "fg-database-sql-cancel");
        until(&mut it.visual, |visual| {
            !glint::has_id(visual, "fg-database-sql-cancel")
        });
        assert_eq!(it.names(), "Meier,Schulz,Abel");
    }
    it.run("DELETE FROM people", "ctrl-enter");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-sql-sure"));
    glint::click(&mut it.visual, "fg-database-sql-sure");
    it.says("Rows changed: 3");
    assert_eq!(it.names(), "");
}

#[gpui_kit::test]
fn what_fails_changes_nothing_and_is_shown(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run(
        "DELETE FROM people WHERE id = 1; INSERT INTO people(id) VALUES (2); SELECT 1",
        "ctrl-shift-enter",
    );
    it.says("Nothing was changed: UNIQUE constraint failed: people.id");
    assert_eq!((it.names().as_str(), it.count_copies()), ("Meier,Schulz,Abel", 0));
    let cursor = it.sql(|sql, cx| sql.editor().read(cx).selected_range());
    assert_eq!(cursor, 33..33);
    // It wasn't run, so it isn't kept.
    assert_eq!(it.host.history.borrow().len(), 1);
    it.run("ROLLBACK", "ctrl-enter");
    it.says("GFiles runs all of it as one transaction, so ROLLBACK can't be used here. Nothing was changed.");
    it.run("DELETE FROM people WHERE id = 1; VACUUM", "ctrl-shift-enter");
    it.says("This can only be run by itself, not together with other statements. Nothing was changed.");
    it.run("PRAGMA journal_mode = WAL", "ctrl-enter");
    it.says("Rows changed: 0 · 1 row");
    it.run("PRAGMA journal_mode = DELETE", "ctrl-enter");
    it.says("This can only be changed while nothing else has the database open, and this window has it open itself. Nothing was changed.");
}

#[gpui_kit::test]
fn what_never_ends_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) DELETE FROM people WHERE id > (SELECT max(i) FROM n)",
        "ctrl-enter",
    );
    it.says("Running…");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-sql-stop"));
    glint::click(&mut it.visual, "fg-database-sql-stop");
    it.says("It was stopped. Nothing was changed.");
    assert_eq!((it.names().as_str(), it.count_copies()), ("Meier,Schulz,Abel", 0));
    // It goes on afterwards.
    it.run("SELECT 1", "ctrl-enter");
    it.says("1 row");
}

#[gpui_kit::test]
fn a_suggestion_is_taken_with_enter(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run("SELECT | FROM people", "n");
    it.visual.simulate_input("am");
    // It is asked for a moment after the last letter.
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(500) {
        frame(&mut it.visual);
        std::thread::sleep(Duration::from_millis(10));
    }
    glint::press(&mut it.visual, "enter");
    frame(&mut it.visual);
    assert_eq!(it.text(), "SELECT name FROM people");
}

/// Has `folder` be one with a password that is open.
pub(super) fn lock(folder: &Folder, cx: &mut App) {
    let open = locked::Open {
        folder: "C:\\encrypted".into(),
        name: "Mine".into(),
        place: Location::from_path(folder.path().to_str().expect("a name").to_owned()),
    };
    locked::show(vec![open], cx);
}

#[gpui_kit::test]
fn of_a_folder_with_a_password_nothing_is_kept(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    cx.update(|cx| lock(&folder, cx));
    let mut it = Opened::with(cx, folder, &["SELECT 'before'"]);
    assert!(it.sql(|sql, _| sql.history().is_empty()));
    it.run("SELECT 'secret'", "ctrl-enter");
    it.says("1 row");
    // Not even once the folder is locked, with the window still there.
    it.visual.update(|_, cx| locked::show(Vec::new(), cx));
    it.run("SELECT 1", "ctrl-enter");
    it.says("1 row");
    assert_eq!(*it.host.history.borrow(), ["SELECT 'before'"]);
}

#[gpui_kit::test]
fn no_copy_of_a_folder_with_a_password_is_made_for_sql(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    cx.update(|cx| lock(&folder, cx));
    let mut it = Opened::with(cx, folder, &[]);
    it.run("DELETE FROM people WHERE id = 1", "ctrl-enter");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-copy-cancel")
    });
    glint::click(&mut it.visual, "fg-database-copy-cancel");
    frame(&mut it.visual);
    assert_eq!(it.names(), "Meier,Schulz,Abel");
    it.run("DELETE FROM people WHERE id = 1", "ctrl-enter");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-without-copy")
    });
    glint::click(&mut it.visual, "fg-database-without-copy");
    it.says("Rows changed: 1");
    assert_eq!((it.names().as_str(), it.count_copies()), ("Schulz,Abel", 0));
}

#[gpui_kit::test]
fn without_a_copy_nothing_is_run_unless_someone_says_so(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    // There is a file where the folder should be.
    std::fs::write(it.copies.parent().expect("a folder"), "in the way").expect("written");
    it.run("DELETE FROM people WHERE id = 1", "ctrl-enter");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-copy-cancel")
    });
    assert_eq!(it.names(), "Meier,Schulz,Abel");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-without-copy")
    });
    glint::click(&mut it.visual, "fg-database-without-copy");
    it.says("Rows changed: 1");
    assert_eq!(it.names(), "Schulz,Abel");
}

#[gpui_kit::test]
fn the_way_back_leads_to_before_the_first_change_of_all(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    for (sql, names) in [
        ("UPDATE people SET name = 'One' WHERE id = 1", "One,Schulz,Abel"),
        ("UPDATE people SET name = 'Two' WHERE id = 1", "Two,Schulz,Abel"),
    ] {
        it.run(sql, "ctrl-enter");
        it.says("Rows changed: 1");
        assert_eq!(it.names(), names);
    }
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-back"));
    glint::click(&mut it.visual, "fg-database-back");
    glint::click_label(&mut it.visual, "Put back");
    let since = Instant::now();
    while it.names() != "Meier,Schulz,Abel" {
        frame(&mut it.visual);
        assert!(since.elapsed() < Duration::from_secs(20), "{}", it.names());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[gpui_kit::test]
fn the_window_closes_and_what_ran_changes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    // It waits for this lock, which goes away after the window has.
    let other = it.other.as_ref().expect("it is open");
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    it.run("DELETE FROM people WHERE id = 1", "ctrl-enter");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-sql-stop"));
    glint::press(&mut it.visual, "ctrl-w");
    let since = Instant::now();
    while !it.visual.windows().is_empty() {
        it.visual.run_until_parked();
        assert!(since.elapsed() < Duration::from_secs(20), "it is still open");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Nothing else has it any more.
    it.view = None;
    TestAppContext::update(&it.visual, |_| {});
    it.visual.run_until_parked();
    let other = it.other.as_ref().expect("it is open");
    other.run("COMMIT", &[]).expect("unlocked");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(it.names(), "Meier,Schulz,Abel");
}

#[gpui_kit::test]
fn nothing_is_saved_while_sql_is_written_and_the_other_way_round(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let view = it.view();
    // A cell is changed first, which the box for SQL tells.
    glint::click(&mut it.visual, table("people"));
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
    glint::click(&mut it.visual, "fg-database-tab-sql");
    until(&mut it.visual, |visual| {
        glint::has_id(visual, "fg-database-sql-unsaved")
    });
    let other = it.other.as_ref().expect("it is open");
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    it.run("DELETE FROM people WHERE id = 3", "ctrl-enter");
    until(&mut it.visual, |visual| !greyed(visual, "fg-database-sql-stop"));
    glint::press(&mut it.visual, "ctrl-s");
    until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-trouble"));
    assert_eq!(
        label(&mut it.visual, "fg-database-trouble"),
        "Nothing was saved, as SQL is running. Save again once it is done."
    );
    it.other
        .as_ref()
        .expect("it is open")
        .run("COMMIT", &[])
        .expect("unlocked");
    it.says("Rows changed: 1");
    // Now it is saved, and SQL has to wait.
    let other = it.other.as_ref().expect("it is open");
    other.run("BEGIN IMMEDIATE", &[]).expect("locked");
    glint::press(&mut it.visual, "ctrl-s");
    it.run("DELETE FROM people WHERE id = 2", "ctrl-enter");
    it.says("Nothing was run, as your changes are being saved. Run it again once they are.");
    it.other
        .as_ref()
        .expect("it is open")
        .run("COMMIT", &[])
        .expect("unlocked");
    let since = Instant::now();
    while it.names() != ",Schulz" {
        frame(&mut it.visual);
        assert!(since.elapsed() < Duration::from_secs(20), "{}", it.names());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(it.count_copies(), 1);
}

#[gpui_kit::test]
fn what_is_selected_is_run_and_its_fault_is_found(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    let text = "SELECT 'ä', 1; SELECT 2; SELECT absent FROM people";
    let view = it.view();
    let select = |range: std::ops::Range<usize>, it: &mut Opened| {
        it.visual.update(|window, cx| {
            let editor = view.read(cx).sql().expect("the box").read(cx).editor().clone();
            editor.update(cx, |editor, cx| {
                editor.set_value(text, window, cx);
                editor.set_selected_range(range, cx);
                editor.focus(window, cx);
            });
        });
        frame(&mut it.visual);
        glint::press(&mut it.visual, "ctrl-enter");
    };
    select(0..text.find(" SELECT absent").expect("there"), &mut it);
    it.says("1 row");
    assert_eq!(it.lines(), Some(vec!["2".into()]));
    let at = text.find("SELECT 2").expect("there");
    select(at..text.len(), &mut it);
    it.says("Nothing was run: no such column: absent");
    // The cursor is before it, and the next key writes nothing over.
    let cursor = it.sql(|sql, cx| sql.editor().read(cx).selected_range());
    let at = text.find("SELECT absent").expect("there");
    assert_eq!(cursor, at..at);
}

#[gpui_kit::test]
fn a_table_that_sql_makes_is_there_at_once(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    it.run(
        "CREATE TABLE zebras(stripes); INSERT INTO zebras VALUES (4)",
        "ctrl-shift-enter",
    );
    it.says("Rows changed: 1");
    until(&mut it.visual, |visual| glint::has_id(visual, table("zebras")));
    it.run("SELECT * FROM ze|", "left");
    it.run("SELECT * FROM z|", "e");
    // With the suggestions open it is run, and they aren't taken.
    let since = Instant::now();
    while since.elapsed() < Duration::from_millis(500) {
        frame(&mut it.visual);
        std::thread::sleep(Duration::from_millis(10));
    }
    glint::press(&mut it.visual, "ctrl-enter");
    it.says("Nothing was run: no such table: ze");
}

#[gpui_kit::test]
fn the_history_has_each_once_and_can_be_cleared(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut it = Opened::new(cx);
    for sql in ["SELECT 1", "SELECT 2", "SELECT 1"] {
        it.run(sql, "ctrl-enter");
        it.says("1 row");
        until(&mut it.visual, |visual| glint::has_id(visual, "fg-database-sql-said"));
    }
    assert_eq!(*it.host.history.borrow(), ["SELECT 1", "SELECT 2", "SELECT 'before'"]);
    let long = format!("SELECT '{}'", "a".repeat(20_000));
    it.run(&long, "ctrl-enter");
    it.says("1 row");
    assert_eq!(it.host.history.borrow().len(), 3, "it is too long to be kept");
    glint::click(&mut it.visual, "fg-database-sql-history");
    glint::click_label(&mut it.visual, "SELECT 2");
    frame(&mut it.visual);
    assert_eq!(it.text(), "SELECT 2");
    glint::click(&mut it.visual, "fg-database-sql-history");
    glint::click_label(&mut it.visual, "Clear history");
    frame(&mut it.visual);
    assert!(it.host.history.borrow().is_empty());
}
