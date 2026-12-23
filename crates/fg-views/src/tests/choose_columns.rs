//! Choosing the columns of a list.

use crate::choose_columns::{ChooseColumns, open_with};
use crate::testing::{frame, open};
use glint_core::props::Known;
use glint_explorer::explorer;
use glint_explorer::explorer::fake::FakeDisk;
use glint_kit::kit::prelude::*;
use glint_model::columns::ColumnId::{self, Created, Modified, Size, Type};
use glint_views::testing::{self as glint, Host};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

const PATH: &str = "C:\\x";

fn known(name: &str, label: &str) -> Known {
    Known {
        name: name.into(),
        label: label.into(),
        width: 120.,
        time: false,
    }
}

fn author() -> ColumnId {
    ColumnId::parse("System.Author").expect("a property's name")
}

/// Windows' properties, of which two are called the same.
fn windows() -> Arc<[Known]> {
    [
        // The settings couldn't keep these two.
        known("Nodot", "Verfasst"),
        known("Acme.Bad-Name", "Verfassung"),
        known("System.Zone", "Zone"),
        known("System.Author", "Verfasser"),
        known("System.Title", "Titel"),
        known("System.Media.Year", "Jahr"),
        known("System.RecordedYear", "Jahr"),
        // The same as a fixed column.
        known("System.Size", "Größe"),
    ]
    .into()
}

struct Ui {
    visual: VisualTestContext,
    dialog: Entity<ChooseColumns>,
    /// Windows answers when something is sent.
    answer: async_channel::Sender<Arc<[Known]>>,
}

impl Ui {
    /// The dialog over a list that shows `shown`. Windows hasn't answered yet.
    fn asked(cx: &mut TestAppContext, shown: &[ColumnId]) -> Self {
        let disk = FakeDisk::new();
        disk.folder(PATH, Vec::new());
        let (mut visual, _) = open(cx, &disk, PATH, false, |_, _| Host);
        let (answer, answers) = async_channel::bounded::<Arc<[Known]>>(1);
        let shown = shown.to_vec();
        let dialog = visual.update(|window, cx| {
            explorer::explorer(cx).update(cx, |explorer, cx| explorer.set_columns(shown.clone(), cx));
            let reading = Box::pin(async move { Ok(answers.recv().await.unwrap_or_default()) });
            open_with(shown, vec![Modified, Type, Size], false, reading, window, cx)
        });
        frame(&mut visual);
        Self { visual, dialog, answer }
    }

    fn open(cx: &mut TestAppContext, shown: &[ColumnId]) -> Self {
        let mut ui = Self::asked(cx, shown);
        ui.answer();
        ui
    }

    /// Windows says what it knows.
    fn answer(&mut self) {
        self.answer.try_send(windows()).expect("somebody waits");
        frame(&mut self.visual);
    }

    fn shown(&mut self) -> Vec<ColumnId> {
        self.dialog.read_with(&self.visual, |dialog, _| dialog.shown().to_vec())
    }

    fn listed(&mut self) -> Vec<SharedString> {
        self.dialog.read_with(&self.visual, |dialog, _| dialog.listed())
    }

    fn type_in(&mut self, words: &str) {
        let search = self.dialog.read_with(&self.visual, |dialog, _| dialog.search().clone());
        glint::type_into(&mut self.visual, &search, words);
        frame(&mut self.visual);
    }

    /// Brings the keyboard to all columns (0), or to those shown (1).
    fn keys_to(&mut self, list: usize) {
        let keys = self
            .dialog
            .read_with(&self.visual, |dialog, _| dialog.keys()[list].clone());
        assert!(glint::tab_reaches(&mut self.visual, &keys));
    }

    /// What the list in the tab shows.
    fn kept(&mut self) -> Vec<ColumnId> {
        self.visual.update(|_, cx| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.active_tab().expect("a tab").columns.clone()
        })
    }

    fn is_open(&mut self) -> bool {
        self.visual.update(WindowExt::has_active_dialog)
    }
}

/// What the line `at` of a list says.
fn said(visual: &mut VisualTestContext, list: &'static str, at: usize) -> String {
    let line = glint::by_id(visual, (list, at));
    line.label().unwrap_or_default().to_string()
}

#[gpui_kit::test]
fn the_dialog_begins_with_what_is_shown(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Size, author(), Created]);
    assert_eq!(ui.shown(), [Size, author(), Created]);
    let labels = [0_usize, 1, 2].map(|at| said(&mut ui.visual, "fg-columns-shown", at));
    assert_eq!(labels, ["Size", "Verfasser", "Date created"]);
    assert_eq!(said(&mut ui.visual, "fg-columns-line", 0), "Columns");
}

#[gpui_kit::test]
fn it_opens_before_windows_has_answered(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::asked(cx, &[Size]);
    assert!(
        ui.listed().contains(&"Date modified".into()),
        "the fixed ones are there"
    );
    assert!(glint::has(&mut ui.visual, "Loading…"));
    ui.type_in("verfasser");
    assert_eq!(ui.listed(), [""; 0]);
    ui.answer();
    assert!(!glint::has(&mut ui.visual, "Loading…"));
    assert_eq!(ui.listed(), ["Verfasser"], "what was typed still counts");
}

