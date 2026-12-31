//! The window for a database: what it shows of a real one, and what becomes of that when another program changes it.

mod edit;
mod sql;
mod structure;

use super::properties::Folder;
use crate::database::{DatabaseWindow, Host, Rows};
use crate::testing::{frame, greyed};
use glint_explorer::explorer;
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_model::format::format_count;
use glint_views::testing as glint;
use glint_win::sqlite::{Connection, Value};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// An app that has a place for what is saved.
#[derive(Default)]
struct FakeHost {
    to: Option<PathBuf>,
    rows: Option<PathBuf>,
    copies: Option<PathBuf>,
    is_remote: bool,
    history: RefCell<Vec<String>>,
    names: RefCell<Vec<String>>,
}

impl Host for FakeHost {
    fn save_as(&self, name: &str, _: &mut Window, _: &mut App) -> Task<Option<PathBuf>> {
        self.names.borrow_mut().push(name.to_owned());
        Task::ready(self.to.clone())
    }

    fn open_rows(&self, _: &mut Window, _: &mut App) -> Task<Option<PathBuf>> {
        Task::ready(self.rows.clone())
    }

    fn copies(&self) -> Option<PathBuf> {
        self.copies.clone()
    }

    fn is_remote(&self, _: &Path) -> bool {
        self.is_remote
    }

    fn history(&self, _: &Path) -> Vec<String> {
        self.history.borrow().clone()
    }

    fn keep_history(&self, _: &Path, history: Vec<String>, _: &mut App) {
        self.history.replace(history);
    }

    fn holders(&self, _: &Path, _: &mut App) -> Task<Vec<String>> {
        Task::ready(vec!["Another".into()])
    }
}

fn made(folder: &Folder, sql: &[&str]) -> (PathBuf, Connection) {
    let path = folder.path().join("shop.sqlite");
    let database = Connection::make(&path).expect("a database");
    // The window may be writing just then.
    database.wait_for_locks(Duration::from_secs(10));
    for sql in sql {
        database.run(sql, &[]).expect(sql);
    }
    (path, database)
}

const SHOP: &[&str] = &[
    "CREATE TABLE people(id INTEGER PRIMARY KEY, name TEXT, city TEXT)",
    "INSERT INTO people VALUES (1, 'Meier', 'Mannheim'), (2, 'Schulz', NULL), (3, 'Abel', 'Mainz')",
    "CREATE TABLE files(name TEXT, data)",
    "INSERT INTO files VALUES ('a', x'0102'), ('b', '{\"n\":1}')",
    "CREATE VIEW cities AS SELECT DISTINCT city FROM people WHERE city IS NOT NULL",
];

fn opened(cx: &mut TestAppContext, path: PathBuf, host: &Rc<FakeHost>) -> (VisualTestContext, Entity<DatabaseWindow>) {
    // The database answers from threads of its own.
    cx.executor().allow_parking();
    cx.update(glint::init);
    cx.update(|cx| explorer::init_with(cx, FakeDisk::default().source()));
    cx.update(fg_theme::init);
    let host = host.clone();
    let (mut visual, view) = glint::open_window(cx, move |window, cx| {
        cx.new(|cx| DatabaseWindow::new(path, host, window, cx))
    });
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    (visual, view)
}

