//! The window itself: its title, the tables at the start, and the one shown.

use super::edits::{Edited, Edits};
use super::jobs::{Asks, Jobs};
use super::rows::Rows;
use super::save::{Saving, is_in_locked_folder};
use super::sql::{SqlEvent, SqlView};
use super::structure::StructureView;
use super::transfer::with_formats;
use super::{Host, why};
use fg_database::{Catalog, Refused, Session, Table, TableKind};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, size};
use glint_model::format::{format_count, plural};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How wide the list of the tables is.
const SIDE: Pixels = px(210.);
const ITEM: Pixels = px(32.);

/// What is shown beside the list of the tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shows {
    /// The rows of a table.
    Data,
    /// What the table is made of.
    Structure,
    /// The box for SQL, and what came of it.
    Sql,
}

/// What there is of the database.
pub(super) enum State {
    Opening,
    Refused(Refused),
    Open(Box<Opened>),
}

pub(super) struct Opened {
    /// What reads it, and what counts its rows.
    pub(super) session: Session,
    counter: Session,
    pub(super) tables: Vec<Arc<Table>>,
    /// How many rows each table has, by its name, as far as they were counted.
    counts: HashMap<String, u64>,
    /// The table shown, by its name.
    pub(super) shown: Option<String>,
    /// The table that is to be shown once it is there.
    pub(super) next: Option<String>,
    pub(super) rows: Option<Entity<Rows>>,
    pub(super) shows: Shows,
    /// Where SQL is written, once someone has wanted that.
    pub(super) sql: Option<Entity<SqlView>>,
    /// What the table shown is made of, once someone has wanted that.
    structure: Option<(Entity<StructureView>, Subscription)>,
    /// What was changed and isn't written yet.
    pub(super) edits: Entity<Edits>,
    pub(super) saving: Saving,
    pub(super) jobs: Jobs,
    /// Whether what other programs write may not be seen.
    is_frozen: bool,
    /// The number the database had when it was read.
    version: i64,
    counting: Task<()>,
    followed: Option<Subscription>,
    followed_sql: Option<Subscription>,
    _subscriptions: [Subscription; 2],
}

/// What a session says of the database once it is open.
struct Said {
    catalog: Catalog,
    is_frozen: bool,
    version: i64,
}

