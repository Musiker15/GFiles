//! How what was changed is written to the database, what is asked before, and what is said when that can't be.

use super::edits::{Edited, Edits};
use super::grid::bytes;
use super::jobs::{Asks, Exported};
use super::rows::Rows;
use super::sql::SqlEvent;
use super::transfer::export_button;
use super::why;
use super::window::{DatabaseWindow, Opened, Shows, State};
use crate::locked;
use fg_database::{Conflict, How, Kind, NotWritten, RowId, text_of};
use fg_theme::FilesPalette;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::{format_count, plural};
use glint_views::dialogs::{self, Choice, Question};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Of a larger database a copy isn't made without asking.
const LARGE: u64 = 1 << 30;
/// So long a copy is kept.
const KEPT: Duration = Duration::from_hours(7 * 24);
/// So many rows that others have changed too are named.
const MOST_NAMED: usize = 6;

/// What is known of the saving.
#[derive(Default)]
pub(super) struct Saving {
    /// The copy that was made before the first time something was written.
    pub(super) copy: Option<PathBuf>,
    /// Whether nobody wants one.
    is_without_copy: bool,
    /// Whether it was asked about, as the database is large.
    is_asked: bool,
    /// The saving that waits until all changes are known, or goes on.
    wants: Option<Wants>,
    /// What others have written that is to be written over, as someone has said.
    over: Vec<Conflict>,
    writing: Option<Task<()>>,
    /// Whether the window closes once all is written.
    closes: bool,
    /// Why nothing was written.
    pub(super) trouble: Option<SharedString>,
}

/// What goes on once it is known whether a copy is made.
#[derive(Clone, Copy)]
enum Then {
    Save(Wants),
    /// What someone wrote in SQL is run.
    Run,
    /// What is wanted of the whole database is done.
    Job,
}

/// Whether the database is copied before it is written to.
enum Backup {
    /// It is known: the copy goes there, or there is none.
    Ready(Option<PathBuf>),
    /// Someone is asked first.
    Asked,
}

/// How it is to be saved.
#[derive(Clone, Copy, Default)]
struct Wants {
    is_over_others: bool,
    /// The window closes afterwards.
    closes: bool,
}

impl Saving {
    /// Why nothing was written, over the rows.
    pub(super) fn trouble(&self, of_job: Option<SharedString>, cx: &App) -> Option<AnyElement> {
        let says = self.trouble.clone().or(of_job)?;
        let line = div()
            .id("fg-database-trouble")
            .role(Role::Alert)
            .aria_label(says.clone())
            .test_support()
            .flex_none()
            .px(px(12.))
            .py(px(6.))
            .text_size(theme::size::SM)
            .text_color(theme::tokens(cx).destructive)
            .child(says);
        Some(line.into_any_element())
    }
}

impl Opened {
    /// Whether SQL runs. Even what only reads can keep others from writing.
    pub(super) fn runs_sql(&self, cx: &App) -> bool {
        self.sql.as_ref().is_some_and(|sql| sql.read(cx).is_working())
    }
}

impl DatabaseWindow {
    pub(super) fn database(&mut self) -> Option<&mut Opened> {
        match &mut self.state {
            State::Open(open) => Some(open),
            _ => None,
        }
    }

