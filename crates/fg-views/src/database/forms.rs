//! The dialogs in which a table, a column or an index is described before it is made.

use crate::check_box::check_box;
use fg_database::{Alter, Anew, Column, NewColumn, Table, default_of, shown_default};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::rc::Rc;
use std::sync::Arc;

/// The types on offer. `SQLite` takes any word, and makes one of these of it.
const TYPES: [&str; 5] = ["INTEGER", "REAL", "NUMERIC", "TEXT", "BLOB"];

/// What takes a change once it is described.
pub(super) type OnDone = Rc<dyn Fn(Alter, &mut Window, &mut App)>;

/// The names that a new one can't have, as others have them. `SQLite` takes them in any case for the same.
#[derive(Clone, Default)]
pub(super) struct Taken(Vec<String>);

impl Taken {
    pub(super) fn new<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        Self(names.into_iter().map(str::to_lowercase).collect())
    }

    /// Why `name` can't be had. `None` if it can.
    pub(super) fn why_not(&self, name: &str) -> Option<SharedString> {
        let name = name.trim().to_lowercase();
        if name.is_empty() {
            // Nothing is wrong yet, and the button waits for it.
            None
        } else if name.starts_with("sqlite_") {
            Some(t!("Names that begin with sqlite_ are SQLite's own."))
        } else if self.0.contains(&name) {
            Some(t!("There is one of this name already."))
        } else {
            None
        }
    }

    pub(super) fn is_free(&self, name: &str) -> bool {
        !name.trim().is_empty() && self.why_not(name).is_none()
    }
}

/// The box for a type.
pub(super) struct Types {
    pub(super) state: Entity<SelectState<Vec<SharedString>>>,
    all: Vec<String>,
}

impl Types {
    /// With `declared` chosen, which is among them even if it is another one.
    pub(super) fn new(declared: &str, window: &mut Window, cx: &mut App) -> Self {
        let mut all: Vec<String> = TYPES.map(Into::into).into();
        all.push(String::new());
        let at = all.iter().position(|one| one.eq_ignore_ascii_case(declared));
        let at = at.unwrap_or_else(|| {
            all.insert(0, declared.to_owned());
            0
        });
        if let Some(one) = all.get_mut(at) {
            // As it is written there, so that it isn't another one.
            declared.clone_into(one);
        }
        let words = all.iter().map(|one| {
            if one.is_empty() {
                t!("No type")
            } else {
                one.clone().into()
            }
        });
        let words: Vec<SharedString> = words.collect();
        let state = cx.new(|cx| SelectState::new(words, Some(IndexPath::default().row(at)), window, cx));
        Self { state, all }
    }

    pub(super) fn chosen(&self, cx: &App) -> String {
        let at = self.state.read(cx).selected_index(cx).map_or(0, |at| at.row);
        self.all.get(at).cloned().unwrap_or_default()
    }

    pub(super) fn select(&self) -> Select<Vec<SharedString>> {
        Select::new(&self.state).small().accessibility_label(t!("Type"))
    }
}

/// One part of a dialog, under what it is for.
pub(super) fn part(says: SharedString) -> Div {
    col()
        .w_full()
        .gap(px(4.))
        .child(div().text_start().text_size(theme::size::XS).child(says))
}

/// Something to know about it.
pub(super) fn hint(says: SharedString, cx: &App) -> Div {
    div()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(theme::tokens(cx).muted_foreground)
        .child(says)
}

/// What keeps it from being done.
pub(super) fn wrong(says: SharedString, cx: &App) -> AnyElement {
    div()
        .id("fg-database-form-wrong")
        .role(Role::Alert)
        .aria_label(says.clone())
        .test_support()
        .text_start()
        .text_size(theme::size::XS)
        .text_color(theme::tokens(cx).destructive)
        .child(says)
        .into_any_element()
}

/// A box for a name that does what the main button does on Enter.
pub(super) fn name_box<V: 'static>(
    name: &str,
    submit: fn(&mut V, &mut Window, &mut Context<V>),
    window: &mut Window,
    cx: &mut Context<V>,
) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
    let typed = cx.subscribe_in(
        &input,
        window,
        move |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => submit(this, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    );
    (input, typed)
}

