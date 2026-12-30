//! Workbooks as tables.
//!
//! glint-core reads one sheet at a time, its first 1,000 rows and 200 columns (an .xlsx or .xlsb sheet is streamed, so
//! a big one isn't read whole). Picking another sheet reads it while the one before stays on screen, and starts the
//! filter and the sort over. When it can't be read, the others are still there to pick. A workbook that was written
//! since has its sheet read again, which then stays filtered and sorted as it was. The sheet can be saved as a CSV file
//! (`save.rs`), for which glint-core reads all of it.
//!
//! The tables of a database are shown the same way, each with how many rows it has. They aren't saved.

mod save;

use super::find::Searched;
use super::foot::{foot, word};
use super::on_core::{self, TaskError};
use super::previewer::{Copyable, Previewer};
use super::probe::NoText;
use super::sources::{ArchiveError, sources};
use super::states::{Waiting, copied_first, middle};
use super::table::{Table, bar, bar_end};
use super::trouble::{Told, Trouble, cant_show};
use crate::components::menus::on_disk;
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::doctext::{self, WorkerError};
use glint_core::sheet::{self, SheetPreview as Sheet};
use glint_model::entries::FileEntry;
use glint_model::format::format_count;
use gpui_kit::Task;
use std::cell::RefCell;
use std::future::Future;
use std::mem::take;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

/// What is done with a workbook is done on glint-core's threads.
type Answer<T> = Pin<Box<dyn Future<Output = Result<T, sheet::Error>> + Send>>;

/// What is done with the workbook at a path.
#[derive(Clone)]
struct Workbooks {
    /// Reads a sheet: the one at this place among those that aren't hidden, or else the first.
    read: Rc<dyn Fn(PathBuf, Option<usize>) -> Answer<Sheet>>,
    /// Saves the sheet of this name, whole, as the CSV file at the other path. None for a database.
    save: Option<Rc<Save>>,
}

type Save = dyn Fn(PathBuf, String, PathBuf) -> Answer<()>;

/// The databases of this PC, read by a process of their own until nobody waits for one any more.
fn databases() -> Workbooks {
    let waiting = RefCell::new(Arc::new(()));
    Workbooks {
        read: Rc::new(move |path, table| {
            // It goes with the next read, or the preview.
            let now = Arc::new(());
            let waited_for = Arc::downgrade(&now);
            waiting.replace(now);
            let goes_on = move || waited_for.strong_count() > 0;
            Box::pin(async move { Ok(doctext::read_database(path, table, goes_on).await?) })
        }),
        save: None,
    }
}

/// Opens the database at a path, asked for in this window.
type OpensDatabase = Rc<dyn Fn(PathBuf, &mut Window, &mut App)>;

/// What the app has databases opened with, and what that is called.
struct AppDatabases {
    words: fn() -> SharedString,
    open: OpensDatabase,
}

impl Global for AppDatabases {}

/// Gives the previews of databases on this PC's drives a button called `words`, which calls `open`.
pub fn use_databases(cx: &mut App, words: fn() -> SharedString, open: OpensDatabase) {
    cx.set_global(AppDatabases { words, open });
}

