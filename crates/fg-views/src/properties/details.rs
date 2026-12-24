//! The page "Details" (`Views/Properties/DetailsPage.xaml`): what Windows knows of the files, and what can be typed there.

use super::general::Entered;
use super::parts::{self, boxed_line, card, fold};
use super::readers::Readers;
use super::{Failure, PageView, Saved, reason, save_begins, save_ended};
use fg_properties::{Detail, Section, Value, clearable, details, write_details};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::kit::{Textarea, TextareaState};
use glint_kit::t;
use glint_model::format::plural;
use glint_views::dialogs::{self, Question};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many lines of a value are seen at once, the others by scrolling.
const LINES: usize = 8;

/// All properties were removed, but for those told of.
pub(super) struct Cleared(pub(super) Vec<Failure>);

/// The box a value stands in. What can't be changed has one too, so that it can be selected and copied.
#[derive(Clone)]
enum Field {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl Field {
    fn text(&self, cx: &App) -> SharedString {
        match self {
            Self::Line(input) => input.read(cx).value(),
            Self::Lines(input) => input.read(cx).value(),
        }
    }
}

/// A property of the files, and the box with its value.
struct Row {
    detail: Detail,
    name: SharedString,
    field: Field,
    /// What the box held for the value in the files. A box of one line leaves line breaks out.
    given: SharedString,
}

impl Row {
    fn new(detail: Detail, window: &mut Window, cx: &mut Context<DetailsPage>) -> Self {
        let text = given(&detail);
        let hint = if detail.value == Value::Several {
            t!("(multiple values)")
        } else {
            SharedString::default()
        };
        let field = if detail.editable && !detail.lines {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text));
            cx.subscribe(&input, |_, _, event: &InputEvent, cx| match event {
                InputEvent::PressEnter { .. } => cx.emit(Entered),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
            .detach();
            Field::Line(input)
        } else {
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, LINES)
                    .placeholder(hint)
                    .default_value(text)
            });
            cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
            Field::Lines(input)
        };
        Self {
            name: name_of(&detail),
            given: field.text(cx),
            detail,
            field,
        }
    }

    /// What was typed, where it is something else than before.
    fn change(&self, cx: &App) -> Option<Change> {
        if !self.detail.editable {
            return None;
        }
        let typed = self.field.text(cx);
        let typed = typed.trim();
        // As Windows' own window writes lines.
        let changed = typed != self.given.trim();
        changed.then(|| {
            let text = (!typed.is_empty()).then(|| typed.replace('\n', "\r\n"));
            (self.detail.key, self.name.clone(), text)
        })
    }

    fn view(&self, p: &FilesPalette) -> AnyElement {
        let (value, height) = match &self.field {
            Field::Line(input) => {
                let value = Input::new(input).aria_label(self.name.clone());
                (value.into_any_element(), parts::BOX)
            }
            Field::Lines(input) => {
                let value = Textarea::new(input)
                    .aria_label(self.name.clone())
                    .readonly(!self.detail.editable)
                    .appearance(self.detail.editable);
                (value.into_any_element(), parts::GROWING_BOX)
            }
        };
        boxed_line(self.detail.key, self.name.clone(), value, height, p)
    }
}

/// The text that stands in the box of `detail` at first.
fn given(detail: &Detail) -> SharedString {
    match &detail.value {
        Value::One(state) if detail.key == "System.FilePlaceholderStatus" => sync_state(state),
        Value::One(text) => text.replace("\r\n", "\n").replace('\r', "\n").into(),
        Value::None | Value::Several => SharedString::default(),
    }
}

/// What the number `state` says of a file that is kept in the cloud (`PLACEHOLDER_STATES`). One that is only there has
/// no details.
fn sync_state(state: &str) -> SharedString {
    /// All of it is here.
    const FULL: u32 = 2;
    match state.parse::<u32>() {
        Ok(state) if state & FULL != 0 => t!("Available offline"),
        _ => t!("Available when online"),
    }
}

/// What people call `detail`: as Windows does, where it has a name for it.
fn name_of(detail: &Detail) -> SharedString {
    if !detail.label.is_empty() {
        return detail.label.clone().into();
    }
    match detail.key {
        "System.ParsingPath" => t!("Item path"),
        "System.RatingText" => t!("Rating"),
        "System.Audio.Compression" | "System.Image.CompressionText" | "System.Video.Compression" => t!("Compression"),
        "System.Music.DisplayArtist" => t!("Artist"),
        "System.GPS.LongitudeDecimal" => t!("Longitude"),
        "System.GPS.LatitudeDecimal" => t!("Latitude"),
        "System.FilePlaceholderStatus" => t!("Sync status"),
        other => other.into(),
    }
}

/// The word and the title of `section`.
pub(crate) fn title_of(section: Section) -> (&'static str, SharedString) {
    match section {
        Section::General => ("details-general", t!("General")),
        Section::Description => ("details-description", t!("Description")),
        Section::Media => ("details-media", t!("Media")),
        Section::Audio => ("details-audio", t!("Audio")),
        Section::Image => ("details-image", t!("Image")),
        Section::Video => ("details-video", t!("Video")),
        Section::Document => ("details-document", t!("Document")),
        Section::Storage => ("details-storage", t!("Storage")),
    }
}