/// Has the keyboard in the box for a name, where another one can be typed at once.
fn begin(name: &Entity<InputState>, window: &mut Window, cx: &mut App) {
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}

fn typed(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().trim().to_owned()
}

/// The buttons of a form.
fn buttons<V: 'static>(
    words: SharedString,
    is_ready: bool,
    submit: fn(&mut V, &mut Window, &mut Context<V>),
    cx: &mut Context<V>,
) -> Div {
    main_action(cx, is_ready, submit);
    last_line([
        cancel_button("fg-database-form-cancel"),
        Button::new("fg-database-form-ok")
            .primary()
            .label(words)
            .disabled(!is_ready)
            .on_click(cx.listener(move |this, _, window, cx| submit(this, window, cx))),
    ])
}

/// Another name for a table.
struct Rename {
    table: Arc<Table>,
    name: Entity<InputState>,
    taken: Taken,
    on_done: OnDone,
    _typed: Subscription,
}

/// Asks for another name for `table`.
pub(super) fn rename(table: Arc<Table>, others: Taken, on_done: OnDone, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let (name, typed) = name_box(&table.name, Rename::submit, window, cx);
        Rename {
            table,
            name,
            taken: others,
            on_done,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("Rename table"), px(420.), view.clone());
    let name = view.read(cx).name.clone();
    begin(&name, window, cx);
}

impl Rename {
    fn is_ready(&self, cx: &App) -> bool {
        let name = typed(&self.name, cx);
        name != self.table.name && self.taken.is_free(&name)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let alter = Alter::RenameTable {
            table: Box::new((*self.table).clone()),
            to: typed(&self.name, cx),
        };
        let on_done = self.on_done.clone();
        window.close_dialog(cx);
        on_done(alter, window, cx);
    }
}

impl Render for Rename {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let trouble = self.taken.why_not(&typed(&self.name, cx));
        let is_ready = self.is_ready(cx);
        col()
            .gap(px(12.))
            .child(part(t!("Name")).child(Input::new(&self.name).aria_label(t!("Name"))))
            .children(trouble.map(|says| wrong(says, cx)))
            .child(hint(
                t!("Indexes, triggers, foreign keys and views that name the table are changed too."),
                cx,
            ))
            .child(buttons(t!("Rename"), is_ready, Self::submit, cx))
    }
}

/// What `column` has where nothing is given, as it is typed.
fn default_shown(column: &Column) -> String {
    let default = column.default.as_deref();
    default
        .map(|default| shown_default(default, &column.declared))
        .unwrap_or_default()
}

/// A column that is new, or another one than it was.
struct ColumnForm {
    table: Arc<Table>,
    was: Option<Column>,
    /// Whether more than its name can be changed.
    is_whole: bool,
    name: Entity<InputState>,
    types: Types,
    default: Entity<InputState>,
    is_required: bool,
    taken: Taken,
    on_done: OnDone,
    _typed: [Subscription; 2],
}

/// Asks what the column at `at` of `table` is to be, or a new one. If it can't be made anew, only its name can be changed.
pub(super) fn column(table: Arc<Table>, at: Option<(usize, bool)>, on_done: OnDone, window: &mut Window, cx: &mut App) {
    let was = at.and_then(|(at, _)| table.columns.get(at).cloned());
    // The column that numbers the rows is a special one, and what is worked out has its type from there.
    let is_number = at.is_some_and(|(at, _)| table.number_column() == Some(at));
    let is_whole = at.is_none_or(|(_, can_be_made_anew)| can_be_made_anew)
        && !is_number
        && !was.as_ref().is_some_and(|was| was.is_generated);
    let others = table.columns.iter().filter(|column| Some(*column) != was.as_ref());
    let taken = Taken::new(others.map(|column| column.name.as_str()));
    let title = if was.is_some() {
        t!("Change column")
    } else {
        t!("Add column")
    };
    let view = cx.new(|cx| {
        let of_was = was.clone().unwrap_or_else(|| Column {
            name: String::new(),
            declared: "TEXT".into(),
            is_required: false,
            default: None,
            key: None,
            is_generated: false,
        });
        let (name, named) = name_box(&of_was.name, ColumnForm::submit, window, cx);
        let shown = default_shown(&of_was);
        let (default, defaulted) = name_box(&shown, ColumnForm::submit, window, cx);
        ColumnForm {
            types: Types::new(&of_was.declared, window, cx),
            is_required: of_was.is_required,
            table,
            was,
            is_whole,
            name,
            default,
            taken,
            on_done,
            _typed: [named, defaulted],
        }
    });
    dialogs::show(window, cx, title, px(440.), view.clone());
    let name = view.read(cx).name.clone();
    begin(&name, window, cx);
}

