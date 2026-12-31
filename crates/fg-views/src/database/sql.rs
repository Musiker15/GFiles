//! SQL that someone writes themselves: the box for it, what came of it, and what was run before.

mod result;
mod words;

use self::result::ResultView;
use self::words::Words;
use super::edits::Edits;
use super::transfer::export_button;
use super::{Host, why};
use fg_database::{
    Danger, Format, Kind, NotRun, Outcome, Page, Refused, Rows, Session, Stopper, Table, at_cursor, dangers, statements,
};
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Editor, EditorState};
use glint_kit::{t, theme};
use glint_model::format::{format_count, plural};
use glint_views::dialogs::{self, Choice, Question};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// So many statements are kept for each database.
const MOST_KEPT: usize = 50;
/// A longer text isn't kept.
const MOST_LETTERS: usize = 20_000;
/// So many of them are in the menu.
const MOST_LISTED: usize = 20;
/// So many statements are named in the question before they are run.
const MOST_NAMED: usize = 6;
/// How high the box begins, and how low it gets.
const BOX: Pixels = px(200.);
const BOX_LEAST: Pixels = px(80.);

/// What the window has to do for it.
pub(super) enum SqlEvent {
    /// It may write to the database, so a copy is needed first. [`SqlView::start`] goes on.
    Writes,
    /// It is over, and the copy that was to be made for it is needed no more if nothing `is_written`.
    Ended { copy: Option<PathBuf>, is_written: bool },
    /// No copy could be made, so nothing was run.
    NoCopy(Refused),
    /// The result is to be written to a file.
    Export(Arc<Rows>, Format),
}

/// What is to be run.
#[derive(Clone)]
struct ToRun {
    sql: String,
    /// Where it is in the box.
    from: usize,
}

/// What came of it.
struct Said {
    text: SharedString,
    is_trouble: bool,
}

/// What it is doing.
enum Now {
    Nothing,
    Working {
        /// What ends it. There is nothing to end while the database is opened.
        stopper: Option<Stopper>,
        _task: Task<()>,
    },
}

/// The view.
pub(crate) struct SqlView {
    path: PathBuf,
    host: Rc<dyn Host>,
    /// What reads the cells of the tables. It isn't asked for a result, whose cells are all there.
    reader: Session,
    /// What runs it, once something was run.
    session: Option<Session>,
    edits: Entity<Edits>,
    editor: Entity<EditorState>,
    words: Rc<Words>,
    wanted: Option<ToRun>,
    now: Now,
    said: Option<Said>,
    result: Option<Entity<ResultView>>,
    /// What was run before, the last first.
    history: Vec<String>,
    /// Whether the database is in a folder with a password. What is asked of it says something of what is in it, so that isn't kept,
    /// even once the folder is locked while this is still there.
    is_private: bool,
    _edited: Subscription,
}

impl EventEmitter<SqlEvent> for SqlView {}

gpui_kit::actions!(database, [RunOne, RunAll]);

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds the keys that run what is in the box. There they outrank the box's own.
fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("ctrl-enter", RunOne, Some("DatabaseSql > Input")),
        KeyBinding::new("ctrl-shift-enter", RunAll, Some("DatabaseSql > Input")),
    ]);
}

