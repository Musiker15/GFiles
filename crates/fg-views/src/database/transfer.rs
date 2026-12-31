//! Rows that come from a file and go into one: the dialog that says into which columns the fields of a file are read, and the menu
//! with what rows can be written as.

use super::forms::{Taken, Types, hint, name_box, part, wrong};
use crate::check_box::check_box;
use fg_database::{Format, Import, NewColumn, Preview, Table, TableKind, preview};
use glint_core::{sheet, textenc};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::delimited::Delimiter;
use glint_model::file_types::WORKBOOKS;
use glint_model::format::plural;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// A larger file isn't read, as all of it is in memory for that.
const LARGEST: u64 = 1 << 30;
/// A file with more fields has no dialog.
const MOST_FIELDS: usize = 300;

/// What is done with the format that is chosen.
pub(super) type OnFormat = Rc<dyn Fn(Format, &mut Window, &mut App)>;

/// What a format is called.
pub(super) fn name_of(format: Format) -> SharedString {
    match format {
        Format::Csv => t!("CSV, also for Excel"),
        Format::Json => "JSON".into(),
        Format::Sql => t!("SQL statements"),
    }
}

/// Adds what rows can be written as to `menu`.
pub(super) fn with_formats(menu: PopupMenu, chosen: &OnFormat) -> PopupMenu {
    Format::ALL.into_iter().fold(menu, |menu, format| {
        let chosen = chosen.clone();
        menu.item(PopupMenuItem::new(name_of(format)).on_click(move |_, window, cx| chosen(format, window, cx)))
    })
}

/// The button that asks as what rows are written to a file.
pub(super) fn export_button(
    id: &'static str,
    is_disabled: bool,
    chosen: impl Fn(Format, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let chosen: OnFormat = Rc::new(chosen);
    Button::new(id)
        .ghost()
        .small()
        .icon(IconName::FileDown)
        .label(t!("Export"))
        .disabled(is_disabled)
        .dropdown_menu(move |menu, _, _| with_formats(menu, &chosen))
}

/// What takes the text of a file and how it is read.
pub(super) type OnDone = Rc<dyn Fn(Arc<str>, Import, &mut Window, &mut App)>;

/// What was read of a file.
struct Read {
    text: Arc<str>,
    /// The sheets of a workbook, and which of them it is.
    sheets: Vec<String>,
    sheet: usize,
}

fn is_workbook(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str()).unwrap_or_default();
    WORKBOOKS.iter().any(|one| one.eq_ignore_ascii_case(ending))
}

/// Reads the text of the file at `path`, or the sheet at `sheet` of a workbook as CSV.
///
/// # Errors
///
/// Why it can't be read.
async fn read(path: PathBuf, sheet: usize) -> Result<Read, SharedString> {
    if is_workbook(&path) {
        let shown = sheet::inspect_sheet(path.clone(), Some(sheet)).await;
        let sheets = shown.map_err(|error| SharedString::from(error.to_string()))?.sheets;
        let name = sheets.get(sheet).cloned().unwrap_or_default();
        let text = sheet::sheet_as_csv(path, name).await;
        let text = text.map_err(|error| SharedString::from(error.to_string()))?;
        return Ok(Read {
            text: text.into(),
            sheets,
            sheet,
        });
    }
    let unread = |error: std::io::Error| t!("The file couldn't be read: {why}", why = error.to_string());
    if std::fs::metadata(&path).map_err(unread)?.len() > LARGEST {
        return Err(t!("The file is larger than 1 GB, which is too much for this."));
    }
    let bytes = std::fs::read(&path).map_err(unread)?;
    let decoded = textenc::decode(&bytes, false);
    if decoded.binary {
        return Err(t!(
            "This is no text. GFiles reads CSV and other delimited texts, and the sheets of Excel and OpenDocument."
        ));
    }
    Ok(Read {
        text: decoded.text.into(),
        sheets: Vec::new(),
        sheet: 0,
    })
}

/// A field of the file.
struct Line {
    /// Whether it is read, into a new table.
    is_taken: bool,
    name: Entity<InputState>,
    types: Types,
    /// The column of the table that is there. The first choice is none.
    column: Entity<SelectState<Vec<SharedString>>>,
    _followed: Vec<Subscription>,
}