/// Why a sheet couldn't be read, or saved.
#[derive(Debug, thiserror::Error)]
enum SheetError {
    /// Its workbook couldn't be copied out of the archive it is in.
    #[error(transparent)]
    Copy(#[from] ArchiveError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] sheet::Error),
}

impl From<&SheetError> for Trouble {
    fn from(error: &SheetError) -> Self {
        match error {
            SheetError::Copy(error) => error.into(),
            SheetError::Task(error) => error.into(),
            SheetError::Read(sheet::Error::Io(error)) => error.into(),
            SheetError::Read(sheet::Error::Task(error)) => error.into(),
            SheetError::Read(sheet::Error::Database(WorkerError::Unread(why))) => {
                Self::new(t!("SQLite can't read this database."))
                    .passing()
                    .with_raw(why)
            }
            SheetError::Read(sheet::Error::Database(error)) => error.into(),
            SheetError::Read(error) if error.wants_password() => Self::new(t!("This file is password-protected.")),
            SheetError::Read(error) => match error.of_reader() {
                Some(words) => Self::new(t!("This workbook is damaged, or isn't a workbook inside.")).with_raw(&words),
                None => Self::new(error.to_string()),
            },
        }
    }
}

/// What came of reading the sheet.
enum Load {
    Waiting(Entity<Waiting>),
    /// There is nothing in it.
    Empty,
    /// It couldn't be read, and why.
    Failed(Trouble),
    /// Its table is there to see.
    Ready,
}

/// A workbook's sheets by name.
#[derive(Debug, PartialEq, Eq)]
struct Sheets {
    names: Vec<String>,
    /// How many rows each has, for the tables of a database. None for one that would take too long to count.
    counts: Vec<Option<u64>>,
    /// The one that is shown, or that couldn't be read.
    at: usize,
    /// A program has the database open.
    is_used: bool,
}

/// A sheet of a workbook as a table, and the others to pick from.
pub struct SheetPreview {
    entry: FileEntry,
    workbooks: Workbooks,
    load: Load,
    table: Entity<Table>,
    /// What there is to pick from, once one of them was read.
    sheets: Option<Sheets>,
    reading: Option<Task<()>>,
    /// The workbook was written since that read began.
    again: bool,
}

impl SheetPreview {
    /// The workbook `entry`, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let workbooks = Workbooks {
            read: Rc::new(|path, sheet| Box::pin(sheet::inspect_sheet(path, sheet))),
            save: Some(Rc::new(|path, sheet, to| Box::pin(sheet::save_as_csv(path, sheet, to)))),
        };
        Self::with_workbooks(entry, workbooks, window, cx)
    }

    /// The database `entry`, with its tables in the place of the sheets.
    pub(super) fn of_database(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_workbooks(entry, databases(), window, cx)
    }

    fn is_database(&self) -> bool {
        self.workbooks.save.is_none()
    }

    /// [`SheetPreview::new`] reading through `workbooks` (tests pass fakes).
    fn with_workbooks(entry: &FileEntry, workbooks: Workbooks, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            entry: entry.clone(),
            workbooks,
            load: Self::waiting(entry, cx),
            table: cx.new(|cx| Table::new(entry.name.clone().into(), window, cx)),
            sheets: None,
            reading: None,
            again: false,
        };
        this.read(None, window, cx);
        this
    }

    /// What shows until a sheet was read for the first time.
    fn waiting(entry: &FileEntry, cx: &mut Context<Self>) -> Load {
        let what = copied_first(entry).unwrap_or_else(|| t!("Reading the table…"));
        Load::Waiting(cx.new(|cx| Waiting::new(entry, Some(what), cx)))
    }

    /// Reads the sheet at `index`, or the first one, instead of what is being read. What is on screen stays until then.
    fn read(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.again = false;
        let (file, read) = (sources(cx).file_of(&self.entry), self.workbooks.read.clone());
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = match file.await {
                Ok(file) => on_core::try_run(read(file, index)).await,
                Err(error) => Err(SheetError::Copy(error)),
            };
            this.update_in(cx, |this, window, cx| this.has_read(index, read, window, cx))
                .ok();
        }));
    }

    /// The sheet asked for at `index` was read, or couldn't be.
    fn has_read(
        &mut self,
        index: Option<usize>,
        read: Result<Sheet, SheetError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reading = None;
        self.load = match read {
            Ok(sheet) => self.show(sheet, window, cx),
            Err(error) => {
                if let (Some(sheets), Some(index)) = (&mut self.sheets, index) {
                    sheets.at = index;
                }
                Load::Failed(Trouble::from(&error))
            }
        };
        if take(&mut self.again) {
            self.read_anew(window, cx);
        }
        cx.notify();
    }

    /// Shows `sheet` in the place of the one before. If that had its name, it is the same one, written since.
    fn show(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) -> Load {
        let Sheet {
            table,
            sheets: names,
            sheet: at,
            counts,
            is_used,
            failed,
        } = sheet;
        let sheets = Sheets {
            names,
            counts,
            at,
            is_used,
        };
        let is_empty = table.columns.is_empty();
        let is_another = self.sheets.as_ref().and_then(Sheets::name) != sheets.name();
        self.sheets = Some(sheets);
        self.table.update(cx, |shown, cx| {
            if is_another || is_empty {
                shown.start_over(window, cx);
            }
            if !is_empty {
                shown.show(table, window, cx);
            }
        });
        if let Some(why) = failed {
            Load::Failed(
                Trouble::new(t!("SQLite can't read this table."))
                    .passing()
                    .with_raw(&why),
            )
        } else if is_empty {
            Load::Empty
        } else {
            Load::Ready
        }
    }

    /// Reads the sheet again that is shown, or that couldn't be read.
    fn read_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(self.sheets.as_ref().map(|sheets| sheets.at), window, cx);
    }

    /// Reads the sheet anew, after it couldn't be.
    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load = Self::waiting(&self.entry, cx);
        self.read_anew(window, cx);
        cx.notify();
    }

    /// The sheet's tab was pressed.
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = self.sheets.as_ref().is_some_and(|sheets| sheets.at == index);
        if !is_shown || matches!(self.load, Load::Failed(_)) {
            self.read(Some(index), window, cx);
        }
    }

    /// The table, when there is one to see.
    fn table(&self) -> Option<&Entity<Table>> {
        matches!(self.load, Load::Ready).then_some(&self.table)
    }

    /// The sheets as tabs, when there is more than one.
    fn picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = theme::tokens(cx);
        // A database's only table has a name to be seen too.
        let least = if self.is_database() { 1 } else { 2 };
        let Sheets { names, counts, at, .. } = self.sheets.as_ref().filter(|sheets| sheets.names.len() >= least)?;
        let tabs = names.iter().enumerate().map(|(i, name)| {
            let count = counts
                .get(i)
                .copied()
                .flatten()
                .map(|rows| format_count(usize::try_from(rows).unwrap_or(usize::MAX)));
            let active = i == *at;
            let fill = match (active, t.dark) {
                (true, true) => t.foreground.opacity(0.12),
                (true, false) => t.background,
                (false, _) => t.background.opacity(0.),
            };
            let look = ButtonCustomVariant::new(cx)
                .color(fill)
                .foreground(if active { t.primary } else { t.muted_foreground })
                .hover(t.accent)
                .active(t.accent);
            Button::new(("sheet-tab", i))
                .role(Role::Tab)
                .aria_selected(active)
                .custom(look)
                .compact()
                .flex_none()
                .h(px(24.))
                .px(space(2.))
                .text_size(theme::size::XXS)
                .when(active, |tab| tab.font_weight(FontWeight::MEDIUM))
                .label(match &count {
                    Some(count) => format!("{} ({count})", isolate(name.clone())).into(),
                    None => isolate(name.clone()),
                })
                .selected(active)
                .accessibility_label(match &count {
                    Some(count) => label_and_value(name, count),
                    None => SharedString::from(name.clone()),
                })
                .on_click(cx.listener(move |this, _, window, cx| this.pick(i, window, cx)))
        });
        Some(
            row_start()
                .id("sheet-tabs")
                .role(Role::TabList)
                .aria_label(if self.is_database() { t!("Tables") } else { t!("Sheets") })
                .test_support()
                .min_w_0()
                .max_w_full()
                .gap(space(0.5))
                .overflow_x_scroll()
                .children(tabs),
        )
    }

    /// The button that opens a database in a window of the app, if the app has one.
    fn opener(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let app = cx.try_global::<AppDatabases>()?;
        if !self.is_database() || !on_disk(&self.entry) {
            return None;
        }
        let (words, open, path) = ((app.words)(), app.open.clone(), self.entry.path.clone());
        Some(
            Button::new("database-open")
                .ghost()
                .small()
                .icon(IconName::Pencil)
                .accessibility_label(words.clone())
                .tooltip(words)
                .on_click(move |_, window, cx| open(path.clone(), window, cx)),
        )
    }

    /// The bar: what the table is, the sheets, and the box that filters the rows. None while there is nothing of that.
    fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let picker = self.picker(cx);
        let table = self.table().map(|table| table.read(cx));
        let opener = self.opener(cx);
        if table.is_none() && picker.is_none() && opener.is_none() {
            return None;
        }
        Some(
            bar(theme::tokens(cx))
                .children(table.and_then(|table| table.facts(cx)))
                .children(picker)
                .children(table.map(|table| bar_end().child(table.filter_box(cx))))
                .children(opener),
        )
    }
}