impl SqlView {
    pub(super) fn new(
        (path, is_private): (PathBuf, bool),
        host: Rc<dyn Host>,
        reader: Session,
        edits: Entity<Edits>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        bind_keys(cx);
        let words = Rc::new(Words::default());
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .line_number(true)
                .soft_wrap(false)
                .searchable(false)
                .folding(false)
                .language("sql")
                .placeholder(t!("Write SQL here, such as SELECT * FROM …"));
            editor.lsp_mut().completion_provider = Some(words.clone());
            editor
        });
        let history = if is_private { Vec::new() } else { host.history(&path) };
        Self {
            path,
            host,
            reader,
            session: None,
            _edited: cx.observe(&edits, |_, _, cx| cx.notify()),
            edits,
            editor,
            words,
            wanted: None,
            now: Now::Nothing,
            said: None,
            result: None,
            history,
            is_private,
        }
    }

    /// These are the tables now.
    pub(super) fn set_tables(&self, tables: Vec<Arc<Table>>) {
        self.words.set(tables);
    }

    /// Has the keyboard in the box.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    pub(super) const fn is_working(&self) -> bool {
        matches!(self.now, Now::Working { .. })
    }

    /// Runs nothing, as the changes in the tables are being written just now, or something else `is_done` with the database.
    pub(super) fn has_to_wait(&mut self, is_done: bool, cx: &mut Context<Self>) {
        self.wanted = None;
        let says = if is_done {
            t!("Something else is being done with the database. Try again once that is done.")
        } else {
            t!("Nothing was run, as your changes are being saved. Run it again once they are.")
        };
        self.say(says, true);
        cx.notify();
    }

    /// Runs what is selected, or else the statement the cursor is in, or all of them.
    fn run(&mut self, is_all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_working() {
            return;
        }
        let editor = self.editor.read(cx);
        let (text, selected, cursor) = (editor.value(), editor.selected_range(), editor.cursor());
        let range = if is_all {
            Some(0..text.len())
        } else if selected.is_empty() {
            at_cursor(&statements(&text), cursor)
        } else {
            Some(selected)
        };
        let wanted = range.and_then(|range| {
            Some(ToRun {
                sql: text.get(range.clone())?.to_owned(),
                from: range.start,
            })
        });
        self.result = None;
        self.said = None;
        self.wanted = wanted.filter(|wanted| !statements(&wanted.sql).is_empty());
        if self.wanted.is_some() {
            self.look(window, cx);
        } else {
            self.say(t!("There is nothing to run."), false);
        }
        cx.notify();
    }

    /// Finds out whether what is wanted may write, and asks before it does something that may not be meant.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ToRun { sql, .. }) = self.wanted.clone() else {
            return;
        };
        let (session, path, is_private) = (self.session.clone(), self.path.clone(), self.is_private);
        let task = cx.spawn_in(window, async move |this, cx| {
            let session = match session {
                Some(session) => Ok(session),
                None => Session::for_sql(&path, is_private).await,
            };
            let looked = match &session {
                Ok(session) => {
                    let answer = session.ask(move |open| Ok(open.may_write(&sql)));
                    answer.await.map_err(NotRun::Refused).and_then(|looked| looked)
                }
                Err(refused) => Err(NotRun::Refused(refused.clone())),
            };
            this.update_in(cx, |this, window, cx| {
                this.now = Now::Nothing;
                this.session = session.ok();
                match looked {
                    Ok(writes) => this.ask(writes, window, cx),
                    Err(why) => this.failed(why, false, None, window, cx),
                }
                cx.notify();
            })
            .ok();
        });
        self.now = Now::Working {
            stopper: None,
            _task: task,
        };
    }

    fn ask(&mut self, writes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ToRun { sql, .. }) = &self.wanted else { return };
        let dangers = dangers(sql);
        let named = dangers.iter().take(MOST_NAMED).filter_map(|(at, danger)| {
            let statement = in_a_line(sql.get(at.clone())?);
            Some(match danger {
                Danger::DeletesAll => t!("This deletes all rows, as it has no WHERE: {sql}", sql = statement),
                Danger::ChangesAll => t!("This changes all rows, as it has no WHERE: {sql}", sql = statement),
                Danger::Drops => t!("This deletes what is in it for good: {sql}", sql = statement),
            })
        });
        let mut lines: Vec<String> = named.map(Into::into).collect();
        if let Some(more) = dangers.len().checked_sub(MOST_NAMED + 1) {
            lines.push(t!("And {n} more", n = format_count(more + 1)).into());
        }
        if lines.is_empty() {
            self.go_on(writes, window, cx);
            return;
        }
        let this = cx.weak_entity();
        dialogs::choose(
            window,
            cx,
            t!("Run it?"),
            SharedString::from(lines.join("\n\n")),
            vec![Choice::leave("fg-database-sql-cancel", t!("Cancel"))],
            Choice::new("fg-database-sql-sure", t!("Run"), move |window, cx| {
                this.update(cx, |this, cx| this.go_on(writes, window, cx)).ok();
            }),
            Question::Danger,
        );
    }

    fn go_on(&mut self, writes: bool, window: &mut Window, cx: &mut Context<Self>) {
        if writes {
            cx.emit(SqlEvent::Writes);
        } else {
            self.start(None, false, window, cx);
        }
    }

    /// Runs what is wanted. If it `writes`, the database is copied to `copy` first.
    pub(super) fn start(&mut self, copy: Option<PathBuf>, writes: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_working() {
            return;
        }
        let (Some(ToRun { sql, .. }), Some(session)) = (self.wanted.clone(), &self.session) else {
            return;
        };
        let to = copy.clone();
        let answer = session.ask(move |open| {
            if let Some(folder) = to.as_deref().and_then(Path::parent) {
                // Where that fails, the copy does too, and says why.
                std::fs::create_dir_all(folder).ok();
            }
            let ran = open.run(&sql, to.as_deref());
            if let (Err(why), Some(copy)) = (&ran, &to)
                && !matches!(why, NotRun::NoCopy(_))
            {
                // The window, which could do this too, may be gone by now.
                std::fs::remove_file(copy).ok();
            }
            // What the table shows is made ready here, as it can be a lot.
            Ok(ran.map(|mut ran| {
                let result = ran.result.take().map(|rows| {
                    let page = Page::Cells(rows.cells());
                    (rows, page)
                });
                (ran, result)
            }))
        });
        let stopper = answer.stopper();
        let task = cx.spawn_in(window, async move |this, cx| {
            let ran = answer.await.map_err(NotRun::Refused).and_then(|ran| ran);
            this.update_in(cx, |this, window, cx| {
                this.now = Now::Nothing;
                match ran {
                    Ok((ran, result)) => this.done(&ran, result, copy, window, cx),
                    Err(why) => this.failed(why, writes, copy, window, cx),
                }
                cx.notify();
            })
            .ok();
        });
        self.now = Now::Working {
            stopper: Some(stopper),
            _task: task,
        };
        cx.notify();
    }

    /// Ends what runs. It says itself that it was stopped, or that it was over already.
    fn stop(&self) {
        if let Now::Working {
            stopper: Some(stopper), ..
        } = &self.now
        {
            stopper.stop();
        }
    }

    fn say(&mut self, text: SharedString, is_trouble: bool) {
        self.said = Some(Said { text, is_trouble });
    }

    fn done(
        &mut self,
        ran: &Outcome,
        result: Option<(Rows, Page)>,
        copy: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let given = result.as_ref().map(|(rows, _)| {
            let count = rows.rows.len();
            if rows.is_cut {
                t!("The first {n} rows are shown. There are more.", n = format_count(count))
            } else {
                plural(count, "row").into()
            }
        });
        let changed = ran.changed.map(|count| match (count, &given) {
            // A table may have been made, for one.
            (0, None) => t!("Done"),
            _ if ran.besides > 0 => t!(
                "Rows changed: {n}, and {more} more by triggers or foreign keys",
                n = format_count(count),
                more = format_count(ran.besides)
            ),
            _ => t!("Rows changed: {n}", n = format_count(count)),
        });
        let text = match (changed, given) {
            (Some(changed), Some(given)) => format!("{changed} · {given}").into(),
            (changed, given) => changed.or(given).unwrap_or_else(|| t!("Done")),
        };
        self.say(text, false);
        self.result = result.map(|rows| {
            let (reader, edits, host) = (self.reader.clone(), self.edits.clone(), self.host.clone());
            cx.new(|cx| ResultView::new(rows, reader, edits, host, window, cx))
        });
        if let Some(wanted) = self.wanted.take() {
            self.remember(&wanted.sql, cx);
        }
        cx.emit(SqlEvent::Ended {
            copy,
            is_written: ran.changed.is_some(),
        });
    }

    /// Says why nothing was done. `writes` says whether something would have been written.
    fn failed(
        &mut self,
        why_not: NotRun,
        writes: bool,
        copy: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match why_not {
            NotRun::NoCopy(refused) => {
                // It is still wanted, if someone does without the copy.
                cx.emit(SqlEvent::NoCopy(refused));
                return;
            }
            NotRun::Refused(refused) | NotRun::Statement { refused, .. } if refused.kind == Kind::Stopped => {
                t!("It was stopped. Nothing was changed.")
            }
            NotRun::Refused(refused) => t!("Nothing was run: {why}", why = why(&refused)),
            NotRun::Statement { at, refused } => {
                self.show_statement(at, window, cx);
                if writes {
                    t!("Nothing was changed: {why}", why = why(&refused))
                } else {
                    t!("Nothing was run: {why}", why = why(&refused))
                }
            }
            NotRun::Transaction(at) => {
                self.show_statement(at, window, cx);
                t!(
                    "GFiles runs what you run together as one transaction, so BEGIN and COMMIT do nothing by themselves."
                )
            }
            NotRun::Links(at) => {
                self.show_statement(at, window, cx);
                t!("Foreign keys can only be switched on or off at the beginning or at the end. Nothing was changed.")
            }
            NotRun::Alone(at) => {
                self.show_statement(at, window, cx);
                t!("This can only be run by itself, not together with other statements. Nothing was changed.")
            }
            NotRun::InUse(at) => {
                self.show_statement(at, window, cx);
                t!(
                    "This can only be changed while nothing else has the database open, and this window has it open itself. Nothing was changed."
                )
            }
            NotRun::Place(at) => {
                self.show_statement(at, window, cx);
                t!("There is a placeholder such as ? or :name in it, which has no value here. Nothing was changed.")
            }
            NotRun::Rollback(at) => {
                self.show_statement(at, window, cx);
                t!("GFiles runs all of it as one transaction, so ROLLBACK can't be used here. Nothing was changed.")
            }
        };
        self.say(text, true);
        self.wanted = None;
        cx.emit(SqlEvent::Ended {
            copy,
            is_written: false,
        });
    }

    /// Puts the cursor before the statement at `at` of what was run. It isn't selected, as the next key would write over it.
    fn show_statement(&self, at: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ToRun { sql, from }) = &self.wanted else {
            return;
        };
        let range = from + at.start..from + at.end;
        self.editor.update(cx, |editor, cx| {
            // Something else may have been written there meanwhile.
            if editor.value().get(range.clone()) == sql.get(at) {
                editor.set_selected_range(range.start..range.start, cx);
                editor.focus(window, cx);
            }
        });
    }

    /// Keeps `sql` as what was run last.
    fn remember(&mut self, sql: &str, cx: &mut Context<Self>) {
        let sql = sql.trim();
        if sql.len() > MOST_LETTERS {
            return;
        }
        self.history.retain(|kept| kept != sql);
        self.history.insert(0, sql.to_owned());
        self.history.truncate(MOST_KEPT);
        self.keep_history(cx);
    }

    fn keep_history(&self, cx: &mut Context<Self>) {
        if !self.is_private {
            self.host.keep_history(&self.path, self.history.clone(), cx);
        }
    }

    fn forget_history(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.keep_history(cx);
        cx.notify();
    }

    /// Puts `sql` in the box, in the place of what is there. That can be taken back.
    fn write(&self, sql: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.replace_all(sql.to_owned(), window, cx);
            let end = editor.value().len();
            editor.set_selected_range(end..end, cx);
            editor.focus(window, cx);
        });
    }

    fn past(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let past: Vec<String> = self.history.iter().take(MOST_LISTED).cloned().collect();
        Button::new("fg-database-sql-history")
            .ghost()
            .small()
            .icon(IconName::RotateCcwClock)
            .label(t!("History"))
            .disabled(past.is_empty())
            .dropdown_menu(move |menu, _, _| {
                let menu = past.iter().fold(menu, |menu, sql| {
                    let (this, sql) = (this.clone(), sql.clone());
                    menu.item(PopupMenuItem::new(in_a_line(&sql)).on_click(move |_, window, cx| {
                        this.update(cx, |this, cx| this.write(&sql, window, cx)).ok();
                    }))
                });
                let this = this.clone();
                menu.separator()
                    .item(
                        PopupMenuItem::new(t!("Clear history"))
                            .icon(IconName::Trash)
                            .on_click(move |_, _, cx| {
                                this.update(cx, Self::forget_history).ok();
                            }),
                    )
            })
    }

    fn bar(&self, cx: &Context<Self>) -> Div {
        let is_working = self.is_working();
        let can_stop = matches!(&self.now, Now::Working { stopper: Some(_), .. });
        let run = Button::new("fg-database-sql-run")
            .primary()
            .small()
            .icon(IconName::Play)
            .label(t!("Run"))
            .tooltip(t!(
                "Run what is selected, or the statement the cursor is in (Ctrl+Enter)"
            ))
            .loading(is_working)
            .disabled(is_working)
            .on_click(cx.listener(|this, _, window, cx| this.run(false, window, cx)));
        let all = Button::new("fg-database-sql-all")
            .ghost()
            .small()
            .label(t!("Run all"))
            .tooltip(t!("Run all statements as one (Ctrl+Shift+Enter)"))
            .disabled(is_working)
            .on_click(cx.listener(|this, _, window, cx| this.run(true, window, cx)));
        let stop = Button::new("fg-database-sql-stop")
            .ghost()
            .small()
            .icon(IconName::Square)
            .label(t!("Stop"))
            .disabled(!can_stop)
            .on_click(cx.listener(|this, _, _, _| this.stop()));
        row_start()
            .flex_none()
            .h(px(40.))
            .px(px(8.))
            .gap(px(4.))
            .child(run)
            .child(all)
            .child(stop)
            .child(div().flex_1())
            .children(self.result.clone().map(|result| {
                let this = cx.weak_entity();
                export_button("fg-database-sql-export", is_working, move |format, _, cx| {
                    let rows = result.read(cx).rows().clone();
                    this.update(cx, |_, cx| cx.emit(SqlEvent::Export(rows, format))).ok();
                })
            }))
            .child(self.past(cx))
    }

    /// What came of it, between the box and the result.
    fn line(&self, cx: &App) -> Option<AnyElement> {
        let t = theme::tokens(cx);
        let (text, is_trouble) = match (&self.said, self.is_working()) {
            (_, true) => (t!("Running…"), false),
            (Some(said), false) => (said.text.clone(), said.is_trouble),
            (None, false) => return None,
        };
        let line = div()
            .id("fg-database-sql-said")
            .role(if is_trouble { Role::Alert } else { Role::Status })
            .aria_label(text.clone())
            .test_support()
            .flex_none()
            .px(px(12.))
            .py(px(6.))
            .text_size(theme::size::SM)
            .text_start()
            .text_color(if is_trouble { t.destructive } else { t.muted_foreground })
            .child(text);
        Some(line.into_any_element())
    }

    #[cfg(test)]
    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    #[cfg(test)]
    pub(crate) fn result(&self) -> Option<&Entity<ResultView>> {
        self.result.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn history(&self) -> &[String] {
        &self.history
    }
}