struct ImportForm {
    path: PathBuf,
    read: Option<Read>,
    preview: Option<Preview>,
    trouble: Option<SharedString>,
    reading: Option<Task<()>>,
    /// The tables that rows can be added to.
    tables: Vec<Arc<Table>>,
    target: Entity<SelectState<Vec<SharedString>>>,
    sheet: Option<Entity<SelectState<Vec<SharedString>>>>,
    delimiter: Option<Entity<SelectState<Vec<SharedString>>>>,
    name: Entity<InputState>,
    lines: Vec<Line>,
    taken: Taken,
    on_done: OnDone,
    _followed: Vec<Subscription>,
    of_sheet: Option<Subscription>,
    of_delimiter: Option<Subscription>,
}

fn name_of_delimiter(delimiter: Delimiter) -> SharedString {
    match delimiter {
        Delimiter::Tab => t!("Tab"),
        Delimiter::Bar => "|".into(),
        Delimiter::Semicolon => ";".into(),
        Delimiter::Comma => ",".into(),
    }
}

/// A name for the table with the rows of the file at `path`, which isn't `taken`.
fn name_for(path: &Path, taken: &Taken) -> String {
    let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
    let stem = if stem.trim().is_empty() || stem.to_lowercase().starts_with("sqlite_") {
        "rows"
    } else {
        stem.trim()
    };
    let mut names = std::iter::once(stem.to_owned()).chain((2..).map(|n| format!("{stem}_{n}")));
    names.find(|name| taken.is_free(name)).unwrap_or_default()
}

/// Asks how the rows of the file at `path` are read into one of `tables`, of which `chosen` is on offer first, or into a new one.
pub(super) fn import(
    path: PathBuf,
    tables: &[Arc<Table>],
    chosen: Option<&str>,
    on_done: OnDone,
    window: &mut Window,
    cx: &mut App,
) {
    let taken = Taken::new(tables.iter().map(|table| table.name.as_str()));
    let tables = tables.iter().filter(|table| table.kind == TableKind::Table);
    let tables: Vec<Arc<Table>> = tables.cloned().collect();
    let at = chosen.and_then(|name| tables.iter().position(|table| table.name == name));
    let view = cx.new(|cx| {
        let words = std::iter::once(t!("A new table")).chain(tables.iter().map(|table| table.name.clone().into()));
        let words: Vec<SharedString> = words.collect();
        let first = IndexPath::default().row(at.map_or(0, |at| at + 1));
        let target = cx.new(|cx| SelectState::new(words, Some(first), window, cx));
        let followed = cx.subscribe_in(
            &target,
            window,
            |this: &mut ImportForm, _, _: &SelectEvent<Vec<SharedString>>, window, cx| this.make_lines(window, cx),
        );
        let (name, typed) = name_box(&name_for(&path, &taken), ImportForm::submit, window, cx);
        let mut form = ImportForm {
            path,
            read: None,
            preview: None,
            trouble: None,
            reading: None,
            tables,
            target,
            sheet: None,
            delimiter: None,
            name,
            lines: Vec::new(),
            taken,
            on_done,
            _followed: vec![followed, typed],
            of_sheet: None,
            of_delimiter: None,
        };
        form.read(0, window, cx);
        form
    });
    dialogs::show(window, cx, t!("Import rows"), px(720.), view);
}

