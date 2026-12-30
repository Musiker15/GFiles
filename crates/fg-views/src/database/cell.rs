//! What is in the cell that is looked at, all of it: a text, a picture, or how many bytes there are.

use super::grid::bytes;
use super::{Host, why};
use fg_database::{Kind, Refused, Session, Table, Value, Which, pretty, text_of};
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
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub(super) which: Which,
    pub(super) column: usize,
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
    host: Rc<dyn Host>,
    look: Option<Look>,
    read: Read,
    /// Whether JSON is shown as it is in the cell.
    is_as_it_is: bool,
    text: Entity<TextareaState>,
    reading: Option<Task<()>>,
    is_saving: bool,
}

impl CellView {
    pub(super) fn new(
        session: Session,
        table: Arc<Table>,
        host: Rc<dyn Host>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            table,
            host,
            look: None,
            read: Read::Nothing,
            is_as_it_is: false,
            text: cx.new(|cx| TextareaState::new(window, cx)),
            reading: None,
            is_saving: false,
        }
    }

    /// Shows the cell `look`, or none.
    pub(super) fn look(&mut self, look: Option<Look>, window: &mut Window, cx: &mut Context<Self>) {
        if self.look == look {
            return;
        }
        self.look.clone_from(&look);
        let Some(Look { which, column }) = look else {
            self.reading = None;
            self.read = Read::Nothing;
            cx.notify();
            return;
        };
        self.read = Read::Reading;
        let table = self.table.clone();
        let answer = self.session.ask(move |open| {
            let mut value = None;
            open.whole(&table, &which, &[column], |row| {
                value = row.row().pop();
                ControlFlow::Break(())
            })?;
            Ok(value)
        });
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = match answer.await {
                Ok(value) => cx.background_spawn(async move { read_of(value) }).await,
                Err(refused) => Read::Refused(refused),
            };
            this.update_in(cx, |this, window, cx| {
                this.read = read;
                this.reading = None;
                this.write(window, cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Puts the text into its box.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Read::Text { text, laid_out, .. } = &self.read {
            let shown = laid_out.as_ref().filter(|_| !self.is_as_it_is).unwrap_or(text).clone();
            self.text.update(cx, |box_, cx| box_.set_value(shown, window, cx));
        }
        cx.notify();
    }

    /// Saves what is in the cell as a file, wherever that is to be.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(look), Some(column)) = (
            self.look.clone(),
            self.look.as_ref().and_then(|look| self.table.columns.get(look.column)),
        ) else {
            return;
        };
        if self.is_saving {
            return;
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
                            open.whole(&table, &look.which, &[look.column], |row| {
                                written = Some(row.with_bytes(0, |bytes| write_to(&path, bytes)));
                                ControlFlow::Break(())
                            })?;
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
                    .readonly(true)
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
                    this.is_as_it_is = !this.is_as_it_is;
                    this.write(window, cx);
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