impl ColumnForm {
    /// What would be changed. `None` if nothing would, or it can't be.
    fn alter(&self, cx: &App) -> Option<Alter> {
        let name = typed(&self.name, cx);
        if !self.taken.is_free(&name) || self.trouble(cx).is_some() {
            return None;
        }
        let (declared, default) = (self.types.chosen(cx), typed(&self.default, cx));
        let table = Box::new((*self.table).clone());
        let Some(was) = &self.was else {
            let column = NewColumn {
                name,
                is_required: self.is_required,
                default: default_of(&default, &declared),
                declared,
                is_key: false,
            };
            return Some(Alter::AddColumn { table, column });
        };
        let mut anew = Anew::default();
        if self.is_whole {
            anew.is_required = (self.is_required != was.is_required).then_some(self.is_required);
            anew.default = (default != default_shown(was)).then(|| default_of(&default, &declared));
            anew.declared = (declared != was.declared).then_some(declared);
        }
        let to = (name != was.name).then_some(name);
        (to.is_some() || anew != Anew::default()).then(|| Alter::ChangeColumn {
            table,
            column: was.name.clone(),
            to,
            anew,
        })
    }

    /// Why it can't be done.
    fn trouble(&self, cx: &App) -> Option<SharedString> {
        let needs_default = self.was.is_none() && self.is_required && {
            let default = default_of(&typed(&self.default, cx), &self.types.chosen(cx));
            default.is_none_or(|default| default.eq_ignore_ascii_case("NULL"))
        };
        self.taken.why_not(&typed(&self.name, cx)).or_else(|| {
            needs_default
                .then(|| t!("A new column that can't be NULL needs a default, as the rows that are there get it."))
        })
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alter) = self.alter(cx) else { return };
        let on_done = self.on_done.clone();
        window.close_dialog(cx);
        on_done(alter, window, cx);
    }
}

impl Render for ColumnForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_ready = self.alter(cx).is_some();
        let trouble = self.trouble(cx);
        let is_new = self.was.is_none();
        let says = if is_new {
            None
        } else if self.is_whole {
            Some(t!(
                "For another type, NOT NULL or default GFiles builds the table anew and checks that all its rows are there."
            ))
        } else {
            Some(t!("Only the name of this column can be changed here."))
        };
        let words = if is_new { t!("Add") } else { t!("Change") };
        col()
            .gap(px(12.))
            .child(part(t!("Name")).child(Input::new(&self.name).aria_label(t!("Name"))))
            .child(part(t!("Type")).child(self.types.select().disabled(!self.is_whole)))
            .child(
                part(t!("Default value")).child(
                    Input::new(&self.default)
                        .aria_label(t!("Default value"))
                        .disabled(!self.is_whole),
                ),
            )
            .child(
                check_box("fg-database-form-required")
                    .label(t!("Can't be NULL (NOT NULL)"))
                    .checked(self.is_required)
                    .disabled(!self.is_whole)
                    .on_click(cx.listener(|this, is_on: &bool, _, cx| {
                        this.is_required = *is_on;
                        cx.notify();
                    })),
            )
            .children(trouble.map(|says| wrong(says, cx)))
            .children(says.map(|says| hint(says, cx)))
            .child(buttons(words, is_ready, Self::submit, cx))
    }
}

/// A column of a table that is still to be made.
struct Line {
    name: Entity<InputState>,
    types: Types,
    is_required: bool,
    is_key: bool,
    _typed: Subscription,
}

struct TableForm {
    name: Entity<InputState>,
    lines: Vec<Line>,
    taken: Taken,
    on_done: OnDone,
    _typed: Subscription,
}