/// `sql` as it fits into a line.
fn in_a_line(sql: &str) -> String {
    let words = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(80) {
        Some((at, _)) => format!("{}…", words.get(..at).unwrap_or_default()),
        None => words,
    }
}

impl Render for SqlView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        // They are only in this window.
        let unsaved = (!self.edits.read(cx).changes().is_empty()).then(|| {
            let says = t!("What you changed in the tables and didn't save isn't in the results.");
            div()
                .id("fg-database-sql-unsaved")
                .role(Role::Status)
                .aria_label(says.clone())
                .test_support()
                .flex_none()
                .px(px(12.))
                .pb(px(6.))
                .text_size(theme::size::XS)
                .text_color(p.text_secondary)
                .child(says)
        });
        let editor = div()
            .key_context("DatabaseSql")
            .on_action(cx.listener(|this, _: &RunOne, window, cx| this.run(false, window, cx)))
            .on_action(cx.listener(|this, _: &RunAll, window, cx| this.run(true, window, cx)))
            .size_full()
            .child(
                Editor::new(&self.editor)
                    .appearance(false)
                    .bordered(false)
                    .aria_label("SQL")
                    .text_size(theme::size::SM)
                    .size_full(),
            );
        let below = col()
            .size_full()
            .min_h_0()
            .children(self.line(cx))
            .child(div().flex_1().min_h_0().children(self.result.clone()));
        col()
            .id("fg-database-sql")
            .role(Role::Group)
            .aria_label("SQL")
            .test_support()
            .size_full()
            .min_h_0()
            .child(self.bar(cx))
            .children(unsaved)
            .child(
                div().flex_1().min_h_0().child(
                    v_resizable("fg-database-sql-split")
                        .child(
                            resizable_panel()
                                .size(BOX)
                                .size_range(BOX_LEAST..Pixels::MAX)
                                .child(editor),
                        )
                        .child(resizable_panel().child(below)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::words::Words;
    use super::*;

    #[test]
    fn what_fits_is_suggested() {
        let rows = |columns: &[(&str, &str)]| Rows {
            columns: columns.iter().map(|(name, _)| (*name).to_owned()).collect(),
            declared: columns.iter().map(|(_, declared)| (*declared).to_owned()).collect(),
            ..Rows::default()
        };
        let table = |name: &str, columns: &[(&str, &str)]| {
            let mut table = rows(columns).table();
            table.name = name.into();
            Arc::new(table)
        };
        let words = Words::default();
        words.set(vec![
            table(
                "people",
                &[("id", "INTEGER"), ("name", "TEXT"), ("a word", ""), ("order", "INT")],
            ),
            table("orders", &[("id", "INTEGER"), ("paid", "INT")]),
            table("old stock", &[("name", "TEXT")]),
        ]);
        for (sql, expected) in [
            ("SEL|", &["SELECT"][..]),
            ("SELECT na| FROM people", &["name"]),
            ("SELECT na|", &[]),
            (
                "SELECT * FROM o|",
                &["orders", "\"old stock\"", "OFFSET", "ON", "OR", "ORDER"],
            ),
            ("SELECT p.| FROM people p", &["id", "name", "\"a word\"", "\"order\""]),
            ("SELECT p.pa| FROM people AS x JOIN orders AS p", &["paid"]),
            ("SELECT x.| FROM people", &[]),
            ("SELECT p.pa| FROM people p; SELECT * FROM orders p", &[]),
            ("SELECT 1 FROM orders p; SELECT p.na| FROM people p", &["name"]),
            // All of it is there, so Enter begins a new line.
            ("SELECT|", &[]),
            ("SELECT '| FROM people'", &[]),
            ("SELECT 1 -- na| FROM people", &[]),
            ("SELECT 1|", &[]),
            ("|", &[]),
        ] {
            let at = sql.find('|').expect("a cursor");
            let (all, _) = words.at(&sql.replace('|', ""), at);
            let texts: Vec<_> = all.iter().map(|one| one.text.as_str()).collect();
            assert_eq!(texts, expected, "{sql}");
        }
    }

    #[test]
    fn a_statement_is_shown_in_a_line() {
        assert_eq!(in_a_line("SELECT 1,\n\t 2"), "SELECT 1, 2");
        assert_eq!(in_a_line(&"ä".repeat(90)).chars().count(), 81);
    }
}