impl ImportForm {
    /// Reads the file, and the sheet at `sheet` if it is a workbook.
    fn read(&mut self, sheet: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.trouble = None;
        self.preview = None;
        let path = self.path.clone();
        let answer = cx.background_spawn(async move {
            let read = read(path, sheet).await?;
            // A sheet comes with commas, whatever is in its cells.
            let delimiter = (!read.sheets.is_empty()).then_some(Delimiter::Comma);
            let found = preview(&read.text, delimiter, None);
            Ok((read, found))
        });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let answer: Result<(Read, Option<Preview>), SharedString> = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.reading = None;
                match answer {
                    Ok((read, found)) => {
                        this.show_sheets(&read, window, cx);
                        this.read = Some(read);
                        this.show_preview(found, window, cx);
                    }
                    Err(says) => this.trouble = Some(says),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Lets someone choose another of several sheets.
    fn show_sheets(&mut self, read: &Read, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_some() || read.sheets.len() < 2 {
            return;
        }
        let words: Vec<SharedString> = read.sheets.iter().map(|name| name.clone().into()).collect();
        let first = Some(IndexPath::default().row(read.sheet));
        let sheet = cx.new(|cx| SelectState::new(words, first, window, cx));
        self.of_sheet = Some(cx.subscribe_in(
            &sheet,
            window,
            |this, sheet, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                let at = sheet.read(cx).selected_index(cx).map_or(0, |at| at.row);
                this.read(at, window, cx);
            },
        ));
        self.sheet = Some(sheet);
    }

    fn show_preview(&mut self, found: Option<Preview>, window: &mut Window, cx: &mut Context<Self>) {
        self.trouble = match &found {
            None => Some(t!("There is nothing in the file.")),
            Some(found) if found.fields.len() > MOST_FIELDS => Some(t!(
                "The rows have {n} fields. GFiles reads up to {most} of them into a table.",
                n = found.fields.len(),
                most = MOST_FIELDS
            )),
            Some(_) => None,
        };
        self.preview = found.filter(|_| self.trouble.is_none());
        let is_workbook = is_workbook(&self.path);
        if let Some(delimiter) = self.preview.as_ref().map(|found| found.delimiter)
            && self.delimiter.is_none()
            && !is_workbook
        {
            let words: Vec<SharedString> = Delimiter::ALL.map(name_of_delimiter).into();
            let at = Delimiter::ALL.iter().position(|one| *one == delimiter).unwrap_or(0);
            let state = cx.new(|cx| SelectState::new(words, Some(IndexPath::default().row(at)), window, cx));
            self.of_delimiter = Some(cx.subscribe_in(
                &state,
                window,
                |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    // Other fields are other names.
                    this.look_again(None, window, cx);
                },
            ));
            self.delimiter = Some(state);
        }
        self.make_lines(window, cx);
    }

    fn chosen_delimiter(&self, cx: &App) -> Option<Delimiter> {
        let at = self.delimiter.as_ref()?.read(cx).selected_index(cx)?;
        Delimiter::ALL.get(at.row).copied()
    }