/// Asks what a new table is to be.
pub(super) fn table(taken: Taken, on_done: OnDone, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let (name, typed) = name_box("", TableForm::submit, window, cx);
        let mut form = TableForm {
            name,
            lines: Vec::new(),
            taken,
            on_done,
            _typed: typed,
        };
        form.add("id", "INTEGER", true, window, cx);
        form.add("", "TEXT", false, window, cx);
        form
    });
    dialogs::show(window, cx, t!("New table"), px(640.), view.clone());
    let name = view.read(cx).name.clone();
    begin(&name, window, cx);
}

impl TableForm {
    fn add(&mut self, name: &str, declared: &str, is_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (name, typed) = name_box(name, Self::submit, window, cx);
        self.lines.push(Line {
            name,
            types: Types::new(declared, window, cx),
            is_required: false,
            is_key,
            _typed: typed,
        });
        cx.notify();
    }

    /// The columns, without those that have no name yet.
    fn columns(&self, cx: &App) -> Vec<NewColumn> {
        let columns = self.lines.iter().map(|line| NewColumn {
            name: typed(&line.name, cx),
            declared: line.types.chosen(cx),
            is_required: line.is_required,
            default: None,
            is_key: line.is_key,
        });
        columns.filter(|column| !column.name.is_empty()).collect()
    }

    fn trouble(&self, cx: &App) -> Option<SharedString> {
        let columns = self.columns(cx);
        let twice = columns.iter().enumerate().find(|(at, column)| {
            let before = columns.get(..*at).unwrap_or_default();
            !Taken::new(before.iter().map(|column| column.name.as_str())).is_free(&column.name)
                && !column.name.to_lowercase().starts_with("sqlite_")
        });
        self.taken
            .why_not(&typed(&self.name, cx))
            .or_else(|| twice.map(|(_, column)| t!("There are two columns called {name}.", name = column.name.clone())))
    }

    fn is_ready(&self, cx: &App) -> bool {
        self.taken.is_free(&typed(&self.name, cx)) && self.trouble(cx).is_none() && !self.columns(cx).is_empty()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let alter = Alter::NewTable {
            name: typed(&self.name, cx),
            columns: self.columns(cx),
        };
        let on_done = self.on_done.clone();
        window.close_dialog(cx);
        on_done(alter, window, cx);
    }

    fn line(&self, at: usize, line: &Line, cx: &Context<Self>) -> AnyElement {
        let is_only = self.lines.len() == 1;
        row_start()
            .gap(px(8.))
            .child(
                div().flex_1().child(
                    Input::new(&line.name)
                        .small()
                        .aria_label(t!("Name of column {n}", n = at + 1)),
                ),
            )
            .child(div().w(px(130.)).flex_none().child(line.types.select()))
            .child(
                check_box(("fg-database-form-line-required", at))
                    .label("NOT NULL")
                    .checked(line.is_required)
                    .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                        if let Some(line) = this.lines.get_mut(at) {
                            line.is_required = *is_on;
                        }
                        cx.notify();
                    })),
            )
            .child(
                check_box(("fg-database-form-line-key", at))
                    .label(t!("Key"))
                    .checked(line.is_key)
                    .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                        if let Some(line) = this.lines.get_mut(at) {
                            line.is_key = *is_on;
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new(("fg-database-form-line-remove", at))
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .accessibility_label(t!("Remove column {n}", n = at + 1))
                    .tooltip(t!("Remove"))
                    .disabled(is_only)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if at < this.lines.len() {
                            this.lines.remove(at);
                        }
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
}

impl Render for TableForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (trouble, is_ready) = (self.trouble(cx), self.is_ready(cx));
        let lines = self.lines.iter().enumerate();
        let lines: Vec<AnyElement> = lines.map(|(at, line)| self.line(at, line, cx)).collect();
        let add = Button::new("fg-database-form-line-add")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .label(t!("Add column"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.add("", "TEXT", false, window, cx);
                if let Some(line) = this.lines.last() {
                    line.name.update(cx, |name, cx| name.focus(window, cx));
                }
            }));
        col()
            .gap(px(12.))
            .child(part(t!("Name")).child(Input::new(&self.name).aria_label(t!("Name"))))
            .child(part(t!("Columns")).gap(px(6.)).children(lines))
            .child(row_start().child(add))
            .children(trouble.map(|says| wrong(says, cx)))
            .child(hint(
                t!("An INTEGER column that is the only key numbers the rows by itself."),
                cx,
            ))
            .child(buttons(t!("Create"), is_ready, Self::submit, cx))
    }
}

