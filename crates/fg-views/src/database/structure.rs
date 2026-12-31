//! What the table shown is made of: its columns, indexes, foreign keys and triggers, and the SQL for it.

use super::jobs::Asks;
use super::why;
use fg_database::{Column, Index, Link, Refused, Session, Structure, Table, TableKind, Trigger};
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::clipboard;
use std::sync::Arc;

/// How wide the names are, and what is said of them.
const NAME: Pixels = px(220.);
const SAYS: Pixels = px(200.);

/// What was read of it.
enum State {
    Reading,
    Refused(Refused),
    Read {
        structure: Structure,
        /// Whether a column can be changed in more than its name.
        can_be_made_anew: bool,
    },
}

/// The view.
pub(crate) struct StructureView {
    table: Arc<Table>,
    state: State,
    /// Whether the database can be written to.
    can_change: bool,
    _reading: Task<()>,
}

impl EventEmitter<Asks> for StructureView {}

impl StructureView {
    pub(super) fn new(session: &Session, table: Arc<Table>, can_change: bool, cx: &mut Context<Self>) -> Self {
        let asked = table.clone();
        let answer = session.ask(move |open| Ok((open.structure(&asked.name)?, open.can_be_made_anew(&asked)?)));
        let reading = cx.spawn(async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, cx| {
                this.state = match read {
                    Ok((structure, can_be_made_anew)) => State::Read {
                        structure,
                        can_be_made_anew,
                    },
                    Err(refused) => State::Refused(refused),
                };
                cx.notify();
            })
            .ok();
        });
        Self {
            table,
            state: State::Reading,
            can_change,
            _reading: reading,
        }
    }

    /// Whether something is made of rows that GFiles can change.
    fn is_table(&self) -> bool {
        self.table.kind == TableKind::Table
    }

    /// A small button at the end of a line.
    fn quiet(
        &self,
        id: impl Into<ElementId>,
        sign: IconName,
        words: SharedString,
        asks: Asks,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(sign)
            .accessibility_label(words.clone())
            .tooltip(words)
            .disabled(!self.can_change)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(asks.clone())))
    }

    /// A button under what it adds to.
    fn adds(&self, id: &'static str, words: SharedString, asks: Asks, cx: &Context<Self>) -> Div {
        row_start().px(px(8.)).child(
            Button::new(id)
                .ghost()
                .small()
                .icon(IconName::Plus)
                .label(words)
                .disabled(!self.can_change)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(asks.clone()))),
        )
    }

    /// What can be done with the table itself.
    fn head(&self, cx: &Context<Self>) -> Div {
        let button = |id: &'static str, sign: IconName, words: SharedString, asks: Asks| {
            Button::new(id)
                .ghost()
                .small()
                .icon(sign)
                .label(words)
                .disabled(!self.can_change)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(asks.clone())))
        };
        let rename = self
            .is_table()
            .then(|| button("fg-database-rename", IconName::Pencil, t!("Rename…"), Asks::RenameTable));
        row_start()
            .gap(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(8.))
                    .text_start()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(isolate(self.table.name.clone())),
            )
            .children(rename)
            .child(button(
                "fg-database-drop",
                IconName::Trash,
                t!("Delete…"),
                Asks::DropTable,
            ))
    }

    fn column(&self, at: usize, column: &Column, can_be_made_anew: bool, cx: &Context<Self>) -> AnyElement {
        let name = SharedString::from(column.name.clone());
        let buttons = self.is_table().then(|| {
            row_start()
                .child(self.quiet(
                    ("fg-database-column-change", at),
                    IconName::Pencil,
                    t!("Change {name}", name = name.clone()),
                    Asks::ChangeColumn(at, can_be_made_anew),
                    cx,
                ))
                .child(self.quiet(
                    ("fg-database-column-drop", at),
                    IconName::Trash,
                    t!("Delete {name}", name = name.clone()),
                    Asks::DropColumn(at),
                    cx,
                ))
        });
        line(
            ("fg-database-column", at),
            name,
            column.declared.clone().into(),
            said_of(column).join(", ").into(),
            buttons,
            cx,
        )
    }

    fn index(&self, at: usize, index: &Index, cx: &Context<Self>) -> AnyElement {
        let columns = index.columns.iter();
        // One that is worked out has no name.
        let columns: Vec<&str> = columns.map(|name| name.as_deref().unwrap_or("(…)")).collect();
        let mut says: Vec<SharedString> = Vec::new();
        if index.is_unique {
            says.push(t!("unique"));
        }
        if index.is_partial {
            says.push(t!("only some rows"));
        }
        if index.sql.is_none() {
            says.push(t!("part of the table"));
        }
        // One that the table has asked for goes only with it.
        let button = index.sql.is_some().then(|| {
            row_start().child(self.quiet(
                ("fg-database-index-drop", at),
                IconName::Trash,
                t!("Delete {name}", name = index.name.clone()),
                Asks::DropIndex(index.name.clone()),
                cx,
            ))
        });
        line(
            ("fg-database-index", at),
            index.name.clone().into(),
            columns.join(", ").into(),
            says.join(", ").into(),
            button,
            cx,
        )
    }

    fn trigger(&self, at: usize, trigger: &Trigger, cx: &Context<Self>) -> AnyElement {
        let button = row_start().child(self.quiet(
            ("fg-database-trigger-drop", at),
            IconName::Trash,
            t!("Delete {name}", name = trigger.name.clone()),
            Asks::DropTrigger(trigger.name.clone()),
            cx,
        ));
        col()
            .child(line(
                ("fg-database-trigger", at),
                trigger.name.clone().into(),
                SharedString::default(),
                SharedString::default(),
                Some(button),
                cx,
            ))
            .child(code(trigger.sql.clone(), cx))
            .into_any_element()
    }

    fn read(&self, structure: &Structure, can_be_made_anew: bool, cx: &Context<Self>) -> Vec<AnyElement> {
        let is_table = self.is_table();
        let all = self.table.columns.iter().enumerate();
        let columns: Vec<AnyElement> = all
            .map(|(at, column)| self.column(at, column, can_be_made_anew, cx))
            .collect();
        let more = self.table.all_columns.saturating_sub(self.table.columns.len());
        let more = (more > 0).then(|| {
            div()
                .px(px(8.))
                .text_size(theme::size::XS)
                .child(t!("And {n} more", n = more))
        });
        let names = structure.indexes.iter().map(|index| index.name.clone()).collect();
        let indexes = structure.indexes.iter().enumerate();
        let indexes: Vec<AnyElement> = indexes.map(|(at, index)| self.index(at, index, cx)).collect();
        let links = structure.links.iter().enumerate();
        let links: Vec<AnyElement> = links.map(|(at, link)| said_of_link(at, link, cx)).collect();
        let triggers = structure.triggers.iter().enumerate();
        let triggers: Vec<AnyElement> = triggers.map(|(at, trigger)| self.trigger(at, trigger, cx)).collect();
        let sql = structure.sql.clone();
        let copy = Button::new("fg-database-structure-copy")
            .ghost()
            .xsmall()
            .icon(IconName::Copy)
            .label(t!("Copy"))
            .on_click(move |_, window, cx| {
                if clipboard::copy_text(cx, sql.clone()).is_err() {
                    window.push_notification(clipboard::not_copied(t!("Couldn't copy the text")), cx);
                }
            });
        let mut columns = columns;
        columns.extend(more.map(IntoElement::into_any_element));
        if is_table {
            let add = self.adds("fg-database-column-add", t!("Add column…"), Asks::AddColumn, cx);
            columns.push(add.into_any_element());
        }
        let mut parts = vec![part("fg-database-columns", t!("Columns"), None, columns)];
        if is_table {
            let mut indexes = indexes;
            let add = self.adds("fg-database-index-add", t!("New index…"), Asks::NewIndex(names), cx);
            indexes.push(add.into_any_element());
            parts.push(part("fg-database-indexes", t!("Indexes"), None, indexes));
        }
        for (id, title, lines) in [
            ("fg-database-links", t!("Foreign keys"), links),
            ("fg-database-triggers", t!("Triggers"), triggers),
        ] {
            if !lines.is_empty() {
                parts.push(part(id, title, None, lines));
            }
        }
        let sql = vec![code(structure.sql.clone(), cx).into_any_element()];
        parts.push(part("fg-database-structure-sql", "SQL".into(), Some(copy), sql));
        parts
    }
}

