//! What is done with the database as a whole, one thing at a time: what it is made of is changed, files are read into it and written
//! from it, and it is checked and made smaller. Each can be stopped, and closing the window stops it too.

use super::forms::{self, Taken};
use super::window::DatabaseWindow;
use super::{transfer, why};
use fg_database::{
    Alter, Asked, Format, Import, Imported, Index, Kind, NotAltered, NotExported, NotImported, Open, Rows, Session,
    Stopper, Table, TableKind, Trigger,
};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::{format_count, format_size, plural};
use glint_views::dialogs::{self, Choice, Question};
use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// Something that is asked for with a button or in a menu. What there is to say of it is asked in a dialog first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Asks {
    NewTable,
    RenameTable,
    DropTable,
    AddColumn,
    /// The column at this place, and whether more than its name can be changed.
    ChangeColumn(usize, bool),
    DropColumn(usize),
    /// The names are those of the indexes that are there.
    NewIndex(Vec<String>),
    DropIndex(Box<Index>),
    DropTrigger(Trigger),
    Import,
    Export(Format),
    Check,
    Compact,
}

/// Something that is to be done.
#[derive(Clone)]
pub(super) enum Wanted {
    Alter {
        alter: Arc<Alter>,
        /// Values that would be others are taken as they are then.
        is_sure: bool,
    },
    Import {
        text: Arc<str>,
        import: Arc<Import>,
        /// As with a change.
        is_sure: bool,
    },
    Compact,
    Check,
    Export {
        what: Exported,
        format: Format,
        to: PathBuf,
    },
}

/// What is written to a file.
#[derive(Clone)]
pub(super) enum Exported {
    Table(Arc<Table>, Asked),
    /// What a statement gave.
    Result(Arc<Rows>),
}

impl Wanted {
    pub(super) fn alter(alter: Alter) -> Self {
        Self::Alter {
            alter: Arc::new(alter),
            is_sure: false,
        }
    }

    /// The same, once someone has said that it may cost what it does.
    fn surely(self) -> Self {
        match self {
            Self::Alter { alter, .. } => Self::Alter { alter, is_sure: true },
            Self::Import { text, import, .. } => Self::Import {
                text,
                import,
                is_sure: true,
            },
            other => other,
        }
    }

    /// Whether it writes to the database.
    const fn writes(&self) -> bool {
        matches!(self, Self::Alter { .. } | Self::Import { .. } | Self::Compact)
    }

    /// What is said while it is done.
    fn words(&self) -> SharedString {
        match self {
            Self::Alter { .. } => t!("Changing the table…"),
            Self::Import { .. } => t!("Importing…"),
            Self::Compact => t!("Making the database smaller…"),
            Self::Check => t!("Checking the database…"),
            Self::Export { .. } => t!("Exporting…"),
        }
    }
}

/// What came of it.
enum Did {
    Altered,
    Imported(Imported),
    /// How large the file was, and is.
    Compacted(u64, u64),
    /// What is wrong with it, and how many rows point to others that aren't there.
    Checked(Vec<String>, u64),
    /// How many rows there are in the file, and whether there were more.
    Exported(usize, bool),
}

enum DidNot {
    Altered(NotAltered),
    /// This row couldn't be added.
    Row(usize, fg_database::Refused),
    Exported(NotExported),
}

impl From<fg_database::Refused> for DidNot {
    fn from(refused: fg_database::Refused) -> Self {
        Self::Altered(NotAltered::Refused(refused))
    }
}

impl From<NotImported> for DidNot {
    fn from(why: NotImported) -> Self {
        match why {
            NotImported::NotAltered(why) => Self::Altered(why),
            NotImported::Row(row, refused) => Self::Row(row, refused),
        }
    }
}

/// What is being done.
struct Now {
    words: SharedString,
    writes: bool,
    stopper: Option<Stopper>,
    _task: Task<()>,
}

#[derive(Default)]
pub(super) struct Jobs {
    /// What is wanted, until it is known whether a copy is made first.
    wanted: Option<Wanted>,
    now: Option<Now>,
    /// Why the last one wasn't done.
    pub(super) trouble: Option<SharedString>,
}