impl Sheets {
    /// The name of the one that is shown.
    fn name(&self) -> Option<&str> {
        self.names.get(self.at).map(String::as_str)
    }
}

/// `empty`, that there is nothing, in the middle of the pane.
fn nothing_there(empty: SharedString, cx: &App) -> impl IntoElement + use<> {
    middle("preview-empty", Role::Status, empty.clone(), cx).child(empty)
}

impl EventEmitter<NoText> for SheetPreview {}

impl Previewer for SheetPreview {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Waiting(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.table()
            .is_some_and(|table| table.update(cx, |table, cx| table.page(page, cx)))
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        self.table()?.read(cx).copyable(window, cx)
    }

    fn copy_unread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| table.copy_unread(window, cx));
        }
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| table.select_all(window, cx));
        }
    }

    fn saves_csv(&self, _: &App) -> bool {
        self.table().is_some() && !self.is_database()
    }

    fn save_csv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It is saved whatever is previewed meanwhile.
        self.save_sheet(window, cx).detach();
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        self.table()?.read(cx).searched(cx)
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.entry = entry.clone();
        // What is being read is wanted still, such as another sheet.
        if self.reading.is_some() {
            self.again = true;
        } else {
            self.read_anew(window, cx);
        }
        true
    }
}

impl Render for SheetPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.load {
            Load::Waiting(waiting) => waiting.clone().into_any_element(),
            Load::Empty if self.is_database() => nothing_there(t!("There is no table in it."), cx).into_any_element(),
            Load::Empty => nothing_there(t!("This sheet is empty."), cx).into_any_element(),
            Load::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.try_again(window, cx)));
                cant_show(&self.entry, told, cx).into_any_element()
            }
            Load::Ready => self.table.clone().into_any_element(),
        };
        let part = self.table().and_then(|table| table.read(cx).how_much(cx));
        let part = part.map(IntoElement::into_any_element);
        let is_used = self.sheets.as_ref().is_some_and(|sheets| sheets.is_used);
        let used = is_used.then(|| {
            let says = t!("A program has this database open: its latest changes may be missing here.");
            word("database-used", Role::Label, says.clone(), says).into_any_element()
        });
        let foots: Vec<_> = part.into_iter().chain(used).collect();
        col()
            .id("sheet-preview")
            .role(Role::Group)
            .aria_label(t!("Table of {name}", name = self.entry.name.clone()))
            .test_support()
            .size_full()
            .min_h_0()
            .text_start()
            .children(self.bar(cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
            .children((!foots.is_empty()).then(|| foot("sheet-status", theme::tokens(cx)).children(foots)))
    }
}

#[cfg(test)]
mod tests;
