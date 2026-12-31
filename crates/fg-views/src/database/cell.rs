//! What is in the cell that is looked at, all of it: a text, a picture, or how many bytes there are.

use super::edits::{AsSeen, Cell, Edits, Put, is_broken};
use super::grid::bytes;
use super::{Host, why};
use fg_database::{Kind, Open, Refused, RowChange, RowId, Session, Table, Value, Which, pretty, text_of};
use fg_theme::palette;
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Textarea, TextareaState};
use glint_kit::{t, theme};
use image::{ImageFormat, ImageReader, Limits};
use std::fs::File;
use std::io::{Cursor, Write};
use std::ops::ControlFlow;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

/// So many characters of a text are shown. All of it can be saved as a file.
const MOST_LETTERS: usize = 200_000;
/// A picture with more pixels on a side isn't shown, nor one that takes more bytes than that to be read.
const MOST_PIXELS: u32 = 16_384;
const MOST_MEMORY: u64 = 256 << 20;
/// A picture is shown with so many pixels on its longer side.
const SHOWN_PIXELS: u32 = 1024;

/// The cell that is looked at.
#[derive(Clone)]
pub(super) struct Look {
    pub(super) of: Of,
    pub(super) column: usize,
    pub(super) row: Option<RowId>,
    pub(super) can_change: bool,
    /// What the table shows of the row, once that was read.
    pub(super) seen: AsSeen,
}

impl PartialEq for Look {
    /// What is in the rest of the row makes it no other cell.
    fn eq(&self, other: &Self) -> bool {
        let of = |look: &Self| (look.column, look.can_change);
        of(self) == of(other) && self.row == other.row && self.of == other.of
    }
}

/// Where what is in it comes from.
#[derive(Clone, PartialEq)]
pub(super) enum Of {
    /// It is read from the database.
    Read(Which),
    /// It is to be written there.
    Value(Value),
}

/// What was read of it.
enum Read {
    Nothing,
    Reading,
    /// It is NULL.
    Null,
    /// The row was deleted.
    Gone,
    Text {
        text: String,
        /// The text with a line for each part, if it is JSON.
        laid_out: Option<String>,
        is_cut: bool,
    },
    Bytes {
        length: usize,
        picture: Option<Arc<RenderImage>>,
    },
    Refused(Refused),
}

/// The view.
pub(super) struct CellView {
    session: Session,
    table: Arc<Table>,
    edits: Entity<Edits>,
    host: Rc<dyn Host>,
    look: Option<Look>,
    read: Read,
    /// Whether JSON is shown as it is in the cell.
    is_as_it_is: bool,
    text: Entity<TextareaState>,
    /// What was read, if it is a text.
    before: Option<Value>,
    /// What is in the box when nobody has changed it.
    written: SharedString,
    /// Whether the keyboard goes into the box once the text is there.
    wants_keyboard: bool,
    reading: Option<Task<()>>,
    is_saving: bool,
    _leaving: Subscription,
}