impl Jobs {
    pub(super) const fn is_working(&self) -> bool {
        self.now.is_some()
    }

    /// Ends what is being done. Nothing is changed then.
    pub(super) fn stop(&self) {
        if let Some(Now {
            stopper: Some(stopper), ..
        }) = &self.now
        {
            stopper.stop();
        }
    }

    /// The line that says what is being done, with a button that ends it.
    pub(super) fn line(&self, cx: &Context<DatabaseWindow>) -> Option<AnyElement> {
        let now = self.now.as_ref()?;
        let line = row_start()
            .id("fg-database-job")
            .role(Role::Status)
            .aria_label(now.words.clone())
            .test_support()
            .flex_none()
            .px(px(12.))
            .py(px(4.))
            .gap(px(8.))
            .text_size(theme::size::SM)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(now.words.clone())
            .child(
                Button::new("fg-database-job-stop")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Square)
                    .label(t!("Stop"))
                    .disabled(now.stopper.is_none())
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some(open) = this.database() {
                            open.jobs.stop();
                        }
                    })),
            );
        Some(line.into_any_element())
    }
}

/// Does what is `wanted`, after the database was copied to `copy` if it is written to.
///
/// # Errors
///
/// Why it wasn't done.
fn work(open: &Open, wanted: &Wanted, copy: Option<&Path>) -> Result<Did, DidNot> {
    if let Some(folder) = copy.and_then(Path::parent) {
        // Where that fails, the copy does too, and says why.
        std::fs::create_dir_all(folder).ok();
    }
    let done = did(open, wanted, copy);
    if let (Err(why), Some(copy)) = (&done, copy)
        && !matches!(why, DidNot::Altered(NotAltered::NoCopy(_)))
    {
        // The window, which could do this too, may be gone by now.
        std::fs::remove_file(copy).ok();
    }
    done
}

/// # Errors
///
/// As [`work`].
fn did(open: &Open, wanted: &Wanted, copy: Option<&Path>) -> Result<Did, DidNot> {
    Ok(match wanted {
        Wanted::Alter { alter, is_sure } => {
            open.alter(alter, copy, *is_sure).map_err(DidNot::Altered)?;
            Did::Altered
        }
        Wanted::Import { text, import, is_sure } => Did::Imported(open.import(text, import, copy, *is_sure)?),
        Wanted::Compact => {
            let (before, after) = open.compact(copy).map_err(DidNot::Altered)?;
            Did::Compacted(before, after)
        }
        Wanted::Check => {
            let (says, count) = open.check()?;
            Did::Checked(says, count)
        }
        Wanted::Export { what, format, to } => {
            let count = write_whole(to, |out| match what {
                Exported::Table(table, asked) => open.export(table, asked, *format, out),
                Exported::Result(rows) => {
                    let name = to.file_stem().and_then(|name| name.to_str()).unwrap_or("result");
                    Ok(rows.export(name, *format, out)?)
                }
            });
            let is_cut = matches!(what, Exported::Result(rows) if rows.is_cut);
            Did::Exported(count.map_err(DidNot::Exported)?, is_cut)
        }
    })
}