#[gpui_kit::test]
fn typing_finds_a_property_by_either_name(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Size]);
    ui.type_in("verf");
    assert_eq!(ui.listed(), ["Verfasser"]);
    ui.type_in("System.Auth");
    assert_eq!(ui.listed(), ["Verfasser"]);
    assert!(
        glint::has(&mut ui.visual, "Verfasser, System.Author"),
        "why it was found"
    );
    ui.type_in("nothing of that");
    assert!(glint::has(&mut ui.visual, "No column has “nothing of that” in it"));
}

#[gpui_kit::test]
fn the_parts_are_those_of_the_details(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Size]);
    // The fixed ones are folded away. The others are folded until they are clicked.
    glint::click(&mut ui.visual, ("fg-columns-line", 0_usize));
    assert_eq!(ui.listed(), [""; 0]);
    let titles = [1, 2, 3].map(|n| said(&mut ui.visual, "fg-columns-line", n));
    assert_eq!(titles, ["Description", "Media", "Other"]);
    glint::click(&mut ui.visual, ("fg-columns-line", 3_usize));
    assert_eq!(ui.listed(), ["Jahr", "Verfasser", "Zone"]);
}

#[gpui_kit::test]
fn two_with_one_name_can_be_told_apart(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Size]);
    ui.type_in("jahr");
    for name in ["Jahr, System.Media.Year", "Jahr, System.RecordedYear"] {
        assert!(glint::has(&mut ui.visual, name), "{name}");
    }
    ui.type_in("titel");
    assert!(glint::has(&mut ui.visual, "Titel"), "one of its kind says no more");
}

#[gpui_kit::test]
fn saving_shows_them_in_that_order(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Modified, Size]);
    ui.type_in("verfasser");
    // The title of its part, then the column.
    glint::click(&mut ui.visual, ("fg-columns-line", 1_usize));
    assert_eq!(ui.shown(), [Modified, Size, author()]);
    assert_eq!(ui.kept(), [Modified, Size], "not yet");
    glint::click(&mut ui.visual, ("fg-columns-remove", 0_usize));
    glint::click(&mut ui.visual, "fg-columns-save");
    assert!(!ui.is_open());
    assert_eq!(ui.kept(), [Size, author()]);
}

#[gpui_kit::test]
fn cancel_changes_nothing(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Modified, Size]);
    glint::click(&mut ui.visual, ("fg-columns-remove", 0_usize));
    assert_eq!(ui.shown(), [Size]);
    glint::click(&mut ui.visual, "fg-columns-cancel");
    assert!(!ui.is_open());
    assert_eq!(ui.kept(), [Modified, Size]);
}

#[gpui_kit::test]
fn alt_and_an_arrow_move_a_column(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Modified, Type, Size]);
    ui.keys_to(1);
    glint::press(&mut ui.visual, "alt-down");
    assert_eq!(ui.shown(), [Type, Modified, Size]);
    glint::press(&mut ui.visual, "alt-down");
    glint::press(&mut ui.visual, "alt-down");
    assert_eq!(ui.shown(), [Type, Size, Modified], "at the end it stays");
    glint::press(&mut ui.visual, "alt-up");
    assert_eq!(ui.shown(), [Type, Modified, Size]);
    glint::press(&mut ui.visual, "delete");
    glint::press(&mut ui.visual, "delete");
    glint::press(&mut ui.visual, "delete");
    assert_eq!(ui.shown().len(), 1, "one stays");
}

#[gpui_kit::test]
fn the_keys_choose_from_all_of_them(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Size]);
    ui.keys_to(0);
    let first = ui.listed()[0].clone();
    glint::press(&mut ui.visual, "down");
    glint::press(&mut ui.visual, "space");
    assert_eq!(ui.shown().len(), 2, "{first} is shown too");
    // Back to the title, which folds them.
    glint::press(&mut ui.visual, "left");
    glint::press(&mut ui.visual, "left");
    assert_eq!(ui.listed(), [""; 0]);
    glint::press(&mut ui.visual, "enter");
    assert!(!ui.is_open(), "Enter saves");
    assert_eq!(ui.kept().len(), 2);
}

#[gpui_kit::test]
fn a_dragged_column_goes_where_it_is_let_go(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[Modified, Type, Size]);
    let mut at = |n: usize| glint::by_id(&mut ui.visual, ("fg-columns-shown", n)).bounds();
    let (first, last) = (at(0), at(2));
    let to = point(last.center().x, last.bottom() - px(4.));
    ui.visual
        .simulate_mouse_down(first.center(), MouseButton::Left, Modifiers::default());
    ui.visual.simulate_mouse_move(
        first.center() + point(px(0.), px(12.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    ui.visual
        .simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    frame(&mut ui.visual);
    ui.visual.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(ui.shown(), [Type, Size, Modified]);
}

#[gpui_kit::test]
fn the_usual_ones_come_back(cx: &mut TestAppContext) {
    let _guard = glint::lock();
    let mut ui = Ui::open(cx, &[author()]);
    glint::click(&mut ui.visual, "fg-columns-usual");
    assert_eq!(ui.shown(), [Modified, Type, Size]);
    assert!(ui.is_open(), "saved with the others only");
}