/// What there is to say of `column`, besides its type.
fn said_of(column: &Column) -> Vec<SharedString> {
    let mut says = Vec::new();
    if column.key.is_some() {
        says.push(t!("primary key"));
    }
    if column.is_required {
        says.push("NOT NULL".into());
    }
    if column.is_generated {
        says.push(t!("worked out"));
    }
    if let Some(default) = &column.default {
        says.push(t!("default {value}", value = default.clone()));
    }
    says
}

fn said_of_link(at: usize, link: &Link, cx: &App) -> AnyElement {
    let from: Vec<&str> = link.columns.iter().map(|(from, _)| from.as_str()).collect();
    let to: Vec<&str> = link.columns.iter().filter_map(|(_, to)| to.as_deref()).collect();
    let to = if to.is_empty() {
        link.table.clone()
    } else {
        format!("{} ({})", link.table, to.join(", "))
    };
    let does = [("ON UPDATE", &link.on_update), ("ON DELETE", &link.on_delete)];
    let does = does
        .into_iter()
        .filter(|(_, does)| *does != "NO ACTION" && !does.is_empty());
    let does: Vec<String> = does.map(|(when, does)| format!("{when} {does}")).collect();
    line(
        ("fg-database-link", at),
        from.join(", ").into(),
        to.into(),
        does.join(", ").into(),
        None,
        cx,
    )
}