    /// Something happened to the changes.
    pub(super) fn edited(&mut self, event: &Edited, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Edited::Stepped(table) => self.show_table(table, window, cx),
            Edited::Failed(title, why) => {
                // Not all of what was to be saved is there.
                if let Some(open) = self.database() {
                    open.saving.wants = None;
                }
                window.push_notification(Notification::error(why.clone()).title(title.clone()), cx);
                return;
            }
            Edited::Changed => {}
        }
        let Some(open) = self.database() else { return };
        let edits = open.edits.read(cx);
        if edits.is_writing() || edits.is_waiting() {
            return;
        }
        if edits.changes().is_empty() {
            open.saving.trouble = None;
        }
        if let Some(wants) = open.saving.wants.take() {
            self.save_as_wanted(wants, window, cx);
        }
    }

    /// Takes the last step back, or again if it `is_redo`.
    pub(super) fn step(&mut self, is_redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if let Some(open) = self.database() {
            open.edits.update(cx, |edits, cx| edits.step(is_redo, cx));
        }
    }

    /// Writes all changes to the database.
    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.save_as_wanted(Wants::default(), window, cx);
    }

    fn save_as_wanted(&mut self, wants: Wants, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.database() else { return };
        let edits = open.edits.read(cx);
        if edits.is_writing() {
            return;
        }
        if edits.is_waiting() {
            open.saving.wants = Some(wants);
            return;
        }
        if edits.changes().is_empty() {
            if wants.closes {
                window.remove_window();
            }
            return;
        }
        if open.runs_sql(cx) {
            self.say(
                t!("Nothing was saved, as SQL is running. Save again once it is done."),
                cx,
            );
            return;
        }
        if open.jobs.is_working() {
            self.say(
                t!("Something else is being done with the database. Try again once that is done."),
                cx,
            );
            return;
        }
        if let Backup::Ready(copy) = self.copy_for(Then::Save(wants), window, cx) {
            self.write(copy, wants, window, cx);
        }
    }

    /// Runs what someone wrote in SQL and that may write to the database.
    pub(super) fn run_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.database() else { return };
        let Some(sql) = open.sql.clone() else { return };
        let is_working = open.jobs.is_working();
        if is_working || open.edits.read(cx).is_writing() {
            sql.update(cx, |sql, cx| sql.has_to_wait(is_working, cx));
            return;
        }
        let Backup::Ready(copy) = self.copy_for(Then::Run, window, cx) else {
            return;
        };
        self.stop_counting(cx);
        sql.update(cx, |sql, cx| sql.start(copy, true, window, cx));
    }

    /// What someone wrote in SQL was run, or couldn't be.
    pub(super) fn on_sql(&mut self, event: &SqlEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            SqlEvent::Writes => self.run_sql(window, cx),
            SqlEvent::Export(rows, format) => {
                let what = Exported::Result(rows.clone());
                self.export(what, "result", *format, window, cx);
            }
            SqlEvent::Ended { copy, is_written } => {
                let copy = copy.clone();
                if *is_written {
                    if let Some(open) = self.database() {
                        // The first one is the one that leads back.
                        open.saving.copy = open.saving.copy.take().or(copy);
                    }
                    self.check_again(window, cx);
                } else {
                    if let Some(copy) = copy {
                        std::fs::remove_file(copy).ok();
                    }
                    self.count(cx);
                }
            }
            SqlEvent::NoCopy(refused) => {
                let reason = t!(
                    "No copy of the database could be made, so nothing was run: {why}",
                    why = why(refused)
                );
                Self::ask_without_copy(reason, Then::Run, window, cx);
                self.count(cx);
            }
        }
        cx.notify();
    }

    /// Where the database is to be copied before something is done with all of it. `None` if that is asked first.
    #[expect(clippy::option_option, reason = "asked first, no copy, or this one")]
    pub(super) fn copy_of_job(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Option<PathBuf>> {
        match self.copy_for(Then::Job, window, cx) {
            Backup::Ready(copy) => Some(copy),
            Backup::Asked => None,
        }
    }

    /// Asks whether something is to be done with all of the database though no copy of it could be made.
    pub(super) fn ask_job_without_copy(refused: &fg_database::Refused, window: &mut Window, cx: &mut Context<Self>) {
        let reason = t!(
            "No copy of the database could be made, so nothing was changed: {why}",
            why = why(refused)
        );
        Self::ask_without_copy(reason, Then::Job, window, cx);
    }

    /// Goes on with `then` after something was asked.
    fn go_on(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        match then {
            Then::Save(wants) => self.save_as_wanted(wants, window, cx),
            Then::Run => self.run_sql(window, cx),
            Then::Job => self.do_wanted(window, cx),
        }
    }

    /// Where the database is to be copied before it is written to, or that it isn't. If that is asked first, the answer goes on
    /// with `then`.
    fn copy_for(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) -> Backup {
        let path = self.path.clone();
        let is_private = self.is_private || is_in_locked_folder(&path, cx);
        let folder = self.host.copies();
        let Some(open) = self.database() else {
            return Backup::Asked;
        };
        if open.saving.copy.is_some() || open.saving.is_without_copy {
            Backup::Ready(None)
        } else if is_private {
            let reason = t!(
                "The database is in a folder with a password. A copy to go back to would be outside of it, where anyone at this PC could read it, so GFiles makes none."
            );
            Self::ask_without_copy(reason, then, window, cx);
            Backup::Asked
        } else {
            let size = size_of(&path);
            if size > LARGE && !open.saving.is_asked {
                Self::ask_for_copy(size, then, window, cx);
                return Backup::Asked;
            }
            Backup::Ready(folder.map(|folder| folder.join(name_of_copy(&path, SystemTime::now()))))
        }
    }

    /// Asks whether a copy of a database of this `size` is to be made first.
    fn ask_for_copy(size: u64, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let (this, that) = (cx.weak_entity(), cx.weak_entity());
        let with = Choice::new(
            "fg-database-with-copy",
            match then {
                Then::Save(_) => t!("Make a copy and save"),
                Then::Run => t!("Make a copy and run it"),
                Then::Job => t!("Make a copy and go on"),
            },
            move |window, cx| {
                this.update(cx, |this, cx| {
                    if let Some(open) = this.database() {
                        open.saving.is_asked = true;
                    }
                    this.go_on(then, window, cx);
                })
                .ok();
            },
        );
        dialogs::choose(
            window,
            cx,
            t!("Make a copy of the database first?"),
            t!(
                "Before it is written to for the first time, GFiles makes a copy that leads back. This one takes {size}, and the copy is deleted after 7 days.",
                size = bytes(usize::try_from(size).unwrap_or(usize::MAX))
            ),
            vec![
                Choice::leave("fg-database-copy-cancel", t!("Cancel")),
                without_copy(that, then),
            ],
            with,
            Question::Plain,
        );
    }

    fn write(&mut self, copy: Option<PathBuf>, wants: Wants, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_counting(cx);
        let Some(open) = self.database() else { return };
        open.saving.trouble = None;
        let changes = open.edits.read(cx).changes().clone();
        let tables: Vec<_> = open.tables.iter().map(|table| (**table).clone()).collect();
        open.edits.update(cx, |edits, cx| edits.set_writing(true, cx));
        let how = How {
            over: if wants.is_over_others {
                open.saving.over.clone()
            } else {
                Vec::new()
            },
            copy: copy.clone(),
        };
        let answer = open.session.ask(move |open| {
            if let Some(folder) = how.copy.as_deref().and_then(Path::parent) {
                // Where that fails, the copy does too, and says why.
                std::fs::create_dir_all(folder).ok();
            }
            let written = open.write(&changes, &tables, &how);
            if let (Err(why), Some(copy)) = (&written, &how.copy)
                && !matches!(why, NotWritten::NoCopy(_))
            {
                // The window, which could do this too, may be gone by now.
                std::fs::remove_file(copy).ok();
            }
            Ok(written)
        });
        // It is written to its end, whatever becomes of the window.
        let answer = answer.to_the_end();
        open.saving.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let written = answer.await.map_err(NotWritten::Refused).and_then(|written| written);
            this.update_in(cx, |this, window, cx| this.written(written, copy, wants, window, cx))
                .ok();
        }));
        cx.notify();
    }

    fn written(
        &mut self,
        written: Result<(), NotWritten>,
        copy: Option<PathBuf>,
        wants: Wants,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.database() else { return };
        open.saving.writing = None;
        let edits = open.edits.clone();
        if let (Ok(()), Some(copy)) = (&written, copy) {
            open.saving.copy = Some(copy);
        }
        let closes = wants.closes || std::mem::take(&mut open.saving.closes);
        edits.update(cx, |edits, cx| {
            if written.is_ok() {
                edits.clear(cx);
            }
            edits.set_writing(false, cx);
        });
        match written {
            Ok(()) => {
                if closes {
                    window.remove_window();
                    return;
                }
                if let Some(rows) = self.database().and_then(|open| open.rows.clone()) {
                    rows.update(cx, |rows, cx| rows.saved(window, cx));
                }
                window.push_notification(Notification::success(t!("Saved")), cx);
                self.check_again(window, cx);
            }
            Err(why) => {
                self.not_written(why, wants, window, cx);
                self.count(cx);
            }
        }
        cx.notify();
    }

    /// Says why nothing was written, and what can be done about it.
    fn not_written(&mut self, why_not: NotWritten, wants: Wants, window: &mut Window, cx: &mut Context<Self>) {
        match why_not {
            NotWritten::Refused(refused) if refused.kind == Kind::Locked => self.say_who_locks(window, cx),
            NotWritten::Refused(refused) => self.say(t!("Nothing was saved: {why}", why = why(&refused)), cx),
            NotWritten::Row { table, row, refused } => {
                let says = t!(
                    "Nothing was saved. The database doesn't take the row {row} of {table}: {why}",
                    row = Edits::name_of(&row),
                    table = table.clone(),
                    why = why(&refused)
                );
                self.say(says, cx);
                self.go_to(&table, row, window, cx);
            }
            NotWritten::Structure(table) => self.say(
                t!(
                    "Nothing was saved. {table} is built in another way than when you changed it. Discard the changes to go on with it.",
                    table = table
                ),
                cx,
            ),
            NotWritten::NoCopy(refused) => {
                let reason = t!(
                    "No copy of the database could be made, so nothing was saved: {why}",
                    why = why(&refused)
                );
                Self::ask_without_copy(reason, Then::Save(wants), window, cx);
            },
            NotWritten::Conflicts(conflicts) => self.ask_about_conflicts(conflicts, wants, window, cx),
        }
    }

    pub(super) fn say(&mut self, says: SharedString, cx: &mut Context<Self>) {
        if let Some(open) = self.database() {
            open.saving.trouble = Some(says);
        }
        cx.notify();
    }

    /// Shows `row` of `table`.
    fn go_to(&mut self, table: &str, row: RowId, window: &mut Window, cx: &mut Context<Self>) {
        self.show_table(table, window, cx);
        if let Some(rows) = self.database().and_then(|open| open.rows.clone()) {
            rows.update(cx, |rows: &mut Rows, cx| rows.go_to(row, window, cx));
        }
    }

    /// Says which programs have the database locked.
    fn say_who_locks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.say(t!("Nothing was saved. Another program has the database locked."), cx);
        let holders = self.host.holders(&self.path, cx);
        cx.spawn_in(window, async move |this, cx| {
            let names = holders.await;
            if names.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                // Something else may have happened meanwhile.
                if this.database().is_some_and(|open| open.saving.trouble.is_some()) {
                    let names = names.join(", ");
                    this.say(
                        t!(
                            "Nothing was saved. Another program has the database locked. These have it open: {names}",
                            names = names
                        ),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks whether it is to be saved without a copy, for which there is a reason.
    fn ask_without_copy(reason: SharedString, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        dialogs::choose(
            window,
            cx,
            match then {
                Then::Save(_) => t!("Save without a copy?"),
                Then::Run => t!("Run it without a copy?"),
                Then::Job => t!("Go on without a copy?"),
            },
            reason,
            vec![Choice::leave("fg-database-copy-cancel", t!("Cancel"))],
            without_copy(this, then),
            Question::Danger,
        );
    }

    /// Shows what others have written where something was changed here too.
    fn ask_about_conflicts(
        &mut self,
        conflicts: Vec<Conflict>,
        wants: Wants,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.database() else { return };
        let named = conflicts
            .iter()
            .take(MOST_NAMED)
            .map(|conflict| said_of(conflict, open));
        let mut lines: Vec<String> = named.collect();
        if let Some(more) = conflicts.len().checked_sub(MOST_NAMED + 1) {
            lines.push(t!("And {n} more", n = format_count(more + 1)).into());
        }
        let (over, theirs) = (cx.weak_entity(), cx.weak_entity());
        if !wants.is_over_others {
            open.saving.over.clear();
        }
        let told = conflicts.clone();
        let theirs = Choice::new("fg-database-theirs", t!("Keep theirs"), move |window, cx| {
            theirs
                .update(cx, |this, cx| {
                    let Some(open) = this.database() else { return };
                    open.edits.update(cx, |edits, cx| edits.give_way(&told, cx));
                    this.check_again(window, cx);
                })
                .ok();
        });
        let mine = Choice::new("fg-database-mine", t!("Write mine"), move |window, cx| {
            let wants = Wants {
                is_over_others: true,
                ..wants
            };
            over.update(cx, |this, cx| {
                // Only what was told is written over. Whatever else comes meanwhile is asked about again.
                if let Some(open) = this.database() {
                    open.saving.over.extend(conflicts.iter().cloned());
                }
                this.save_as_wanted(wants, window, cx);
            })
            .ok();
        });
        dialogs::choose(
            window,
            cx,
            t!("Another program has changed the same rows"),
            format!("{}\n\n{}", t!("Nothing was saved yet."), lines.join("\n")).into(),
            vec![Choice::leave("fg-database-conflict-cancel", t!("Cancel")), theirs],
            mine,
            Question::Danger,
        );
    }

    /// Forgets all changes, asked first.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let Some(open) = self.database() else { return };
        let count = open.edits.read(cx).changes().count();
        let this = cx.weak_entity();
        dialogs::confirm(
            window,
            cx,
            t!("Discard the changes?"),
            t!(
                "What was changed in {rows} is forgotten, and that can't be undone.",
                rows = plural(count, "row")
            ),
            t!("Discard"),
            Question::Danger,
            move |window, cx| {
                this.update(cx, |this, cx| {
                    let Some(open) = this.database() else { return };
                    // It was to be saved meanwhile, which can't be stopped.
                    if open.edits.read(cx).is_writing() {
                        return;
                    }
                    open.saving.trouble = None;
                    open.edits.update(cx, Edits::clear);
                    // Tables that were kept as they were are read as they are now.
                    this.check_again(window, cx);
                })
                .ok();
            },
        );
    }

    /// Puts back what was in the database before it was written to for the first time, asked first.
    fn go_back(window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        dialogs::confirm(
            window,
            cx,
            t!("Put the database back?"),
            t!(
                "It becomes what it was before this window wrote to it for the first time. What other programs have written since is lost too."
            ),
            t!("Put back"),
            Question::Danger,
            move |window, cx| {
                this.update(cx, |this, cx| this.put_back(window, cx)).ok();
            },
        );
    }

    fn put_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_counting(cx);
        let Some(open) = self.database() else { return };
        if open.runs_sql(cx) || open.jobs.is_working() {
            return;
        }
        let Some(copy) = open.saving.copy.clone() else { return };
        open.edits.update(cx, |edits, cx| edits.set_writing(true, cx));
        let answer = open.session.ask(move |open| open.back_to(&copy)).to_the_end();
        open.saving.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let done = answer.await;
            this.update_in(cx, |this, window, cx| {
                let Some(open) = this.database() else { return };
                open.saving.writing = None;
                open.edits.update(cx, |edits, cx| edits.set_writing(false, cx));
                if std::mem::take(&mut open.saving.closes) && done.is_ok() {
                    window.remove_window();
                    return;
                }
                match done {
                    Ok(()) => window.push_notification(Notification::success(t!("The database was put back")), cx),
                    Err(refused) => this.say(t!("The database wasn't put back: {why}", why = why(&refused)), cx),
                }
                this.check_again(window, cx);
            })
            .ok();
        }));
    }

    /// Whether the window may close now. With changes that aren't saved it asks first.
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.commit(window, cx);
        let Some(open) = self.database() else { return true };
        if open.jobs.ends() {
            return true;
        }
        let edits = open.edits.read(cx);
        if edits.is_writing() {
            open.saving.closes = true;
            return false;
        }
        if edits.changes().is_empty() && !edits.is_waiting() {
            return true;
        }
        let count = edits.changes().count();
        let this = cx.weak_entity();
        let save = Choice::new("fg-database-close-save", t!("Save"), move |window, cx| {
            let wants = Wants {
                closes: true,
                ..Wants::default()
            };
            this.update(cx, |this, cx| this.save_as_wanted(wants, window, cx)).ok();
        });
        if !window.has_active_dialog(cx) {
            dialogs::choose(
                window,
                cx,
                t!("Save the changes?"),
                t!(
                    "What was changed in {rows} isn't saved yet.",
                    rows = plural(count, "row")
                ),
                vec![
                    Choice::leave("fg-database-close-cancel", t!("Cancel")),
                    Choice::new("fg-database-close-anyway", t!("Don't save"), |window, _| {
                        window.remove_window();
                    }),
                ],
                save,
                Question::Plain,
            );
        }
        false
    }

    /// The buttons over the rows.
    pub(super) fn bar(open: &Opened, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let edits = open.edits.read(cx);
        let changes = edits.changes();
        let is_busy = edits.is_writing();
        let can_add = open.rows.as_ref().is_some_and(|rows| rows.read(cx).can_change(cx));
        let quiet = |id: &'static str, sign: IconName, words: SharedString| {
            Button::new(id)
                .ghost()
                .small()
                .icon(sign)
                .accessibility_label(words.clone())
                .tooltip(words)
        };
        let add = Button::new("fg-database-add")
            .ghost()
            .small()
            .icon(IconName::Plus)
            .label(t!("Add row"))
            .disabled(!can_add)
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(rows) = this.database().and_then(|open| open.rows.clone()) {
                    rows.update(cx, |rows, cx| rows.add(window, cx));
                }
            }));
        let this = cx.weak_entity();
        let shown = open.shown.clone();
        let is_working = open.jobs.is_working();
        let export = export_button(
            "fg-database-export",
            is_working || shown.is_none(),
            move |format, window, cx| {
                let shown = shown.clone();
                this.update(cx, |this, cx| {
                    this.ask_for(&Asks::Export(format), shown.as_deref(), window, cx);
                })
                .ok();
            },
        );
        let undo = quiet("fg-database-undo", IconName::Undo2, t!("Undo"))
            .disabled(is_busy || !changes.can_undo())
            .on_click(cx.listener(|this, _, window, cx| this.step(false, window, cx)));
        let redo = quiet("fg-database-redo", IconName::Redo2, t!("Redo"))
            .disabled(is_busy || !changes.can_redo())
            .on_click(cx.listener(|this, _, window, cx| this.step(true, window, cx)));
        let back = open.saving.copy.is_some().then(|| {
            quiet(
                "fg-database-back",
                IconName::RotateCcwClock,
                t!("Put back what was there before the first change"),
            )
            .disabled(is_busy || open.runs_sql(cx) || open.jobs.is_working() || !changes.is_empty())
            .on_click(cx.listener(|_, _, window, cx| Self::go_back(window, cx)))
        });
        let count = changes.count();
        let discard = Button::new("fg-database-discard")
            .ghost()
            .small()
            .label(t!("Discard"))
            .disabled(is_busy || count == 0)
            .on_click(cx.listener(|this, _, window, cx| this.discard(window, cx)));
        let words = if count == 0 {
            t!("Save")
        } else {
            t!("Save ({n})", n = format_count(count))
        };
        let save = Button::new("fg-database-save")
            .primary()
            .small()
            .label(words)
            .loading(is_busy)
            .disabled(is_busy || count == 0)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        row_start()
            .id("fg-database-bar")
            .role(Role::Toolbar)
            .aria_label(t!("Changes"))
            .flex_none()
            .h(px(40.))
            .px(px(8.))
            .gap(px(4.))
            .border_b_1()
            .border_color(p.divider)
            .child(Self::tabs(open, p, cx))
            .children((open.shows == Shows::Data).then_some(add))
            .children((open.shows == Shows::Data).then_some(export))
            .child(div().flex_1())
            .children(back)
            .child(undo)
            .child(redo)
            .child(discard)
            .child(save)
            .into_any_element()
    }
}