/// A database's window.
pub struct DatabaseWindow {
    pub(super) path: PathBuf,
    /// Whether it is in a folder with a password. What is in it stays there, even if the folder is locked while the window is open.
    pub(super) is_private: bool,
    pub(super) host: Rc<dyn Host>,
    pub(super) state: State,
    /// Whether the file is on another computer.
    is_remote: bool,
    focus: FocusHandle,
    opening: Task<()>,
    checking: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// Opens the database at `path` twice: to read it, and to count its rows. Nothing of a private one is put into a file elsewhere.
///
/// # Errors
///
/// When it can't be opened or read.
async fn open(path: PathBuf, is_private: bool) -> Result<(Session, Session, Said), Refused> {
    let session = Session::open(&path).await?.private(is_private).await?;
    let counter = Session::open(&path).await?.private(is_private).await?;
    let said = session.ask(|open| said(open)).await?;
    Ok((session, counter, said))
}

/// # Errors
///
/// When it can't be read.
fn said(open: &fg_database::Open) -> Result<Said, Refused> {
    Ok(Said {
        version: open.version()?,
        catalog: open.catalog()?,
        is_frozen: open.is_frozen(),
    })
}

impl DatabaseWindow {
    /// The database at `path`.
    pub fn new(path: PathBuf, host: Rc<dyn Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = vec![
            window.observe_window_appearance(|_, cx| theme::on_appearance_changed(cx)),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
                window.set_background_appearance(theme::window_background(cx));
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.check(window, cx);
                }
            }),
            cx.on_focus_lost(window, |this, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.focus.focus(window, cx);
                }
            }),
        ];
        super::grid::bind_keys(cx);
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| this.may_close(window, cx)).unwrap_or(true)
        });
        focus.focus(window, cx);
        let mut this = Self {
            is_remote: host.is_remote(&path),
            is_private: is_in_locked_folder(&path, cx),
            path,
            host,
            state: State::Opening,
            focus,
            opening: Task::ready(()),
            checking: None,
            _subscriptions: subscriptions,
        };
        this.open(window, cx);
        this
    }

    /// Where the database is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = State::Opening;
        let (path, is_private) = (self.path.clone(), self.is_private);
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let opened = open(path, is_private).await;
            this.update_in(cx, |this, window, cx| {
                match opened {
                    Ok((session, counter, said)) => this.opened(session, counter, said, window, cx),
                    Err(refused) => this.state = State::Refused(refused),
                }
                cx.notify();
            })
            .ok();
        });
        cx.notify();
    }

    fn opened(&mut self, session: Session, counter: Session, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        let tables: Vec<Arc<Table>> = said.catalog.tables.into_iter().map(Arc::new).collect();
        let first = tables.first().map(|table| table.name.clone());
        let edits = cx.new(|cx| Edits::new(said.is_frozen, cx));
        let subscriptions = [
            cx.observe(&edits, |_, _, cx| cx.notify()),
            cx.subscribe_in(&edits, window, |this, _, event: &Edited, window, cx| {
                this.edited(event, window, cx);
            }),
        ];
        self.state = State::Open(Box::new(Opened {
            session,
            counter,
            tables,
            counts: HashMap::new(),
            shown: None,
            next: None,
            rows: None,
            shows: Shows::Data,
            sql: None,
            structure: None,
            edits,
            saving: Saving::default(),
            jobs: Jobs::default(),
            is_frozen: said.is_frozen,
            version: said.version,
            counting: Task::ready(()),
            followed: None,
            followed_sql: None,
            _subscriptions: subscriptions,
        }));
        if let Some(first) = first {
            self.show(&first, window, cx);
        }
        self.count(cx);
    }

    /// Counts the rows of the tables one after the other. Those of views aren't, since that may be as much work as reading them.
    pub(super) fn count(&mut self, cx: &mut Context<Self>) {
        let State::Open(open) = &mut self.state else { return };
        let (counter, tables) = (open.counter.clone(), open.tables.clone());
        open.counting = cx.spawn(async move |this, cx| {
            for table in tables.into_iter().filter(|table| table.kind == TableKind::Table) {
                let name = table.name.clone();
                let Ok(count) = counter.ask(move |open| open.count(&table, &[])).await else {
                    continue;
                };
                let told = this.update(cx, |this, cx| {
                    if let State::Open(open) = &mut this.state {
                        open.counts.insert(name, count);
                        cx.notify();
                    }
                });
                if told.is_err() {
                    return;
                }
            }
        });
    }

    /// Stops all counting, which has the database locked against writing as long as it goes on.
    pub(super) fn stop_counting(&mut self, cx: &mut Context<Self>) {
        let State::Open(open) = &mut self.state else { return };
        open.counting = Task::ready(());
        if let Some(rows) = &open.rows {
            rows.update(cx, |rows, _| rows.stop_counting());
        }
    }

    /// Takes what is being written in a box.
    pub(super) fn commit(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Open(open) = &self.state
            && let Some(rows) = &open.rows
        {
            rows.update(cx, |rows, cx| rows.commit(window, cx));
        }
    }

    /// Shows the rows of the table called `name`, and not the box for SQL.
    pub(super) fn show_table(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Open(open) = &mut self.state {
            open.shows = Shows::Data;
        }
        self.show(name, window, cx);
        cx.notify();
    }

    /// Shows the table called `name` in the way one is shown now, or its rows instead of the box for SQL.
    fn pick(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Open(open) = &mut self.state
            && open.shows == Shows::Sql
        {
            open.shows = Shows::Data;
        }
        self.show(name, window, cx);
        cx.notify();
    }

    /// Reads what the table shown is made of, if that is to be seen.
    fn read_structure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Open(open) = &mut self.state else { return };
        let table = open
            .tables
            .iter()
            .find(|table| Some(&table.name) == open.shown.as_ref());
        open.structure = table.cloned().filter(|_| open.shows == Shows::Structure).map(|table| {
            let (session, can_change) = (open.session.clone(), !open.is_frozen);
            let view = cx.new(|cx| StructureView::new(&session, table, can_change, cx));
            let followed = cx.subscribe_in(&view, window, |this, _, asks: &Asks, window, cx| {
                let State::Open(open) = &this.state else { return };
                let shown = open.shown.clone();
                this.ask_for(asks, shown.as_deref(), window, cx);
            });
            (view, followed)
        });
        cx.notify();
    }

    /// Shows the rows of a table, what it is made of, or the box for SQL.
    pub(super) fn turn_to(&mut self, shows: Shows, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (path, host, is_private) = (self.path.clone(), self.host.clone(), self.is_private);
        let State::Open(open) = &mut self.state else { return };
        open.shows = shows;
        if shows == Shows::Sql {
            if open.sql.is_none() {
                let (session, edits) = (open.session.clone(), open.edits.clone());
                let sql = cx.new(|cx| SqlView::new((path, is_private), host, session, edits, window, cx));
                open.followed_sql = Some(cx.subscribe_in(&sql, window, |this, _, event: &SqlEvent, window, cx| {
                    this.on_sql(event, window, cx);
                }));
                open.sql = Some(sql);
            }
            if let Some(sql) = &open.sql {
                sql.update(cx, |sql, cx| {
                    sql.set_tables(open.tables.clone());
                    sql.focus(window, cx);
                });
            }
        }
        self.read_structure(window, cx);
    }

    /// Shows the table called `name`.
    pub(super) fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let host = self.host.clone();
        let State::Open(open) = &mut self.state else { return };
        let Some(table) = open.tables.iter().find(|table| table.name == name).cloned() else {
            return;
        };
        if open.shown.as_deref() == Some(name) && open.rows.is_some() {
            return;
        }
        let (session, counter, edits) = (open.session.clone(), open.counter.clone(), open.edits.clone());
        let rows = cx.new(|cx| Rows::new(session, counter, table, edits, host, window, cx));
        open.followed = Some(cx.observe(&rows, |_, _, cx| cx.notify()));
        open.rows = Some(rows);
        open.shown = Some(name.to_owned());
        self.read_structure(window, cx);
    }

    /// Looks whether another program has changed the database since it was read, and reads it again then.
    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Open(open) = &self.state else { return };
        let answer = open.session.ask(|open| said(open));
        self.checking = Some(cx.spawn_in(window, async move |this, cx| {
            let Ok(said) = answer.await else { return };
            this.update_in(cx, |this, window, cx| this.checked(said, window, cx))
                .ok();
        }));
    }

    fn checked(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        let State::Open(open) = &self.state else { return };
        if open.version == said.version {
            return;
        }
        let shown = open
            .shown
            .as_ref()
            .and_then(|name| open.tables.iter().find(|table| table.name == *name));
        if shown.is_some_and(|shown| !said.catalog.tables.contains(shown)) {
            // What is being written there is for the table as it was, which stays then.
            self.commit(window, cx);
        }
        let State::Open(open) = &mut self.state else { return };
        open.version = said.version;
        let tables = with_changed(&open.tables, said.catalog.tables, open.edits.read(cx));
        let shown = open.shown.as_ref();
        let of_shown = |tables: &[Arc<Table>]| tables.iter().find(|table| Some(&table.name) == shown).cloned();
        let is_same = of_shown(&open.tables) == of_shown(&tables);
        for table in &open.tables {
            if !tables.contains(table) {
                // A step says which column it was by its place, which is another one's now.
                open.edits.update(cx, |edits, _| edits.forget(&table.name));
            }
        }
        if is_same && shown.is_some() {
            open.tables = tables;
            if let Some(rows) = &open.rows {
                rows.update(cx, |rows, cx| rows.again(window, cx));
            }
        } else {
            let shown = open.shown.take();
            open.rows = None;
            open.tables = tables;
            let there = shown.filter(|name| open.tables.iter().any(|table| table.name == *name));
            let to = there.or_else(|| open.tables.first().map(|table| table.name.clone()));
            if let Some(to) = to {
                self.show(&to, window, cx);
            }
        }
        if let State::Open(open) = &self.state
            && let Some(sql) = &open.sql
        {
            sql.read(cx).set_tables(open.tables.clone());
        }
        let State::Open(open) = &mut self.state else { return };
        if let Some(next) = open.next.take() {
            self.show(&next, window, cx);
        }
        self.read_structure(window, cx);
        self.count(cx);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Keystroke { modifiers, key, .. } = &event.keystroke;
        let is_control = modifiers.control && !modifiers.alt && !modifiers.shift;
        match key.as_str() {
            "w" if is_control => {
                if self.may_close(window, cx) {
                    window.remove_window();
                }
            }
            "s" if is_control => self.save(window, cx),
            "z" if is_control => self.step(false, window, cx),
            "y" if is_control => self.step(true, window, cx),
            "f" if is_control => {
                if let State::Open(open) = &self.state
                    && open.shows == Shows::Data
                    && let Some(rows) = &open.rows
                {
                    rows.update(cx, |rows, cx| rows.find(window, cx));
                }
            }
            "f5" => self.check_again(window, cx),
            "r" if is_control => self.check_again(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Reads all of it again, whether it was changed or not.
    pub(super) fn check_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let State::Open(open) = &mut self.state {
            open.version = i64::MIN;
            self.check(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    /// The box for SQL, for tests.
    #[cfg(test)]
    pub(crate) fn sql(&self) -> Option<Entity<SqlView>> {
        match &self.state {
            State::Open(open) => open.sql.clone(),
            _ => None,
        }
    }

    /// The rows shown, for tests.
    #[cfg(test)]
    pub(crate) fn rows(&self) -> Option<Entity<Rows>> {
        match &self.state {
            State::Open(open) => open.rows.clone(),
            _ => None,
        }
    }

    #[expect(clippy::disallowed_methods, reason = "it is shown, and names no file")]
    fn name(&self) -> SharedString {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned().into()
    }

    fn title(&self, p: &FilesPalette) -> AnyElement {
        let name = self.name();
        TitleBar::new()
            .child(
                row_start()
                    .id("fg-database-title")
                    .role(Role::Heading)
                    .aria_label(name.clone())
                    .test_support()
                    .min_w_0()
                    .gap(px(8.))
                    .px(px(8.))
                    .text_size(size::XS)
                    .text_color(p.text)
                    .child(icon(IconName::Database).size(px(14.)).flex_none())
                    .child(div().min_w_0().truncate().child(isolate(name))),
            )
            .into_any_element()
    }

    /// A table in the list.
    fn item(open: &Opened, table: &Arc<Table>, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let is_shown = open.shows != Shows::Sql && open.shown.as_ref() == Some(&table.name);
        // What the rows know is newer than what was counted for the list.
        let known = open
            .rows
            .as_ref()
            .filter(|_| is_shown)
            .and_then(|rows| rows.read(cx).all());
        let count = known.or_else(|| open.counts.get(&table.name).copied());
        let count = count.map(|count| usize::try_from(count).unwrap_or(usize::MAX));
        let name = SharedString::from(table.name.clone());
        let said = match count {
            Some(count) => format!("{name}, {}", plural(count, "row")).into(),
            None => name.clone(),
        };
        let count = count.map(format_count);
        let sign = match table.kind {
            TableKind::Table => IconName::Table,
            TableKind::View => IconName::Eye,
            TableKind::Virtual => IconName::Search,
        };
        let (hover, ring) = (p.subtle_secondary, p.accent);
        let to = table.name.clone();
        row_start()
            .id(ElementId::from(format!("fg-database-table:{}", table.name)))
            .role(Role::Tab)
            .aria_label(said)
            .aria_selected(is_shown)
            .tab_index(0)
            .test_support()
            .h(ITEM)
            .flex_none()
            .gap(px(8.))
            .px(px(10.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .text_size(size::SM)
            .text_color(p.text)
            .when(is_shown, |item| item.bg(p.control))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(sign).size(px(14.)).flex_none())
            .child(div().flex_1().min_w_0().text_start().truncate().child(isolate(name)))
            .children(count.map(|count| {
                div()
                    .flex_none()
                    .text_size(size::XS)
                    .text_color(p.text_secondary)
                    .child(count)
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&to, window, cx)))
            .context_menu({
                let (this, name) = (cx.weak_entity(), table.name.clone());
                let (is_table, can_change) = (table.kind == TableKind::Table, !open.is_frozen);
                move |menu, _, _| table_menu(menu, &this, &name, is_table, can_change)
            })
            .into_any_element()
    }

    /// What there is to be shown beside the tables.
    pub(super) fn tabs(open: &Opened, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let tab = |id: &'static str, words: SharedString, shows: Shows| {
            let is_shown = open.shows == shows;
            let (hover, ring) = (p.subtle_secondary, p.accent);
            row_start()
                .id(id)
                .role(Role::Tab)
                .aria_label(words.clone())
                .aria_selected(is_shown)
                .tab_index(0)
                .test_support()
                .h(px(28.))
                .flex_none()
                .px(px(10.))
                .rounded(px(4.))
                .border_1()
                .border_color(transparent_black())
                .text_size(size::SM)
                .text_color(if is_shown { p.text } else { p.text_secondary })
                .when(is_shown, |tab| tab.bg(p.control).font_weight(FontWeight::SEMIBOLD))
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.border_color(ring))
                .child(words)
                .on_click(cx.listener(move |this, _, window, cx| this.turn_to(shows, window, cx)))
        };
        row_start()
            .id("fg-database-tabs")
            .role(Role::TabList)
            .aria_label(t!("View"))
            .flex_none()
            .gap(px(2.))
            .pr(px(8.))
            .child(tab("fg-database-tab-data", t!("Data"), Shows::Data))
            .child(tab("fg-database-tab-structure", t!("Structure"), Shows::Structure))
            .child(tab("fg-database-tab-sql", "SQL".into(), Shows::Sql))
            .into_any_element()
    }

    /// What there is to do with the database, over its tables.
    fn head(open: &Opened, p: &FilesPalette, cx: &Context<Self>) -> Div {
        let can_change = !open.is_frozen;
        let is_working = open.jobs.is_working();
        let this = cx.weak_entity();
        let new = Button::new("fg-database-new-table")
            .ghost()
            .xsmall()
            .icon(IconName::Plus)
            .accessibility_label(t!("New table…"))
            .tooltip(t!("New table…"))
            .disabled(!can_change)
            .on_click(cx.listener(|this, _, window, cx| this.ask_for(&Asks::NewTable, None, window, cx)));
        let more = Button::new("fg-database-more")
            .ghost()
            .xsmall()
            .icon(IconName::Ellipsis)
            .accessibility_label(t!("More for the database"))
            .tooltip(t!("More for the database"))
            .dropdown_menu(move |menu, _, _| {
                let item = |words: SharedString, sign: IconName, asks: Asks, can: bool| {
                    let this = this.clone();
                    PopupMenuItem::new(words)
                        .icon(sign)
                        .disabled(!can || is_working)
                        .on_click(move |_, window, cx| {
                            this.update(cx, |this, cx| this.ask_for(&asks, None, window, cx)).ok();
                        })
                };
                menu.item(item(t!("New table…"), IconName::Plus, Asks::NewTable, can_change))
                    .item(item(t!("Import rows…"), IconName::FileUp, Asks::Import, can_change))
                    .separator()
                    .item(item(t!("Check the database"), IconName::ShieldCheck, Asks::Check, true))
                    .item(item(
                        t!("Make the database smaller"),
                        IconName::Minimize2,
                        Asks::Compact,
                        can_change,
                    ))
            });
        row_start()
            .flex_none()
            .h(px(32.))
            .pl(px(10.))
            .gap(px(2.))
            .text_size(size::XS)
            .text_color(p.text_secondary)
            .child(div().flex_1().text_start().child(t!("Tables")))
            .child(new)
            .child(more)
    }

    /// The tables, whose arrow keys go from one to the next.
    fn side(open: &Opened, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let items = open.tables.iter().map(|table| Self::item(open, table, p, cx));
        let list = col()
            .id("fg-database-tables")
            .role(Role::TabList)
            .aria_label(t!("Tables"))
            .test_support()
            .flex_1()
            .min_h_0()
            .gap(px(2.))
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let State::Open(open) = &this.state else { return };
                let at = open
                    .tables
                    .iter()
                    .position(|table| Some(&table.name) == open.shown.as_ref())
                    .unwrap_or(0);
                let to = match event.keystroke.key.as_str() {
                    "up" => at.checked_sub(1),
                    "down" => Some(at + 1),
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(table) = to.and_then(|to| open.tables.get(to)) {
                    let name = table.name.clone();
                    this.pick(&name, window, cx);
                }
            }))
            .children(items);
        col()
            .w(SIDE)
            .flex_none()
            .h_full()
            .p(px(8.))
            .gap(px(4.))
            .child(Self::head(open, p, cx))
            .child(list)
            .into_any_element()
    }

    /// Something said in the middle of the window, and what can be done about it.
    fn middle(id: &'static str, says: SharedString, p: &FilesPalette, does: Option<Button>) -> AnyElement {
        col()
            .id(id)
            .role(Role::Status)
            .aria_label(says.clone())
            .test_support()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .p(px(24.))
            .text_color(p.text_secondary)
            .child(div().text_center().child(says))
            .children(does)
            .into_any_element()
    }
}

impl Render for DatabaseWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let body = match &self.state {
            State::Opening => Self::middle("fg-database-opening", t!("Loading…"), &p, None),
            State::Refused(refused) => {
                let again = Button::new("fg-database-open-again")
                    .label(t!("Try again"))
                    .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
                Self::middle("fg-database-not-open", why(refused), &p, Some(again))
            }
            State::Open(open) => {
                let shown = match (open.shows, &open.sql, &open.rows) {
                    (Shows::Sql, Some(sql), _) => sql.clone().into_any_element(),
                    (Shows::Structure, _, Some(_)) if open.structure.is_some() => {
                        let view = open.structure.as_ref().map(|(view, _)| view.clone());
                        div().size_full().children(view).into_any_element()
                    }
                    (_, _, Some(rows)) => rows.clone().into_any_element(),
                    _ => Self::middle("fg-database-empty", t!("There are no tables in it."), &p, None),
                };
                let note = if open.is_frozen {
                    Some(t!(
                        "It is in a place that can't be written to, so changes by other programs may not be seen."
                    ))
                } else if self.is_remote {
                    Some(t!(
                        "It is on another computer. SQLite can't rely on locks there, so change it only while nobody else has it open."
                    ))
                } else {
                    None
                };
                let note = note.map(|says| {
                    div()
                        .id("fg-database-note")
                        .role(Role::Status)
                        .aria_label(says.clone())
                        .test_support()
                        .flex_none()
                        .px(px(12.))
                        .py(px(6.))
                        .text_size(size::XS)
                        .text_color(p.text_secondary)
                        .child(says)
                });
                row_start()
                    .size_full()
                    .items_stretch()
                    .child(Self::side(open, &p, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .bg(p.file_area)
                            .border_t_1()
                            .border_color(p.card_stroke)
                            .map(|card| {
                                if glint_kit::i18n::is_rtl() {
                                    card.rounded_tr(px(8.)).border_r_1()
                                } else {
                                    card.rounded_tl(px(8.)).border_l_1()
                                }
                            })
                            .child(Self::bar(open, &p, cx))
                            .children(note)
                            .children(open.saving.trouble(open.jobs.trouble.clone(), cx))
                            .children(open.jobs.line(cx))
                            .child(div().flex_1().min_h_0().child(shown)),
                    )
                    .into_any_element()
            }
        };
        col()
            .id("fg-database")
            .role(Role::Group)
            .aria_label(self.name())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .size_full()
            .bg(theme::window_fill(cx))
            .text_color(p.text)
            .child(div().absolute().inset_0().bg(p.window))
            .child(self.title(&p))
            .child(div().flex_1().min_h_0().child(body))
    }
}