/// Closes the window, and waits until its threads have let go of the `folder`, so that nothing of the test is left.
fn close(visual: &mut VisualTestContext, view: Entity<DatabaseWindow>, folder: &Folder) {
    drop(view);
    // The window may be gone already.
    if !visual.windows().is_empty() {
        visual.update(|window, _| window.remove_window());
    }
    // What was dropped outside of the app goes with its next update.
    TestAppContext::update(visual, |_| {});
    let since = Instant::now();
    while std::fs::remove_dir_all(folder.path()).is_err() && since.elapsed() < Duration::from_secs(5) {
        visual.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Goes on until `is_so`, which waits for the database's threads.
#[track_caller]
fn until(visual: &mut VisualTestContext, mut is_so: impl FnMut(&mut VisualTestContext) -> bool) {
    let since = Instant::now();
    loop {
        frame(visual);
        if is_so(visual) {
            return;
        }
        assert!(since.elapsed() < Duration::from_secs(20), "it doesn't come to that");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn rows(visual: &mut VisualTestContext, view: &Entity<DatabaseWindow>) -> Option<Entity<Rows>> {
    visual.update(|_, cx| view.read(cx).rows())
}

/// The cells shown, each row as one text.
fn texts(visual: &mut VisualTestContext, view: &Entity<DatabaseWindow>) -> Vec<String> {
    let Some(rows) = rows(visual, view) else {
        return Vec::new();
    };
    let texts = visual.update(|_, cx| rows.read(cx).texts(cx));
    texts.into_iter().map(|row| row.join("|")).collect()
}

#[track_caller]
fn shows(visual: &mut VisualTestContext, view: &Entity<DatabaseWindow>, expected: &[&str]) {
    let since = Instant::now();
    loop {
        frame(visual);
        let texts = texts(visual, view);
        if texts == expected {
            return;
        }
        assert!(
            since.elapsed() < Duration::from_secs(20),
            "{texts:?} instead of {expected:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn table(name: &str) -> ElementId {
    ElementId::from(format!("fg-database-table:{name}"))
}

/// What the element `id` is called, or nothing while it isn't there.
fn label(visual: &mut VisualTestContext, id: impl Into<ElementId>) -> String {
    let id = id.into();
    if !glint::has_id(visual, id.clone()) {
        return String::new();
    }
    glint::by_id(visual, id).label().unwrap_or_default().to_string()
}

/// Types `text` into the filter's box, and waits as long as the filter does.
fn filter(visual: &mut VisualTestContext, view: &Entity<DatabaseWindow>, text: &str) {
    let rows = rows(visual, view).expect("a table is shown");
    let text = text.to_owned();
    visual.update(|window, cx| {
        let value = rows.read(cx).filter().read(cx).value().clone();
        value.update(cx, |value, cx| {
            value.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    });
    frame(visual);
    visual.executor().advance_clock(Duration::from_millis(400));
}

#[gpui_kit::test]
fn it_shows_the_tables_and_the_rows_of_the_first(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, SHOP);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    shows(&mut visual, &view, &["a|2 B", "b|{\"n\":1}"]);
    until(&mut visual, |visual| label(visual, table("people")) == "people, 3 rows");
    assert_eq!(label(&mut visual, "fg-database-count"), "2 rows");
    glint::click(&mut visual, table("people"));
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    // How many rows a view has isn't looked for until it is shown.
    assert_eq!(label(&mut visual, table("cities")), "cities");
    glint::click(&mut visual, table("cities"));
    shows(&mut visual, &view, &["Mannheim", "Mainz"]);
    until(&mut visual, |visual| label(visual, table("cities")) == "cities, 2 rows");
    drop(database);
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn the_database_sorts_and_filters(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, &SHOP[..2]);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    let shown = rows(&mut visual, &view).expect("a table is shown");
    visual.update(|_, cx| shown.update(cx, |rows, cx| rows.sort(1, false, cx)));
    shows(
        &mut visual,
        &view,
        &["3|Abel|Mainz", "1|Meier|Mannheim", "2|Schulz|NULL"],
    );
    filter(&mut visual, &view, "ma");
    shows(&mut visual, &view, &["3|Abel|Mainz", "1|Meier|Mannheim"]);
    filter(&mut visual, &view, "nobody");
    shows(&mut visual, &view, &[]);
    assert_eq!(label(&mut visual, "fg-database-count"), "No rows");
    filter(&mut visual, &view, "");
    shows(
        &mut visual,
        &view,
        &["3|Abel|Mainz", "1|Meier|Mannheim", "2|Schulz|NULL"],
    );
    drop((database, shown));
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn pages_are_turned_and_only_what_is_in_view_is_read(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let fill = "INSERT INTO many WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100003)
        SELECT i, 'row ' || i FROM n";
    let (path, database) = made(&folder, &["CREATE TABLE many(id INTEGER PRIMARY KEY, name)", fill]);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    let count = |visual: &mut VisualTestContext| label(visual, "fg-database-count");
    // As Windows writes numbers here.
    let [first, last, all] = [100_000, 100_001, 100_003].map(format_count);
    until(&mut visual, |visual| {
        count(visual) == format!("Rows 1 to {first} of {all}")
    });
    until(&mut visual, |visual| texts(visual, &view)[0] == "1|row 1");
    assert!(greyed(&mut visual, "fg-database-before"));
    glint::click(&mut visual, "fg-database-after");
    shows(
        &mut visual,
        &view,
        &["100001|row 100001", "100002|row 100002", "100003|row 100003"],
    );
    assert_eq!(count(&mut visual), format!("Rows {last} to {all} of {all}"));
    assert!(greyed(&mut visual, "fg-database-after"));
    drop(database);
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn what_another_program_changed_is_there_once_the_window_is_in_front(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, &SHOP[..2]);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    let before = rows(&mut visual, &view).expect("a table is shown").entity_id();
    database.run("DELETE FROM people WHERE id > 1", &[]).expect("done");
    visual.deactivate_window();
    visual.update(|window, _| window.activate_window());
    shows(&mut visual, &view, &["1|Meier|Mannheim"]);
    let after = rows(&mut visual, &view).expect("a table is shown").entity_id();
    assert_eq!(before, after, "the filter and the order stay");
    // Another column makes another table of it.
    database
        .run("ALTER TABLE people ADD COLUMN age DEFAULT 5", &[])
        .expect("done");
    glint::press(&mut visual, "f5");
    shows(&mut visual, &view, &["1|Meier|Mannheim|5"]);
    drop(database);
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn a_cell_is_shown_whole_and_can_be_saved(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, &SHOP[2..4]);
    let long = "x".repeat(3000);
    let row = [Value::Text("c".into()), Value::Text(long.clone())];
    database.run("INSERT INTO files VALUES (?, ?)", &row).expect("a row");
    let to = folder.path().join("saved.bin");
    let host = Rc::new(FakeHost {
        to: Some(to.clone()),
        ..FakeHost::default()
    });
    let (mut visual, view) = opened(cx, path, &host);
    until(&mut visual, |visual| texts(visual, &view).len() == 3);
    let shown = rows(&mut visual, &view).expect("a table is shown");
    let look = |visual: &mut VisualTestContext, row: usize| {
        visual.update(|window, cx| shown.update(cx, |rows, cx| rows.select((row, 1), (row, 1), window, cx)));
    };
    let text = |visual: &mut VisualTestContext| visual.update(|_, cx| shown.read(cx).cell_text(cx));
    look(&mut visual, 2);
    until(&mut visual, |visual| text(visual).as_ref() == Some(&long));
    look(&mut visual, 1);
    until(&mut visual, |visual| {
        text(visual).as_deref() == Some("{\n  \"n\": 1\n}")
    });
    glint::click(&mut visual, "fg-database-cell-json");
    assert_eq!(text(&mut visual).as_deref(), Some("{\"n\":1}"));
    look(&mut visual, 0);
    until(&mut visual, |visual| glint::has_id(visual, "fg-database-cell-bytes"));
    glint::click(&mut visual, "fg-database-cell-save");
    until(&mut visual, |_| std::fs::read(&to).is_ok_and(|bytes| bytes == [1, 2]));
    assert_eq!(*host.names.borrow(), ["files data.bin"]);
    drop((database, shown));
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn what_is_selected_is_copied_whole(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, &SHOP[..2]);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    let shown = rows(&mut visual, &view).expect("a table is shown");
    visual.update(|window, cx| shown.update(cx, |rows, cx| rows.select((0, 1), (1, 2), window, cx)));
    visual.update(|window, cx| shown.update(cx, |rows, cx| rows.copy(false, window, cx)));
    until(&mut visual, |visual| {
        glint::clipboard_text(visual).as_deref() == Some("Meier\tMannheim\r\nSchulz\t")
    });
    drop((database, shown));
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn a_cells_menu_shows_the_rows_that_are_like_it(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let (path, database) = made(&folder, &SHOP[..2]);
    let (mut visual, view) = opened(cx, path, &Rc::default());
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    let menu = |visual: &mut VisualTestContext, cell: &str| {
        let at = glint::element(visual, cell).expect(cell).bounds().center();
        visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        frame(visual);
    };
    menu(&mut visual, "Schulz");
    glint::click_label(&mut visual, "Hide rows with this value");
    shows(&mut visual, &view, &["1|Meier|Mannheim", "3|Abel|Mainz"]);
    menu(&mut visual, "Mainz");
    glint::click_label(&mut visual, "Show only rows with this value");
    shows(&mut visual, &view, &["3|Abel|Mainz"]);
    // Each condition can be taken away again.
    glint::click(&mut visual, ("fg-database-condition", 1_usize));
    shows(&mut visual, &view, &["1|Meier|Mannheim", "3|Abel|Mainz"]);
    drop(database);
    close(&mut visual, view, &folder);
}

#[gpui_kit::test]
fn a_file_that_is_no_database_says_so_and_can_be_tried_again(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let folder = Folder::new();
    let path = folder.file("shop.sqlite", 4000);
    let (mut visual, view) = opened(cx, path.clone(), &Rc::default());
    until(&mut visual, |visual| glint::has_id(visual, "fg-database-not-open"));
    assert_eq!(
        label(&mut visual, "fg-database-not-open"),
        "This is no SQLite database, or it is encrypted."
    );
    std::fs::remove_file(&path).expect("nothing holds it");
    let (_, database) = made(&folder, &SHOP[..2]);
    glint::click(&mut visual, "fg-database-open-again");
    shows(
        &mut visual,
        &view,
        &["1|Meier|Mannheim", "2|Schulz|NULL", "3|Abel|Mainz"],
    );
    drop(database);
    close(&mut visual, view, &folder);
}