/// The button that saves without making a copy first.
fn without_copy(this: WeakEntity<DatabaseWindow>, then: Then) -> Choice {
    Choice::new(
        "fg-database-without-copy",
        match then {
            Then::Save(_) => t!("Save without a copy"),
            Then::Run => t!("Run it without a copy"),
            Then::Job => t!("Go on without a copy"),
        },
        move |window, cx| {
            this.update(cx, |this, cx| {
                if let Some(open) = this.database() {
                    open.saving.is_without_copy = true;
                }
                this.go_on(then, window, cx);
            })
            .ok();
        },
    )
}

/// What others have made of a row, in words.
fn said_of(conflict: &Conflict, open: &Opened) -> String {
    let row = Edits::name_of(&conflict.row);
    let table = conflict.table.clone();
    let text = match &conflict.cell {
        None if conflict.now.is_none() => t!(
            "{table}, row {row}: it was deleted, so what you changed in it can't be saved.",
            table = table,
            row = row
        ),
        None if !conflict.is_deletion => t!(
            "{table}, row {row}: something else in it was changed, or another row has its number now.",
            table = table,
            row = row
        ),
        None => t!(
            "{table}, row {row}: it was changed, and is to be deleted here.",
            table = table,
            row = row
        ),
        Some((column, theirs, mine)) => {
            let of = open.tables.iter().find(|of| of.name == conflict.table);
            let column = of
                .and_then(|of| of.columns.get(*column))
                .map(|column| column.name.clone());
            t!(
                "{table}, row {row}, {column}: theirs is “{theirs}”, yours is “{mine}”.",
                table = table,
                row = row,
                column = column.unwrap_or_default(),
                theirs = short(theirs),
                mine = short(mine)
            )
        }
    };
    text.into()
}