    /// Looks at the text again, with the delimiter that is chosen. Whether it `has_names` is found out if it isn't given.
    fn look_again(&mut self, has_names: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(read) = &self.read else { return };
        let (text, delimiter) = (read.text.clone(), self.chosen_delimiter(cx));
        let delimiter = delimiter.or_else(|| self.preview.as_ref().map(|found| found.delimiter));
        let answer = cx.background_spawn(async move { preview(&text, delimiter, has_names) });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let found = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.reading = None;
                this.show_preview(found, window, cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The table that is there and is chosen.
    fn target(&self, cx: &App) -> Option<Arc<Table>> {
        let at = self.target.read(cx).selected_index(cx)?.row.checked_sub(1)?;
        self.tables.get(at).cloned()
    }

    /// Makes a line for each field, with what suits it best.
    fn make_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.target(cx);
        let Some(preview) = &self.preview else {
            self.lines.clear();
            return;
        };
        let mut lines = Vec::new();
        let mut used = Vec::new();
        for (at, field) in preview.fields.iter().enumerate() {
            let columns = target.iter().flat_map(|table| &table.columns);
            let columns: Vec<_> = columns.filter(|column| !column.is_generated).collect();
            let of_name = columns
                .iter()
                .position(|column| column.name.to_lowercase() == field.name.to_lowercase());
            // Without names there is only the order.
            let to = if preview.has_names {
                of_name
            } else {
                (at < columns.len()).then_some(at)
            };
            let to = to.filter(|to| !used.contains(to));
            used.extend(to);
            let words = columns.iter().map(|column| SharedString::from(column.name.clone()));
            let words: Vec<SharedString> = std::iter::once(t!("Leave out")).chain(words).collect();
            let first = IndexPath::default().row(to.map_or(0, |to| to + 1));
            let column = cx.new(|cx| SelectState::new(words, Some(first), window, cx));
            let types = Types::new(field.declared, window, cx);
            let (name, named) = name_box(&field.name, Self::submit, window, cx);
            let followed = vec![
                named,
                cx.subscribe(&column, |_, _, _: &SelectEvent<Vec<SharedString>>, cx| cx.notify()),
                cx.subscribe(&types.state, |_, _, _: &SelectEvent<Vec<SharedString>>, cx| cx.notify()),
            ];
            lines.push(Line {
                is_taken: true,
                name,
                types,
                column,
                _followed: followed,
            });
        }
        self.lines = lines;
        cx.notify();
    }

    /// The fields that are read, with their columns.
    fn fields(&self, cx: &App) -> Vec<fg_database::Taken> {
        let Some(preview) = &self.preview else {
            return Vec::new();
        };
        let target = self.target(cx);
        let lines = self.lines.iter().zip(&preview.fields).enumerate();
        lines
            .filter_map(|(at, (line, field))| {
                let column = match &target {
                    Some(table) => {
                        let to = line.column.read(cx).selected_index(cx)?.row.checked_sub(1)?;
                        let mut columns = table.columns.iter().filter(|column| !column.is_generated);
                        NewColumn {
                            name: columns.nth(to)?.name.clone(),
                            ..NewColumn::default()
                        }
                    }
                    None if line.is_taken => NewColumn {
                        name: line.name.read(cx).value().trim().to_owned(),
                        declared: line.types.chosen(cx),
                        ..NewColumn::default()
                    },
                    None => return None,
                };
                Some(fg_database::Taken {
                    at,
                    has_comma: field.has_comma,
                    is_unclear: field.is_unclear,
                    column,
                })
            })
            .collect()
    }

    /// Says which of `fields` have values such as `1,234`, and what becomes of them in a new table.
    fn unclear(fields: &[fg_database::Taken], is_new: bool, cx: &App) -> Option<AnyElement> {
        let texts = fields
            .iter()
            .filter(|taken| taken.is_unclear && taken.column.declared == "TEXT");
        let names: Vec<&str> = texts.map(|taken| taken.column.name.as_str()).collect();
        (is_new && !names.is_empty()).then(|| {
            div()
                .id("fg-database-import-unclear")
                .test_support()
                .child(hint(
                    t!(
                        "In {columns} the comma or point can be before the decimals or between the thousands, so they stay text unless you choose another type.",
                        columns = names.join(", ")
                    ),
                    cx,
                ))
                .into_any_element()
        })
    }

    /// Why it can't be read this way.
    fn wrong(&self, fields: &[fg_database::Taken], cx: &App) -> Option<SharedString> {
        let names: Vec<String> = fields.iter().map(|taken| taken.column.name.to_lowercase()).collect();
        let twice = fields
            .iter()
            .enumerate()
            .find(|(at, _)| names.get(..*at).unwrap_or_default().contains(&names[*at]));
        if names.iter().any(String::is_empty) {
            return Some(t!("A column has no name."));
        }
        let of_table = if self.target(cx).is_none() {
            self.taken.why_not(&self.name.read(cx).value())
        } else {
            None
        };
        of_table.or_else(|| {
            twice.map(|(_, taken)| {
                t!(
                    "Two fields go into the column {name}.",
                    name = taken.column.name.clone()
                )
            })
        })
    }

    /// What is to be done, once it can be.
    fn chosen(&self, cx: &App) -> Option<(Arc<str>, Import)> {
        let (read, preview) = (self.read.as_ref()?, self.preview.as_ref()?);
        let fields = self.fields(cx);
        let table = self.target(cx);
        let name = self.name.read(cx).value().trim().to_owned();
        let is_ready = self.reading.is_none()
            && !fields.is_empty()
            && self.wrong(&fields, cx).is_none()
            && (table.is_some() || self.taken.is_free(&name));
        is_ready.then(|| {
            let import = Import {
                delimiter: preview.delimiter,
                has_names: preview.has_names,
                table: table.map(|table| Box::new((*table).clone())),
                name,
                fields,
            };
            (read.text.clone(), import)
        })
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((text, import)) = self.chosen(cx) else { return };
        let on_done = self.on_done.clone();
        window.close_dialog(cx);
        on_done(text, import, window, cx);
    }

    /// A field of the file: whether it is read, into what, and what is in it.
    fn line(at: usize, line: &Line, preview: &Preview, is_new: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let field = preview.fields.get(at)?;
        let sample = field.sample.iter().filter(|value| !value.is_empty());
        let sample: Vec<&str> = sample.map(String::as_str).collect();
        let sample = SharedString::from(sample.join(" · ").replace(['\r', '\n'], " "));
        let row = row_start().flex_none().gap(px(8.));
        let row = if is_new {
            row.child(
                check_box(("fg-database-import-take", at))
                    .checked(line.is_taken)
                    .accessibility_label(t!("Import {name}", name = field.name.clone()))
                    .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                        if let Some(line) = this.lines.get_mut(at) {
                            line.is_taken = *is_on;
                        }
                        cx.notify();
                    })),
            )
            .child(
                div().w(px(190.)).flex_none().child(
                    Input::new(&line.name)
                        .small()
                        .disabled(!line.is_taken)
                        .aria_label(t!("Name of column {n}", n = at + 1)),
                ),
            )
            .child(
                div()
                    .w(px(120.))
                    .flex_none()
                    .child(line.types.select().disabled(!line.is_taken)),
            )
        } else {
            row.child(
                div()
                    .w(px(170.))
                    .flex_none()
                    .text_start()
                    .truncate()
                    .child(isolate(field.name.clone())),
            )
            .child(
                div().w(px(170.)).flex_none().child(
                    Select::new(&line.column)
                        .small()
                        .accessibility_label(t!("Column for {name}", name = field.name.clone())),
                ),
            )
        };
        let sample = div()
            .flex_1()
            .min_w_0()
            .text_start()
            .truncate()
            .text_size(theme::size::XS)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(isolate(sample));
        Some(row.child(sample).into_any_element())
    }

    /// Which part of the file it is, and how it is read.
    fn how(&self, preview: &Preview, cx: &Context<Self>) -> Div {
        let choice = |words: SharedString, state: &Entity<SelectState<Vec<SharedString>>>| {
            div()
                .w(px(180.))
                .child(part(words.clone()).child(Select::new(state).small().accessibility_label(words)))
        };
        row_start()
            .items_end()
            .gap(px(12.))
            .children(self.sheet.as_ref().map(|state| choice(t!("Sheet"), state)))
            .children(self.delimiter.as_ref().map(|state| choice(t!("Separator"), state)))
            .child(
                check_box("fg-database-import-names")
                    .label(t!("The first row has the names"))
                    .checked(preview.has_names)
                    .on_click(cx.listener(|this, is_on: &bool, window, cx| {
                        this.look_again(Some(*is_on), window, cx);
                    })),
            )
    }
}