struct IndexForm {
    table: Arc<Table>,
    name: Entity<InputState>,
    /// The name that was suggested last. Another one was typed.
    suggested: String,
    /// The columns by their place, in the order they were chosen.
    columns: Vec<usize>,
    is_unique: bool,
    taken: Taken,
    on_done: OnDone,
    _typed: Subscription,
}

/// Asks for which columns of `table` there is to be an index. Its name isn't `taken`.
pub(super) fn index(table: Arc<Table>, taken: Taken, on_done: OnDone, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let (name, typed) = name_box("", IndexForm::submit, window, cx);
        IndexForm {
            table,
            name,
            suggested: String::new(),
            columns: Vec::new(),
            is_unique: false,
            taken,
            on_done,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("New index"), px(440.), view);
}

impl IndexForm {
    fn names(&self) -> Vec<String> {
        let names = self.columns.iter().filter_map(|at| self.table.columns.get(*at));
        names.map(|column| column.name.clone()).collect()
    }

    fn choose(&mut self, at: usize, is_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.columns.retain(|column| *column != at);
        if is_on {
            self.columns.push(at);
        }
        if typed(&self.name, cx) == self.suggested {
            let plain = format!("{}_{}", self.table.name, self.names().join("_"));
            let numbered = (2..).map(|n| format!("{plain}_{n}"));
            self.suggested = if self.columns.is_empty() {
                String::new()
            } else {
                let mut names = std::iter::once(plain.clone()).chain(numbered);
                names.find(|name| self.taken.is_free(name)).unwrap_or_default()
            };
            let name = self.suggested.clone();
            self.name.update(cx, |input, cx| input.set_value(name, window, cx));
        }
        cx.notify();
    }

    fn is_ready(&self, cx: &App) -> bool {
        self.taken.is_free(&typed(&self.name, cx)) && !self.columns.is_empty()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready(cx) {
            return;
        }
        let alter = Alter::NewIndex {
            name: typed(&self.name, cx),
            table: Box::new((*self.table).clone()),
            columns: self.names(),
            is_unique: self.is_unique,
        };
        let on_done = self.on_done.clone();
        window.close_dialog(cx);
        on_done(alter, window, cx);
    }
}

impl Render for IndexForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (trouble, is_ready) = (self.taken.why_not(&typed(&self.name, cx)), self.is_ready(cx));
        let all = self.table.columns.iter().enumerate();
        let boxes: Vec<AnyElement> = all
            .map(|(at, column)| {
                check_box(("fg-database-form-column", at))
                    .label(column.name.clone())
                    .checked(self.columns.contains(&at))
                    .on_click(cx.listener(move |this, is_on: &bool, window, cx| {
                        this.choose(at, *is_on, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let order = (self.columns.len() > 1)
            .then(|| hint(t!("In this order: {columns}", columns = self.names().join(", ")), cx));
        col()
            .gap(px(12.))
            .child(
                part(t!("Columns")).child(
                    col()
                        .id("fg-database-form-columns")
                        .max_h(px(220.))
                        .gap(px(6.))
                        .overflow_y_scroll()
                        .children(boxes),
                ),
            )
            .children(order)
            .child(part(t!("Name")).child(Input::new(&self.name).aria_label(t!("Name"))))
            .child(
                check_box("fg-database-form-unique")
                    .label(t!("Each value only once (UNIQUE)"))
                    .checked(self.is_unique)
                    .on_click(cx.listener(|this, is_on: &bool, _, cx| {
                        this.is_unique = *is_on;
                        cx.notify();
                    })),
            )
            .children(trouble.map(|says| wrong(says, cx)))
            .child(hint(
                t!("It makes finding and sorting by these columns faster, and writing a little slower."),
                cx,
            ))
            .child(buttons(t!("Create"), is_ready, Self::submit, cx))
    }
}