/// `value` as it fits into a line.
fn short(value: &fg_database::Value) -> String {
    if *value == fg_database::Value::Null {
        return "NULL".into();
    }
    let text = text_of(value).replace(['\r', '\n'], " ");
    match text.char_indices().nth(40) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default()),
        None => text,
    }
}

/// Whether the database at `path` is in a folder with a password, which is open now.
pub(super) fn is_in_locked_folder(path: &Path, cx: &App) -> bool {
    locked::open(cx).iter().any(|open| {
        let place = open.place.to_path_buf();
        let mut parts = path.components();
        !place.as_os_str().is_empty()
            && place.components().all(|part| {
                parts
                    .next()
                    .is_some_and(|of| of.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
            })
    })
}

/// How large the database at `path` is, with what is in its log.
fn size_of(path: &Path) -> u64 {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    let of = |path: &Path| std::fs::metadata(path).map_or(0, |data| data.len());
    of(path) + of(Path::new(&log))
}

/// What the copy of the database at `path` is called that is made `now`.
fn name_of_copy(path: &Path, now: SystemTime) -> PathBuf {
    let since = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let mut name = path.file_stem().unwrap_or_default().to_owned();
    name.push(format!(" {}.sqlite", since.as_millis()));
    PathBuf::from(name)
}

/// When the copy called `name` was made, if it is one of those that [`name_of_copy`] names.
fn made_at(name: &OsStr) -> Option<SystemTime> {
    let (_, millis) = name.to_str()?.strip_suffix(".sqlite")?.rsplit_once(' ')?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(millis.parse().ok()?))
}

/// Deletes the copies in `folder` that are older than 7 days. Nothing else in it is touched.
pub fn sweep_copies(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let age = made_at(&entry.file_name()).and_then(|made| now.duration_since(made).ok());
        if age.is_some_and(|age| age > KEPT) {
            // One that is in use goes the next time.
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_copies_are_swept() {
        let folder = std::env::temp_dir().join(format!("gfiles copies {}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let now = SystemTime::now();
        let day = Duration::from_hours(24);
        let name = |days: u32| name_of_copy(Path::new("C:\\x\\my shop.db"), now - day * days);
        let others = ["my shop.sqlite", "my shop 1.txt", "1.sqlite"].map(PathBuf::from);
        for name in others.iter().chain(&[name(0), name(6), name(8), name(400)]) {
            std::fs::write(folder.join(name), "x").expect("a file");
        }
        sweep_copies(&folder, now);
        let there = |name: &Path| folder.join(name).exists();
        assert!(others.iter().all(|name| there(name)));
        assert_eq!(
            [name(0), name(6), name(8), name(400)].map(|name| there(&name)),
            [true, true, false, false]
        );
        std::fs::remove_dir_all(&folder).expect("the folder goes");
    }
}