enum State {
    /// Nobody has opened the page yet, or the files have other names since.
    Closed,
    Reading,
    /// The properties are being removed.
    Clearing,
    Failed(SharedString),
    Read(Vec<Row>),
}

pub(super) struct DetailsPage {
    paths: Vec<PathBuf>,
    readers: Entity<Readers>,
    state: State,
    folded: Vec<Section>,
    /// Set once nobody wants what is being read any more.
    stop: Arc<AtomicBool>,
    /// Whether the last save failed by what may have passed since.
    held: bool,
}

impl DetailsPage {
    pub(super) fn new(paths: Vec<PathBuf>, readers: Entity<Readers>) -> Self {
        Self {
            paths,
            readers,
            state: State::Closed,
            folded: Vec::new(),
            stop: Arc::default(),
            held: false,
        }
    }

    /// The box `key` is typed in.
    #[cfg(test)]
    pub(super) fn input(&self, key: &str) -> Option<Entity<InputState>> {
        self.rows().iter().find_map(|row| match &row.field {
            Field::Line(input) if row.detail.key == key => Some(input.clone()),
            _ => None,
        })
    }

    /// What stands beside the name of each property.
    #[cfg(test)]
    pub(super) fn values(&self, cx: &App) -> Vec<(&'static str, SharedString)> {
        self.rows()
            .iter()
            .map(|row| (row.detail.key, row.field.text(cx)))
            .collect()
    }

    fn rows(&self) -> &[Row] {
        match &self.state {
            State::Read(rows) => rows,
            _ => &[],
        }
    }

    /// Reads them, alone: whether they can be written is seen by opening the files for that.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = State::Reading;
        let stop = self.stop.clone();
        let turn = Readers::turn(&self.readers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let turn = turn.await;
            // They may have been renamed in a turn before.
            let Ok(paths) = this.update(cx, |this, _| this.paths.clone()) else {
                return;
            };
            let read = cx.background_spawn(async move { details(&paths, &stop) }).await;
            this.update_in(cx, |this, window, cx| {
                this.state = match read {
                    Ok(found) if found.is_empty() => State::Failed(t!("Details aren't available for online files")),
                    Ok(found) => State::Read(found.into_iter().map(|one| Row::new(one, window, cx)).collect()),
                    Err(error) => State::Failed(reason(&error)),
                };
                cx.notify();
            })
            .ok();
            cx.update(|_, cx| turn.end(cx)).ok();
        })
        .detach();
    }

    fn turn(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.folded.contains(&section) {
            self.folded.retain(|folded| *folded != section);
        } else {
            self.folded.push(section);
        }
        cx.notify();
    }

    /// Has the page read again when it is drawn, unless something was typed: that is worth more.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        if !self.is_changed(cx) && matches!(self.state, State::Read(_)) {
            self.state = State::Closed;
            cx.notify();
        }
    }

    /// What was typed.
    fn changes(&self, cx: &App) -> Vec<Change> {
        self.rows().iter().filter_map(|row| row.change(cx)).collect()
    }

    /// What there is that can be removed.
    fn removable(&self) -> Vec<Change> {
        let all: Vec<Detail> = self.rows().iter().map(|row| row.detail.clone()).collect();
        let keys = clearable(&all);
        self.rows()
            .iter()
            .filter(|row| keys.contains(&row.detail.key))
            .map(|row| (row.detail.key, row.name.clone(), None))
            .collect()
    }

    fn ask_to_clear(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let files = plural(self.paths.len(), "file");
        dialogs::confirm(
            window,
            cx,
            t!("Clear all properties"),
            t!(
                "Some properties may contain personal information. They are removed from {files} at once, and Undo doesn't bring them back.",
                files = files
            ),
            t!("Clear"),
            Question::Danger,
            move |_, cx| {
                this.update(cx, Self::clear).ok();
            },
        );
    }

    /// Removes all properties that can be, now.
    fn clear(&mut self, cx: &mut Context<Self>) {
        let changes = self.removable();
        if changes.is_empty() {
            return;
        }
        self.state = State::Clearing;
        cx.notify();
        save_begins(cx);
        let turn = Readers::turn(&self.readers, cx);
        // The page is held until all is written, whatever becomes of its window.
        let this = cx.entity();
        cx.spawn(async move |_, cx| {
            let turn = turn.await;
            let paths = this.update(cx, |this, _| this.paths.clone());
            let failed = cx.background_spawn(async move { write(&paths, &changes) }).await;
            this.update(cx, |this, cx| {
                this.state = State::Closed;
                cx.emit(Cleared(failed.told));
                cx.notify();
            });
            cx.update(|cx| {
                turn.end(cx);
                save_ended(cx);
            });
        })
        .detach();
    }

    /// The button under the sections.
    fn clear_button(&self, cx: &Context<Self>) -> AnyElement {
        Button::new("fg-properties-clear")
            .label(t!("Clear all properties"))
            .disabled(self.removable().is_empty())
            .on_click(cx.listener(|this, _, window, cx| this.ask_to_clear(window, cx)))
            .into_any_element()
    }

    fn sections(&self, p: &FilesPalette, cx: &Context<Self>) -> Vec<AnyElement> {
        self.rows()
            .chunk_by(|one, next| one.detail.section == next.detail.section)
            .filter_map(|rows| {
                let section = rows.first()?.detail.section;
                let this = cx.weak_entity();
                Some(fold(
                    title_of(section),
                    !self.folded.contains(&section),
                    col().gap(px(8.)).children(rows.iter().map(|row| row.view(p))),
                    p,
                    move |_, cx| {
                        this.update(cx, |this, cx| this.turn(section, cx)).ok();
                    },
                ))
            })
            .collect()
    }
}