impl CellView {
    pub(super) fn new(
        session: Session,
        table: Arc<Table>,
        edits: Entity<Edits>,
        host: Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| TextareaState::new(window, cx));
        let leaving = cx.subscribe_in(&text, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Blur) {
                this.commit(window, cx);
            }
        });
        Self {
            session,
            table,
            edits,
            host,
            look: None,
            read: Read::Nothing,
            is_as_it_is: false,
            text,
            before: None,
            written: SharedString::default(),
            wants_keyboard: false,
            reading: None,
            is_saving: false,
            _leaving: leaving,
        }
    }

    /// Shows the cell `look`, or none.
    pub(super) fn look(&mut self, look: Option<Look>, window: &mut Window, cx: &mut Context<Self>) {
        if self.look == look {
            return;
        }
        self.commit(window, cx);
        self.wants_keyboard = false;
        self.before = None;
        self.look.clone_from(&look);
        let Some(Look { of, column, seen, .. }) = look else {
            self.reading = None;
            self.read = Read::Nothing;
            cx.notify();
            return;
        };
        let which = match of {
            Of::Read(which) => which,
            Of::Value(value) => {
                self.reading = None;
                self.read = read_of(Some(value));
                self.write(window, cx);
                return;
            }
        };
        self.read = Read::Reading;
        let table = self.table.clone();
        let answer = self.session.ask(move |open| {
            let seen = if seen.is_empty() {
                seen_of(open, &table, &which)?
            } else {
                seen
            };
            Ok((value_of(open, &table, &which, column)?, seen))
        });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let (before, seen, read) = match answer.await {
                Ok((value, seen)) => {
                    let before = value.clone().filter(|value| !matches!(value, Value::Blob(..)));
                    let read = cx.background_spawn(async move { read_of(value) }).await;
                    (before, seen, read)
                }
                Err(refused) => (None, AsSeen::new(), Read::Refused(refused)),
            };
            this.update_in(cx, |this, window, cx| {
                this.before = before;
                if let Some(look) = &mut this.look {
                    look.seen = seen;
                }
                this.read = read;
                this.reading = None;
                this.write(window, cx);
                if this.wants_keyboard {
                    this.edit(window, cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Whether the text in the box can be changed: all of it is there, and as it is in the cell.
    fn can_change(&self) -> bool {
        let is_text = match &self.read {
            Read::Text { laid_out, is_cut, .. } => !is_cut && (laid_out.is_none() || self.is_as_it_is),
            _ => false,
        };
        let is_broken = self.before.as_ref().is_some_and(is_broken);
        is_text && !is_broken && self.look.as_ref().is_some_and(|look| look.can_change)
    }

    /// Puts the keyboard into the box, where the text can be changed.
    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wants_keyboard = matches!(self.read, Read::Reading);
        if let Read::Text { laid_out: Some(_), .. } = &self.read
            && !self.is_as_it_is
        {
            self.is_as_it_is = true;
            self.write(window, cx);
        }
        if self.can_change() {
            self.text.update(cx, |text, cx| text.focus(window, cx));
        }
        cx.notify();
    }

    /// Takes the text in the box if someone has changed it.
    pub(super) fn commit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value();
        if !self.can_change() || text == self.written {
            return;
        }
        let (Some(look), Read::Text { text: before, .. }) = (&self.look, &self.read) else {
            return;
        };
        let Some(row) = look.row.clone() else { return };
        let seen = look.seen.clone();
        self.written = text.clone();
        // The box may write the ends of lines in its own way.
        let has_returns = before.contains("\r\n") && !text.contains('\r');
        let text = if has_returns {
            text.replace('\n', "\r\n")
        } else {
            text.to_string()
        };
        let cell = Cell {
            row,
            column: look.column,
            before: self.before.clone(),
            put: Put::Typed(text),
        };
        self.edits.update(cx, |edits, cx| {
            edits.edit(&self.session, &self.table, vec![cell], Vec::new(), seen, cx);
        });
    }

    /// What was changed is in the database now. The box stays as it is, and what was in the cell before is read anew.
    pub(super) fn saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(look) = &mut self.look else { return };
        look.seen.clear();
        // What is read just now is read after that was written.
        if matches!(self.read, Read::Reading) {
            return;
        }
        self.before = None;
        let Of::Read(which) = look.of.clone() else { return };
        let (table, column) = (self.table.clone(), look.column);
        let answer = self
            .session
            .ask(move |open| Ok((value_of(open, &table, &which, column)?, seen_of(open, &table, &which)?)));
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = answer.await;
            this.update(cx, |this, _| {
                this.reading = None;
                // Where it can't be read, that is tried again when something is changed.
                if let (Ok((before, seen)), Some(look)) = (read, &mut this.look) {
                    this.before = before;
                    look.seen = seen;
                }
            })
            .ok();
        }));
    }

    /// Whether someone is writing in the box.
    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.can_change() && self.text.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Puts the text into its box.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Read::Text { text, laid_out, .. } = &self.read {
            let shown = laid_out.as_ref().filter(|_| !self.is_as_it_is).unwrap_or(text).clone();
            self.text.update(cx, |box_, cx| box_.set_value(shown, window, cx));
            self.written = self.text.read(cx).value();
        }
        cx.notify();
    }

    /// Shows JSON with a line for each part, or as it is in the cell.
    fn lay_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_as_it_is = !self.is_as_it_is;
        self.write(window, cx);
    }

    /// Saves what is in the cell as a file, wherever that is to be.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (Some(mut look), Some(column)) = (
            self.look.clone(),
            self.look.as_ref().and_then(|look| self.table.columns.get(look.column)),
        ) else {
            return;
        };
        if self.is_saving {
            return;
        }
        // What was just written counts, and not what is in the database still.
        if let Some(row) = &look.row
            && let Some(RowChange::Cells(cells)) = self.edits.read(cx).of(&self.table.name, row)
            && let Some(change) = cells.get(&look.column)
        {
            look.of = Of::Value(change.now.clone());
        }
        let ending = match &self.read {
            Read::Text { laid_out: Some(_), .. } => "json",
            Read::Text { .. } => "txt",
            _ => "bin",
        };
        let name: String = format!("{} {}", self.table.name, column.name)
            .chars()
            .map(|letter| {
                if letter.is_control() || r#"\/:*?"<>|"#.contains(letter) {
                    '_'
                } else {
                    letter
                }
            })
            .collect();
        let asking = self.host.save_as(&format!("{name}.{ending}"), window, cx);
        self.is_saving = true;
        cx.notify();
        let (session, table) = (self.session.clone(), self.table.clone());
        cx.spawn_in(window, async move |this, cx| {
            let saved = match asking.await {
                Some(path) => Some(
                    session
                        .ask(move |open| {
                            let mut written = None;
                            match &look.of {
                                Of::Read(which) => open.whole(&table, which, &[look.column], |row| {
                                    written = Some(row.with_bytes(0, |bytes| write_to(&path, bytes)));
                                    ControlFlow::Break(())
                                })?,
                                Of::Value(Value::Blob(bytes, _)) => written = Some(write_to(&path, bytes)),
                                Of::Value(value) => written = Some(write_to(&path, text_of(value).as_bytes())),
                            }
                            written
                                .unwrap_or_else(|| Err(t!("The row was deleted.").into()))
                                .map_err(|says| Refused {
                                    kind: Kind::Other,
                                    says,
                                })
                        })
                        .to_the_end()
                        .await,
                ),
                None => None,
            };
            this.update_in(cx, |this, window, cx| {
                this.is_saving = false;
                cx.notify();
                let notice = match saved {
                    Some(Ok(())) => Notification::success(t!("Saved")),
                    Some(Err(refused)) => Notification::error(why(&refused)).title(t!("Couldn't save the file")),
                    None => return,
                };
                window.push_notification(notice, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Writes `text` into the box, for tests.
    #[cfg(test)]
    pub(super) fn type_in(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.text.update(cx, |box_, cx| box_.set_value(text, window, cx));
    }

    /// The text shown, for tests.
    #[cfg(test)]
    pub(super) fn shown(&self, cx: &App) -> Option<String> {
        matches!(self.read, Read::Text { .. }).then(|| self.text.read(cx).value().to_string())
    }
}

/// Writes `bytes` to the file at `path`, which someone has just chosen.
///
/// # Errors
///
/// Why it couldn't be, in words.
fn write_to(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let written = File::create(path).and_then(|mut file| file.write_all(bytes));
    written.map_err(|error| glint_kit::i18n::os_reason(&error).unwrap_or_else(|| error.to_string()))
}

/// All of what is in the cell at `column` of the row `which`.
///
/// # Errors
///
/// When it can't be read.
fn value_of(open: &Open, table: &Table, which: &Which, column: usize) -> Result<Option<Value>, Refused> {
    let mut value = None;
    open.whole(table, which, &[column], |row| {
        value = row.row().pop();
        ControlFlow::Break(())
    })?;
    Ok(value)
}

/// What a table shows of the rows `which`.
///
/// # Errors
///
/// When it can't be read.
fn seen_of(open: &Open, table: &Table, which: &Which) -> Result<AsSeen, Refused> {
    let Which::Keys(keys) = which else {
        return Ok(AsSeen::new());
    };
    let rows = open.cells(table, keys)?.into_iter().enumerate();
    Ok(rows.filter_map(|(at, cells)| Some((keys.get(at)?, cells?))).collect())
}

fn read_of(value: Option<Value>) -> Read {
    match value {
        None => Read::Gone,
        Some(Value::Null) => Read::Null,
        Some(Value::Blob(bytes, length)) => Read::Bytes {
            length,
            picture: picture(&bytes),
        },
        Some(value) => {
            let mut text = text_of(&value);
            let cut = text.char_indices().nth(MOST_LETTERS).map(|(at, _)| at);
            if let Some(at) = cut {
                text.truncate(at);
            }
            Read::Text {
                laid_out: if cut.is_none() { pretty(&text) } else { None },
                is_cut: cut.is_some(),
                text,
            }
        }
    }
}

/// The picture that `bytes` are, no larger than it is shown.
fn picture(bytes: &[u8]) -> Option<Arc<RenderImage>> {
    let format = image::guess_format(bytes).ok()?;
    let known = [
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::Ico,
        ImageFormat::Jpeg,
        ImageFormat::Png,
        ImageFormat::WebP,
    ];
    if !known.contains(&format) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MOST_PIXELS);
    limits.max_image_height = Some(MOST_PIXELS);
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > SHOWN_PIXELS {
        picture = picture.thumbnail(SHOWN_PIXELS, SHOWN_PIXELS);
    }
    let mut pixels = picture.into_rgba8();
    // GPUI draws pixels that begin with blue.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

/// Something said in place of what is in the cell.
fn quiet(id: &'static str, says: SharedString, color: Hsla) -> AnyElement {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(says.clone())
        .test_support()
        .p(px(12.))
        .text_size(theme::size::SM)
        .text_color(color)
        .child(says)
        .into_any_element()
}

impl CellView {
    /// What is in the cell, or why that isn't shown.
    fn body(&self, cx: &App) -> AnyElement {
        let color = palette(cx).text_secondary;
        let quiet = |id, says| quiet(id, says, color);
        match &self.read {
            Read::Nothing => quiet("fg-database-cell-none", t!("Select a cell to see all that is in it.")),
            Read::Reading => quiet("fg-database-cell-reading", t!("Loading…")),
            Read::Null => quiet("fg-database-cell-null", t!("NULL: there is no value.")),
            Read::Gone => quiet("fg-database-cell-gone", t!("The row was deleted.")),
            Read::Refused(refused) => quiet("fg-database-cell-refused", why(refused)),
            Read::Text { text, .. } if text.is_empty() => quiet("fg-database-cell-empty", t!("An empty text")),
            Read::Text { .. } => {
                let text = Textarea::new(&self.text)
                    .h_full()
                    .readonly(!self.can_change())
                    .aria_label(t!("What is in the cell"));
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(8.))
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XS)
                    .child(text)
                    .into_any_element()
            }
            Read::Bytes { length, picture: None } => quiet(
                "fg-database-cell-bytes",
                t!("Binary data, {size}", size = bytes(*length)),
            ),
            Read::Bytes {
                length,
                picture: Some(picture),
            } => {
                let size = bytes(*length);
                let shown = div()
                    .id("fg-database-cell-picture")
                    .role(Role::Image)
                    .aria_label(t!("Picture, {size}", size = size.clone()))
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(img(picture.clone()).size_full().object_fit(ObjectFit::ScaleDown));
                col()
                    .flex_1()
                    .min_h_0()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(shown)
                    .child(div().text_size(theme::size::XS).text_color(color).child(size))
                    .into_any_element()
            }
        }
    }

    /// The name of the column, and what it was declared as.
    fn head(&self, cx: &App) -> Option<Div> {
        let column = self
            .look
            .as_ref()
            .and_then(|look| self.table.columns.get(look.column))?;
        let name = div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(isolate(column.name.clone()));
        let declared = div()
            .flex_none()
            .text_size(theme::size::XS)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(column.declared.clone());
        Some(
            row_start()
                .flex_none()
                .px(px(12.))
                .py(px(8.))
                .gap(px(8.))
                .border_b_1()
                .border_color(palette(cx).divider)
                .text_size(theme::size::SM)
                .child(name)
                .child(declared),
        )
    }

    /// What can be done with what is in the cell.
    fn foot(&self, cx: &Context<Self>) -> Div {
        let is_json = matches!(&self.read, Read::Text { laid_out: Some(_), .. });
        let save = Button::new("fg-database-cell-save")
            .small()
            .label(t!("Save as a file…"))
            .loading(self.is_saving)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        let words = if self.is_as_it_is {
            t!("Lay out the JSON")
        } else {
            t!("Show it as it is")
        };
        let json = is_json.then(|| {
            Button::new("fg-database-cell-json")
                .small()
                .ghost()
                .label(words)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.commit(window, cx);
                    this.lay_out(window, cx);
                }))
        });
        row_start().flex_none().p(px(8.)).gap(px(8.)).child(save).children(json)
    }
}

impl Render for CellView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = matches!(self.read, Read::Text { is_cut: true, .. }).then(|| {
            div()
                .flex_none()
                .px(px(12.))
                .text_size(theme::size::XS)
                .text_color(palette(cx).text_secondary)
                .child(t!("This is only the beginning. Save it as a file to have all of it."))
        });
        let has_content = matches!(self.read, Read::Text { .. } | Read::Bytes { .. });
        col()
            .id("fg-database-cell")
            .role(Role::Group)
            .aria_label(t!("Cell"))
            .test_support()
            .size_full()
            .min_w_0()
            .children(self.head(cx))
            .child(self.body(cx))
            .children(note)
            .children(has_content.then(|| self.foot(cx)))
    }
}