/// A new file beside `to`, which nothing else writes to.
///
/// # Errors
///
/// When it can't be made.
fn part_of(to: &Path) -> io::Result<(File, PathBuf)> {
    for n in 0_u32.. {
        let mut name = to.as_os_str().to_owned();
        name.push(format!(".{}-{n}.part", std::process::id()));
        match File::create_new(&name) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            made => return Ok((made?, name.into())),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Has `write` write the file `to`, which is only there, or another one than before, once it is whole.
///
/// # Errors
///
/// Those of `write`, and when the file can't be made.
pub(crate) fn write_whole<R>(
    to: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<R, NotExported>,
) -> Result<R, NotExported> {
    let (file, part) = part_of(to)?;
    let written = || {
        let mut out = BufWriter::new(file);
        let done = write(&mut out)?;
        out.into_inner().map_err(io::IntoInnerError::into_error)?.flush()?;
        std::fs::rename(&part, to)?;
        Ok(done)
    };
    let written = written();
    if written.is_err() {
        std::fs::remove_file(&part).ok();
    }
    written
}

impl DatabaseWindow {
    /// Does what is `wanted`, if nothing else is being done and nothing is unsaved that it would get in the way of.
    pub(super) fn want(&mut self, wanted: Wanted, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let path = self.path.clone();
        let Some(open) = self.database() else { return };
        let edits = open.edits.read(cx);
        let trouble = if open.jobs.is_working() || edits.is_writing() || open.runs_sql(cx) {
            Some(t!(
                "Something else is being done with the database. Try again once that is done."
            ))
        } else if wanted.writes() && (!edits.changes().is_empty() || edits.is_waiting()) {
            Some(t!("Save or discard your changes first."))
        } else if let Wanted::Export { to, .. } = &wanted
            && is_the_same(to, &path)
        {
            Some(t!("The rows can't be written over the database they are from."))
        } else {
            None
        };
        open.saving.trouble = None;
        open.jobs.trouble = None;
        if let Some(trouble) = trouble {
            self.say(trouble, cx);
            return;
        }
        open.jobs.wanted = Some(wanted);
        self.do_wanted(window, cx);
    }

    /// Goes on with what is wanted once it is known whether a copy is made.
    pub(super) fn do_wanted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.database() else { return };
        let Some(wanted) = open.jobs.wanted.clone() else { return };
        if open.jobs.is_working() {
            return;
        }
        let copy = if wanted.writes() {
            let Some(copy) = self.copy_of_job(window, cx) else {
                return;
            };
            self.stop_counting(cx);
            copy
        } else {
            None
        };
        let (path, is_private) = (self.path.clone(), self.is_private);
        let Some(open) = self.database() else { return };
        if wanted.writes() {
            open.edits.update(cx, |edits, cx| edits.set_writing(true, cx));
        }
        let (words, writes) = (wanted.words(), wanted.writes());
        let task = cx.spawn_in(window, async move |this, cx| {
            let done = match Session::for_sql(&path, is_private).await {
                Ok(session) => {
                    let (job, to) = (wanted.clone(), copy.clone());
                    let answer = session.ask(move |open| Ok(work(open, &job, to.as_deref())));
                    let stopper = answer.stopper();
                    this.update(cx, |this, cx| {
                        if let Some(now) = this.database().and_then(|open| open.jobs.now.as_mut()) {
                            now.stopper = Some(stopper);
                        }
                        cx.notify();
                    })
                    .ok();
                    answer.await.map_err(DidNot::from).and_then(|done| done)
                }
                Err(refused) => Err(refused.into()),
            };
            this.update_in(cx, |this, window, cx| this.job_done(wanted, done, copy, window, cx))
                .ok();
        });
        open.jobs.now = Some(Now {
            words,
            writes,
            stopper: None,
            _task: task,
        });
        cx.notify();
    }

    fn job_done(
        &mut self,
        wanted: Wanted,
        done: Result<Did, DidNot>,
        copy: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.database() else { return };
        open.jobs.now = None;
        if wanted.writes() {
            open.edits.update(cx, |edits, cx| edits.set_writing(false, cx));
            if done.is_ok() {
                // The first one is the one that leads back.
                open.saving.copy = open.saving.copy.take().or(copy);
                open.next = new_name(&wanted);
            }
            self.check_again(window, cx);
        }
        match done {
            Ok(did) => self.tell(&did, window, cx),
            Err(DidNot::Altered(NotAltered::NoCopy(refused))) => {
                // It is still wanted, if someone does without the copy.
                Self::ask_job_without_copy(&refused, window, cx);
                return;
            }
            Err(DidNot::Altered(NotAltered::Differs { count, example })) => {
                Self::ask_whether_sure(wanted, count, &example, window, cx);
            }
            Err(DidNot::Altered(NotAltered::Reaches(tables))) => Self::ask_for_the_others(wanted, &tables, window, cx),
            Err(why) => {
                if let Some(open) = self.database() {
                    open.jobs.trouble = Some(why_not(why, &wanted));
                }
            }
        }
        if let Some(open) = self.database() {
            open.jobs.wanted = None;
        }
        cx.notify();
    }

    fn tell(&mut self, did: &Did, window: &mut Window, cx: &mut Context<Self>) {
        let is_unsaved = self
            .database()
            .is_some_and(|open| !open.edits.read(cx).changes().is_empty());
        let rows = |count: usize| plural(count, "row");
        let says = match did {
            Did::Altered => return,
            Did::Imported(Imported { read, added }) if added < read => t!(
                "Imported: {rows}. Left out by a rule of the table: {n}",
                rows = rows(*added),
                n = format_count(read - added)
            ),
            Did::Imported(Imported { added, .. }) => t!("Imported: {rows}", rows = rows(*added)),
            Did::Exported(count, true) => {
                // This stays until it was read.
                let says = t!(
                    "Exported: {rows}. The statement gave more, which GFiles doesn't keep, so they aren't in the file.",
                    rows = rows(*count)
                );
                self.say(says, cx);
                return;
            }
            Did::Exported(count, _) if is_unsaved => t!(
                "Exported: {rows}. What you haven't saved isn't in the file.",
                rows = rows(*count)
            ),
            Did::Exported(count, _) => t!("Exported: {rows}", rows = rows(*count)),
            Did::Compacted(before, after) if after < before => t!(
                "The database is {after} now. It was {before}.",
                after = format_size(*after),
                before = format_size(*before)
            ),
            Did::Compacted(..) => t!("The database can't be made smaller."),
            Did::Checked(says, 0) if says.is_empty() => t!("Nothing is wrong with the database."),
            Did::Checked(says, broken) => {
                let mut lines: Vec<String> = says.clone();
                if *broken > 0 {
                    let count = usize::try_from(*broken).unwrap_or(usize::MAX);
                    lines.push(
                        t!(
                            "Rows that point to others that aren't there: {n}",
                            n = format_count(count)
                        )
                        .into(),
                    );
                }
                dialogs::choose(
                    window,
                    cx,
                    t!("Something is wrong with the database"),
                    lines.join("\n").into(),
                    Vec::new(),
                    Choice::leave("fg-database-checked", t!("Close")),
                    Question::Plain,
                );
                return;
            }
        };
        window.push_notification(Notification::success(says), cx);
    }

    /// Asks before a table is deleted that rows of other `tables` go with.
    fn ask_for_the_others(wanted: Wanted, tables: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let Wanted::Alter { alter, .. } = &wanted else { return };
        let Alter::DropTable(table) = &**alter else { return };
        let (this, name) = (cx.weak_entity(), table.name.clone());
        dialogs::choose(
            window,
            cx,
            t!("Delete {name}?", name = name),
            t!(
                "Rows of other tables point to it, and are deleted or changed with it: {tables}. If these tables have triggers, they run too.",
                tables = tables.join(", ")
            ),
            vec![Choice::leave("fg-database-sure-cancel", t!("Cancel"))],
            Choice::new("fg-database-sure", t!("Delete"), move |window, cx| {
                let wanted = wanted.clone().surely();
                this.update(cx, |this, cx| this.want(wanted, window, cx)).ok();
            }),
            Question::Danger,
        );
    }

    /// Asks before values become others in the type of their column.
    fn ask_whether_sure(
        wanted: Wanted,
        count: u64,
        (one, two): &(String, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        dialogs::choose(
            window,
            cx,
            t!("Change values too?"),
            t!(
                "Values that would be others in the type of their column: {n}. For example, “{one}” would become “{two}”.",
                n = format_count(usize::try_from(count).unwrap_or(usize::MAX)),
                one = one.clone(),
                two = two.clone()
            ),
            vec![Choice::leave("fg-database-sure-cancel", t!("Cancel"))],
            Choice::new("fg-database-sure", t!("Change them"), move |window, cx| {
                let wanted = wanted.clone().surely();
                this.update(cx, |this, cx| this.want(wanted, window, cx)).ok();
            }),
            Question::Danger,
        );
    }
}

impl DatabaseWindow {
    /// Asks what there is to say of what `asks` for, of the table called `name`, and has it done.
    pub(super) fn ask_for(&mut self, asks: &Asks, name: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let Some(open) = self.database() else { return };
        let tables = open.tables.clone();
        let table = tables.iter().find(|table| Some(table.name.as_str()) == name).cloned();
        let all = || tables.iter().map(|table| table.name.as_str());
        let on_done: forms::OnDone = {
            let this = this.clone();
            Rc::new(move |alter, window, cx| {
                this.update(cx, |this, cx| this.want(Wanted::alter(alter), window, cx))
                    .ok();
            })
        };
        match (asks, table) {
            (Asks::NewTable, _) => forms::table(Taken::new(all()), on_done, window, cx),
            (Asks::Check, _) => self.want(Wanted::Check, window, cx),
            (Asks::Compact, _) => self.want(Wanted::Compact, window, cx),
            (Asks::Import, _) => self.import(name.map(Into::into), window, cx),
            (Asks::Export(format), Some(table)) => {
                let rows = open.rows.as_ref().filter(|_| open.shown.as_ref() == Some(&table.name));
                // Of the table that is shown it is the rows that are shown.
                let asked = rows.map_or_else(Asked::default, |rows| rows.read(cx).asked().clone());
                let name = table.name.clone();
                self.export(Exported::Table(table, asked), &name, *format, window, cx);
            }
            (Asks::RenameTable, Some(table)) => {
                let others = all().filter(|name| *name != table.name);
                let taken = Taken::new(others);
                forms::rename(table, taken, on_done, window, cx);
            }
            (Asks::DropTable, Some(table)) => {
                let alter = Alter::DropTable(Box::new((*table).clone()));
                Self::ask_to_delete(&table.name, alter, on_done, window, cx);
            }
            (Asks::AddColumn, Some(table)) => forms::column(table, None, on_done, window, cx),
            (Asks::ChangeColumn(at, is_whole), Some(table)) => {
                forms::column(table, Some((*at, *is_whole)), on_done, window, cx);
            }
            (Asks::DropColumn(at), Some(table)) => {
                let Some(column) = table.columns.get(*at).map(|column| column.name.clone()) else {
                    return;
                };
                let alter = Alter::DropColumn {
                    table: Box::new((*table).clone()),
                    column: column.clone(),
                };
                Self::ask_to_delete(&column, alter, on_done, window, cx);
            }
            (Asks::NewIndex(names), Some(table)) => {
                let taken = Taken::new(all().chain(names.iter().map(String::as_str)));
                forms::index(table, taken, on_done, window, cx);
            }
            (Asks::DropIndex(index), _) => {
                Self::ask_to_delete(&index.name, Alter::DropIndex(index.clone()), on_done, window, cx);
            }
            (Asks::DropTrigger(trigger), _) => {
                Self::ask_to_delete(&trigger.name, Alter::DropTrigger(trigger.clone()), on_done, window, cx);
            }
            (_, None) => {}
        }
    }

    fn ask_to_delete(name: &str, alter: Alter, on_done: forms::OnDone, window: &mut Window, cx: &mut Context<Self>) {
        let name = SharedString::from(name.to_owned());
        let says = match &alter {
            Alter::DropTable(table) if table.kind == TableKind::View => {
                t!("The view is deleted. The tables it shows stay as they are.")
            }
            Alter::DropTable(_) => t!("The table is deleted with all its rows, indexes and triggers."),
            Alter::DropColumn { .. } => t!("The column is deleted with everything in it."),
            Alter::DropTrigger(_) => t!("The trigger is deleted. The rows stay as they are."),
            _ => t!("The index is deleted. The rows stay as they are."),
        };
        let alter = RefCell::new(Some(alter));
        dialogs::confirm(
            window,
            cx,
            t!("Delete {name}?", name = name),
            says,
            t!("Delete"),
            Question::Danger,
            move |window, cx| {
                if let Some(alter) = alter.take() {
                    on_done(alter, window, cx);
                }
            },
        );
    }

    /// Has a file chosen, and asks how its rows are read into the table called `table` or another one.
    fn import(&mut self, table: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.host.open_rows(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = picked.await else { return };
            this.update_in(cx, |this, window, cx| {
                let this_one = cx.weak_entity();
                let Some(open) = this.database() else { return };
                let on_done: transfer::OnDone = Rc::new(move |text, import, window, cx| {
                    let wanted = Wanted::Import {
                        text,
                        import: Arc::new(import),
                        is_sure: false,
                    };
                    this_one.update(cx, |this, cx| this.want(wanted, window, cx)).ok();
                });
                transfer::import(path, &open.tables, table.as_deref(), on_done, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Has someone say where the rows are written to, and writes them.
    pub(super) fn export(
        &mut self,
        what: Exported,
        name: &str,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A table can be called what no file can.
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_control() || "\\/:*?\"<>|".contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let asking = self.host.save_as(&format!("{name}.{}", format.extension()), window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(to) = asking.await else { return };
            this.update_in(cx, |this, window, cx| {
                this.want(Wanted::Export { what, format, to }, window, cx);
            })
            .ok();
        })
        .detach();
    }
}

impl Jobs {
    /// Ends what writes to the database before the window closes, and says whether there is such a thing.
    pub(super) fn ends(&self) -> bool {
        let writes = self.now.as_ref().is_some_and(|now| now.writes);
        if writes {
            self.stop();
        }
        writes
    }
}

/// Whether `to` is the file at `path`, however either is written.
fn is_the_same(to: &Path, path: &Path) -> bool {
    match (std::fs::canonicalize(to), std::fs::canonicalize(path)) {
        (Ok(to), Ok(path)) => to == path,
        _ => false,
    }
}

/// The table that there is now under a name it didn't have.
fn new_name(done: &Wanted) -> Option<String> {
    match done {
        Wanted::Alter { alter, .. } => match &**alter {
            Alter::NewTable { name, .. } => Some(name.clone()),
            Alter::RenameTable { to, .. } => Some(to.clone()),
            _ => None,
        },
        Wanted::Import { import, .. } => Some(
            import
                .table
                .as_ref()
                .map_or_else(|| import.name.clone(), |table| table.name.clone()),
        ),
        _ => None,
    }
}

fn why_not(did_not: DidNot, wanted: &Wanted) -> SharedString {
    let is_export = matches!(wanted, Wanted::Export { .. } | Wanted::Check);
    match did_not {
        DidNot::Altered(NotAltered::Refused(refused)) | DidNot::Exported(NotExported::Refused(refused)) => {
            if refused.kind == Kind::Stopped {
                if is_export {
                    t!("It was stopped.")
                } else {
                    t!("It was stopped. Nothing was changed.")
                }
            } else if is_export {
                why(&refused)
            } else {
                t!("Nothing was changed: {why}", why = why(&refused))
            }
        }
        DidNot::Altered(NotAltered::Structure(table)) => t!(
            "Nothing was changed. {table} is built in another way now, since another program has changed it.",
            table = table
        ),
        DidNot::Altered(NotAltered::Unknown(table)) => t!(
            "Nothing was changed. GFiles can't rebuild {table} without losing something of it. You can still do it with SQL of your own.",
            table = table
        ),
        DidNot::Altered(NotAltered::NoCopy(_) | NotAltered::Differs { .. } | NotAltered::Reaches(_)) => {
            SharedString::default()
        }
        DidNot::Row(row, refused) => t!(
            "Nothing was imported. Row {n} doesn't fit: {why}",
            n = format_count(row),
            why = why(&refused)
        ),
        DidNot::Exported(NotExported::File(error)) => {
            t!("The file couldn't be written: {why}", why = error.to_string())
        }
        DidNot::Exported(NotExported::Structure(table)) => t!(
            "Nothing was exported. {table} is built in another way now, since another program has changed it.",
            table = table
        ),
        DidNot::Exported(NotExported::TooWide) => t!("The table has too many columns to be exported."),
    }
}