/// What can be done with the table called `name`.
fn table_menu(
    menu: PopupMenu,
    this: &WeakEntity<DatabaseWindow>,
    name: &str,
    is_table: bool,
    can_change: bool,
) -> PopupMenu {
    let ask = |asks: Asks| {
        let (this, name) = (this.clone(), name.to_owned());
        move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.ask_for(&asks, Some(&name), window, cx))
                .ok();
        }
    };
    let item = |words: SharedString, sign: IconName, asks: Asks| {
        let ask = ask(asks);
        PopupMenuItem::new(words)
            .icon(sign)
            .disabled(!can_change)
            .on_click(move |_, window, cx| ask(window, cx))
    };
    let menu = if is_table {
        menu.item(item(t!("Rename…"), IconName::Pencil, Asks::RenameTable))
            .item(item(t!("Import rows…"), IconName::FileUp, Asks::Import))
    } else {
        menu
    };
    let menu = menu
        .item(item(t!("Delete…"), IconName::Trash, Asks::DropTable))
        .separator()
        .label(t!("Export as"));
    let (this, name) = (this.clone(), name.to_owned());
    with_formats(
        menu,
        &(Rc::new(move |format, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.ask_for(&Asks::Export(format), Some(&name), window, cx);
            })
            .ok();
        }) as Rc<dyn Fn(_, &mut Window, &mut App)>),
    )
}

/// The tables `now`, but for those that `edits` are about: these stay as they `were`, since the changes are for their columns. They
/// can't be written then, which is said when that is tried.
fn with_changed(were: &[Arc<Table>], now: Vec<Table>, edits: &Edits) -> Vec<Arc<Table>> {
    let mut now: Vec<Arc<Table>> = now.into_iter().map(Arc::new).collect();
    for (name, _) in edits.changes().tables() {
        let Some(was) = were.iter().find(|table| table.name == name) else {
            continue;
        };
        match now.iter_mut().find(|table| table.name == name) {
            Some(table) => *table = was.clone(),
            None => now.push(was.clone()),
        }
    }
    now
}