impl Render for ImportForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_ready = self.chosen(cx).is_some();
        main_action(cx, is_ready, Self::submit);
        let is_new = self.target(cx).is_none();
        let fields = self.fields(cx);
        let trouble = self.trouble.clone().or_else(|| self.wrong(&fields, cx));
        let body = self.preview.as_ref().map(|preview| {
            let lines = self.lines.iter().enumerate();
            let lines: Vec<AnyElement> = lines
                .filter_map(|(at, line)| Self::line(at, line, preview, is_new, cx))
                .collect();
            let into =
                row_start()
                    .items_end()
                    .gap(px(12.))
                    .child(div().w(px(220.)).child(
                        part(t!("Into")).child(Select::new(&self.target).small().accessibility_label(t!("Into"))),
                    ))
                    .children(is_new.then(|| {
                        div().flex_1().child(
                            part(t!("Name of the table"))
                                .child(Input::new(&self.name).small().aria_label(t!("Name of the table"))),
                        )
                    }));
            col()
                .gap(px(12.))
                .child(self.how(preview, cx))
                .child(into)
                .child(
                    part(t!("Columns")).child(
                        col()
                            .id("fg-database-import-fields")
                            .max_h(px(300.))
                            .gap(px(6.))
                            .overflow_y_scroll()
                            .children(lines),
                    ),
                )
                .child(hint(
                    t!(
                        "{rows}. An empty field becomes NULL. If a row doesn't fit, nothing is imported.",
                        rows = plural(preview.rows, "row")
                    ),
                    cx,
                ))
                .children(Self::unclear(&fields, is_new, cx))
        });
        let is_reading = self.reading.is_some() && self.preview.is_none();
        col()
            .id("fg-database-import")
            .role(Role::Group)
            .aria_label(t!("Import rows"))
            .test_support()
            .gap(px(12.))
            .children(is_reading.then(|| hint(t!("Loading…"), cx)))
            .children(body)
            .children(trouble.map(|says| wrong(says, cx)))
            .child(last_line([
                cancel_button("fg-database-form-cancel"),
                Button::new("fg-database-form-ok")
                    .primary()
                    .label(t!("Import"))
                    .disabled(!is_ready)
                    .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_called_as_the_file_unless_there_is_one() {
        let taken = Taken::new(["People", "people_2"]);
        for (path, name) in [
            ("C:/x/people.csv", "people_3"),
            ("C:/x/ orders 2024 .csv", "orders 2024"),
            ("C:/x/sqlite_x.csv", "rows"),
        ] {
            assert_eq!(name_for(Path::new(path), &taken), name);
        }
    }
}
