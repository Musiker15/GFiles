//! What is done with the database as a whole, one thing at a time: what it is made of is changed, files are read into it and written
//! from it, and it is checked and made smaller. Each can be stopped, and closing the window stops it too.

use super::why;
use super::window::{DatabaseWindow, Opened};
use fg_database::{
    Alter, Asked, Format, Import, Kind, NotAltered, NotExported, NotImported, Open, Rows, Session, Stopper, Table,
};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::{format_count, format_size, plural};
use glint_views::dialogs::{self, Choice, Question};
use std::fs::File;
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    Imported(usize),
    /// How large the file was, and is.
    Compacted(u64, u64),
    /// What is wrong with it, and how many rows point to others that aren't there.
    Checked(Vec<String>, u64),
    Exported(usize),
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
    stopper: Option<Stopper>,
    _task: Task<()>,
}

#[derive(Default)]
pub(super) struct Jobs {
    /// What is wanted, until it is known whether a copy is made first.
    wanted: Option<Wanted>,
    now: Option<Now>,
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
    Ok(match wanted {
        Wanted::Alter { alter, is_sure } => {
            open.alter(alter, copy, *is_sure).map_err(DidNot::Altered)?;
            Did::Altered
        }
        Wanted::Import { text, import } => Did::Imported(open.import(text, import, copy)?),
        Wanted::Compact => {
            let size = || std::fs::metadata(open.path()).map_or(0, |file| file.len());
            let before = size();
            open.compact(copy).map_err(DidNot::Altered)?;
            Did::Compacted(before, size())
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
            Did::Exported(count.map_err(DidNot::Exported)?)
        }
    })
}

/// Has `write` write the file `to`, which is only there, or another one than before, once it is whole.
///
/// # Errors
///
/// Those of `write`, and when the file can't be made.
fn write_whole<R>(
    to: &Path,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<R, NotExported>,
) -> Result<R, NotExported> {
    let mut name = to.as_os_str().to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = PathBuf::from(name);
    let written = || {
        let mut out = BufWriter::new(File::create(&part)?);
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
        let Some(open) = self.database() else { return };
        let edits = open.edits.read(cx);
        let trouble = if open.jobs.is_working() || edits.is_writing() || open.runs_sql(cx) {
            Some(t!("Something else is being done with the database. Try again once that is done."))
        } else if wanted.writes() && !(edits.changes().is_empty() && !edits.is_waiting()) {
            Some(t!("Save or discard your changes first."))
        } else {
            None
        };
        open.saving.trouble = None;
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
        let words = wanted.words();
        let task = cx.spawn_in(window, async move |this, cx| {
            let session = match Session::for_sql(&path).await {
                Ok(session) => session.private(is_private).await,
                refused => refused,
            };
            let done = match session {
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
            match copy {
                // The first one is the one that leads back.
                Some(copy) if done.is_ok() => open.saving.copy = open.saving.copy.take().or(Some(copy)),
                Some(copy) => {
                    std::fs::remove_file(copy).ok();
                }
                None => {}
            }
            self.check_again(window, cx);
        }
        match done {
            Ok(did) => Self::tell(&did, window, cx),
            Err(DidNot::Altered(NotAltered::NoCopy(refused))) => {
                // It is still wanted, if someone does without the copy.
                self.ask_job_without_copy(&refused, window, cx);
                return;
            }
            Err(DidNot::Altered(NotAltered::Differs { count, example })) => {
                Self::ask_whether_sure(wanted, count, &example, window, cx);
            }
            Err(why) => self.say(why_not(why, &wanted), cx),
        }
        if let Some(open) = self.database() {
            open.jobs.wanted = None;
        }
        cx.notify();
    }

    fn tell(did: &Did, window: &mut Window, cx: &mut Context<Self>) {
        let rows = |count: usize| plural(count, "row");
        let says = match did {
            Did::Altered => return,
            Did::Imported(count) => t!("Imported: {rows}", rows = rows(*count)),
            Did::Exported(count) => t!("Exported: {rows}", rows = rows(*count)),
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

    /// Asks before values become others in the new type of their column.
    fn ask_whether_sure(
        wanted: Wanted,
        count: u64,
        (one, two): &(String, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Wanted::Alter { alter, .. } = wanted else { return };
        let this = cx.weak_entity();
        dialogs::choose(
            window,
            cx,
            t!("Change values too?"),
            t!(
                "Values that would be others in the new type: {n}. For example, “{one}” would become “{two}”.",
                n = format_count(usize::try_from(count).unwrap_or(usize::MAX)),
                one = one.clone(),
                two = two.clone()
            ),
            vec![Choice::leave("fg-database-sure-cancel", t!("Cancel"))],
            Choice::new("fg-database-sure", t!("Change them"), move |window, cx| {
                let wanted = Wanted::Alter {
                    alter: alter.clone(),
                    is_sure: true,
                };
                this.update(cx, |this, cx| this.want(wanted, window, cx)).ok();
            }),
            Question::Danger,
        );
    }
}

impl Opened {
    /// What someone does before the window closes, or doesn't: a job is ended.
    pub(super) fn stops_job(&self) -> bool {
        self.jobs.stop();
        self.jobs.is_working()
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
            "Nothing was changed. GFiles can't rebuild {table} without losing something of it. SQL can do that in the tab for it.",
            table = table
        ),
        DidNot::Altered(NotAltered::NoCopy(_) | NotAltered::Differs { .. }) => SharedString::default(),
        DidNot::Row(row, refused) => t!(
            "Nothing was imported. Row {n} doesn't fit: {why}",
            n = format_count(row),
            why = why(&refused)
        ),
        DidNot::Exported(NotExported::File(error)) => {
            t!("The file couldn't be written: {why}", why = error.to_string())
        }
        DidNot::Exported(NotExported::TooWide) => t!("The table has too many columns to be exported."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_there_once_it_is_whole() {
        let folder = crate::tests::properties::Folder::new();
        let to = folder.path().join("rows.csv");
        std::fs::write(&to, "before").expect("written");
        let failed = write_whole(&to, |out| {
            out.write_all(b"half")?;
            Err::<(), _>(NotExported::TooWide)
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&to).expect("the file"), b"before");
        write_whole(&to, |out| Ok(out.write_all(b"after")?)).expect("written");
        assert_eq!(std::fs::read(&to).expect("the file"), b"after");
        assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 1);
    }
}