/// One of the things a table is made of.
fn line(
    id: (&'static str, usize),
    name: SharedString,
    what: SharedString,
    says: SharedString,
    buttons: Option<Div>,
    cx: &App,
) -> AnyElement {
    let p = palette(cx);
    let words = [&name, &what, &says].map(ToString::to_string);
    let words: Vec<String> = words.into_iter().filter(|words| !words.is_empty()).collect();
    let quiet = |words: SharedString| {
        div()
            .min_w_0()
            .text_start()
            .truncate()
            .text_color(p.text_secondary)
            .child(isolate(words))
    };
    row_start()
        .id(id)
        .role(Role::ListItem)
        .aria_label(words.join(", "))
        .test_support()
        .h(px(30.))
        .flex_none()
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(4.))
        .hover(move |style| style.bg(p.subtle_secondary))
        .child(div().w(NAME).min_w_0().text_start().truncate().child(isolate(name)))
        .child(quiet(what).w(SAYS))
        .child(quiet(says).flex_1())
        .children(buttons)
        .into_any_element()
}

/// Some lines under what they are.
fn part(id: &'static str, title: SharedString, button: Option<Button>, lines: Vec<AnyElement>) -> AnyElement {
    col()
        .id(id)
        .role(Role::List)
        .aria_label(title.clone())
        .test_support()
        .flex_none()
        .gap(px(2.))
        .child(
            row_start()
                .h(px(28.))
                .px(px(8.))
                .gap(px(8.))
                .text_size(theme::size::SM)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title)
                .children(button),
        )
        .children(lines)
        .into_any_element()
}

/// SQL as it was written.
fn code(sql: String, cx: &App) -> Div {
    let p = palette(cx);
    // It is read from left to right in every language.
    div()
        .mx(px(8.))
        .p(px(8.))
        .rounded(px(4.))
        .bg(p.control)
        .text_size(theme::size::SM)
        .font_family(theme::mono_font(cx))
        .child(sql)
}

impl Render for StructureView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = match &self.state {
            State::Reading => vec![div().p(px(8.)).child(t!("Loading…")).into_any_element()],
            State::Refused(refused) => vec![div().p(px(8.)).child(why(refused)).into_any_element()],
            State::Read {
                structure,
                can_be_made_anew,
            } => self.read(structure, *can_be_made_anew, cx),
        };
        col()
            .id("fg-database-structure")
            .role(Role::Group)
            .aria_label(t!("Structure of {name}", name = self.table.name.clone()))
            .test_support()
            .size_full()
            .min_h_0()
            .p(px(8.))
            .gap(px(12.))
            .text_size(theme::size::SM)
            .overflow_y_scroll()
            .child(self.head(cx))
            .children(parts)
    }
}