/// A property, what it is called, and what is to stand there: nothing, to remove it.
type Change = (&'static str, SharedString, Option<String>);

/// What became of writing.
#[derive(Default)]
struct Failed {
    told: Vec<Failure>,
    /// Whether it was a file that couldn't be written, and not something typed that fits nowhere.
    held: bool,
}

/// Writes `changes` to every file of `paths`, and says what couldn't be.
fn write(paths: &[PathBuf], changes: &[Change]) -> Failed {
    let plain: Vec<_> = changes.iter().map(|(key, _, text)| (*key, text.clone())).collect();
    let mut all = Failed::default();
    for path in paths {
        let failed = write_details(path, &plain);
        let misfits: Vec<&'static str> = failed
            .iter()
            .filter(|(_, error)| error.kind() == io::ErrorKind::InvalidInput)
            .map(|(key, _)| *key)
            .collect();
        if !misfits.is_empty() {
            // It fits none of the others either, and none was written to.
            let of = |key| {
                changes
                    .iter()
                    .find(|(of, ..)| *of == key)
                    .map(|(_, name, _)| name.clone())
            };
            all.told = misfits
                .into_iter()
                .map(|key| Failure {
                    what: of(key).unwrap_or_else(|| key.into()),
                    reason: t!("This doesn't fit here"),
                })
                .collect();
            return all;
        }
        // One of them is enough to say why the file couldn't be written.
        if let Some((_, error)) = failed.first() {
            all.held = true;
            all.told.push(Failure {
                what: name(path),
                reason: reason(error),
            });
        }
    }
    all
}

fn name(path: &Path) -> SharedString {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .display()
        .to_string()
        .into()
}

impl EventEmitter<Entered> for DetailsPage {}
impl EventEmitter<Cleared> for DetailsPage {}

impl Drop for DetailsPage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl PageView for DetailsPage {
    fn is_changed(&self, cx: &App) -> bool {
        self.rows().iter().any(|row| row.change(cx).is_some())
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        self.held = false;
        let changes = self.changes(cx);
        let (paths, written) = (self.paths.clone(), changes.clone());
        let writing = cx.background_spawn(async move { write(&paths, &written) });
        cx.spawn(async move |this, cx| {
            let failed = writing.await;
            if !failed.told.is_empty() {
                this.update(cx, |this, _| this.held = failed.held).ok();
                return Err(failed.told);
            }
            this.update(cx, |this, cx| {
                if let State::Read(rows) = &mut this.state {
                    for (key, _, text) in changes {
                        if let Some(row) = rows.iter_mut().find(|row| row.detail.key == key) {
                            row.detail.value = text.map_or(Value::None, Value::One);
                            row.given = given(&row.detail);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
            Ok(())
        })
    }

    fn is_writing(&self) -> bool {
        matches!(self.state, State::Clearing)
    }

    fn written(&mut self, cx: &mut Context<Self>) {
        self.read_again(cx);
    }

    fn may_try_again(&self) -> bool {
        self.held
    }

    fn moved(&mut self, to: &[PathBuf], cx: &mut Context<Self>) {
        self.paths = to.to_vec();
        // The name and the path are among what it shows.
        self.read_again(cx);
    }
}

impl Render for DetailsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.read(window, cx);
        }
        let p = palette(cx);
        let told = |id: &'static str, role: Role, said: SharedString| {
            let said = div()
                .id(id)
                .role(role)
                .aria_label(said.clone())
                .test_support()
                .text_start()
                .child(said);
            vec![card(&p).p(px(12.)).child(said).into_any_element()]
        };
        let cards = match &self.state {
            State::Closed | State::Reading => told("fg-properties-details-busy", Role::Status, t!("Loading…")),
            State::Clearing => told(
                "fg-properties-details-busy",
                Role::Status,
                t!("Removing the properties…"),
            ),
            State::Failed(reason) => told("fg-properties-details-failed", Role::Alert, reason.clone()),
            State::Read(rows) => {
                let mut cards = self.sections(&p, cx);
                if rows.iter().any(|row| row.detail.editable) {
                    cards.push(self.clear_button(cx));
                }
                cards
            }
        };
        parts::page("fg-properties-details", t!("Details"), cards)
    }
}
