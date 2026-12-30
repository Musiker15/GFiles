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
        until(&mut self.visual, |visual| {
            glint::has_id(visual, "fg-database-sql-said") && label(visual, "fg-database-sql-said") == expected
        });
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
    let selected = it.sql(|sql, cx| sql.editor().read(cx).selected_value().to_string());
    assert_eq!(selected, "INSERT INTO people(id) VALUES (2);");
    // It wasn't run, so it isn't kept.
    assert_eq!(it.host.history.borrow().len(), 1);
    it.run("ROLLBACK", "ctrl-enter");
    it.says("GFiles runs all of it as one transaction, so ROLLBACK can't be used here. Nothing was changed.");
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
    it.says("Nothing was changed: It was stopped.");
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

#[gpui_kit::test]
fn of_a_folder_with_a_password_nothing_is_kept(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    cx.update(|cx| {
        let open = locked::Open {
            folder: "C:\\encrypted".into(),
            name: "Mine".into(),
            place: Location::from_path(folder.path().to_str().expect("a name").to_owned()),
        };
        locked::show(vec![open], cx);
    });
    let mut it = Opened::with(cx, folder, &["SELECT 'before'"]);
    assert!(it.sql(|sql, _| sql.history().is_empty()));
    it.run("SELECT 1", "ctrl-enter");
    it.says("1 row");
    assert_eq!(*it.host.history.borrow(), ["SELECT 'before'"]);
}
