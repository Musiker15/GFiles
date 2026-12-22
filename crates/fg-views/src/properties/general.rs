//! The page "General" (`Views/Properties/GeneralPage.xaml`): what the item is, where it is, how big, how old, and its
//! attributes.

use super::parts::{self, card, divider, fold, text_line};
use super::{PageView, Saved, SharedHost};
use crate::sidebar::id_of;
use fg_properties::{About, Totals, count};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use glint_model::entries::FileEntry;
use glint_model::file_types::kind_of;
use glint_model::format::{format_count, format_full_date, format_size, plural, plural_sentence};
use glint_views::components::file_grid::thumbnail::{self, Look, Thumbnails, Want};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The picture and the frame round it (`GeneralPage.xaml:73-96`).
const PICTURE: f32 = 48.;
const FRAME: Pixels = px(56.);
/// Who asks for the picture.
const LANE: &str = "properties";

/// What was read of the items the window is about.
#[derive(Clone)]
pub(super) struct Found {
    /// What is known of each.
    pub(super) about: Vec<About>,
    /// The first as the lists have it, for its picture.
    pub(super) entry: Option<FileEntry>,
}

/// A part of the page that folds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Details,
    Security,
    Attributes,
}

/// What the page is about, as far as it is known.
enum State {
    Reading,
    Failed(SharedString),
    Items(Found),
}

pub(super) struct GeneralPage {
    state: State,
    /// What is in the folders among the items, as far as it is counted.
    totals: Totals,
    counting: bool,
    /// Set when nobody wants the count any more.
    stop: Arc<AtomicBool>,
    folded: Vec<Part>,
    thumbnails: Entity<Thumbnails>,
    _host: SharedHost,
    _subscriptions: [Subscription; 2],
}

impl Drop for GeneralPage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl GeneralPage {
    pub(super) fn new(host: SharedHost, cx: &mut Context<Self>) -> Self {
        let thumbnails = thumbnail::thumbnails(cx);
        let (service, viewer) = (thumbnails.clone(), cx.entity_id());
        let subscriptions = [
            cx.observe(&thumbnails, |_, _, cx| cx.notify()),
            cx.on_release(move |_, cx| {
                service.update(cx, |thumbnails, cx| thumbnails.release(viewer, cx));
            }),
        ];
        Self {
            state: State::Reading,
            totals: Totals::default(),
            counting: false,
            stop: Arc::new(AtomicBool::new(false)),
            folded: Vec::new(),
            thumbnails,
            _host: host,
            _subscriptions: subscriptions,
        }
    }

    /// The items were read.
    pub(super) fn show(&mut self, found: Found, cx: &mut Context<Self>) {
        if found.about.iter().any(|item| item.folder) {
            self.count(found.about.iter().map(|item| item.path.clone()).collect(), cx);
        }
        self.state = State::Items(found);
        cx.notify();
    }

    /// They couldn't be read.
    pub(super) fn fail(&mut self, reason: SharedString, cx: &mut Context<Self>) {
        self.state = State::Failed(reason);
        cx.notify();
    }

    /// Whether the name and the size are there to be seen.
    pub(super) fn is_ready(&self) -> bool {
        !matches!(self.state, State::Reading)
    }

    /// Set once the count is to stop.
    #[cfg(test)]
    pub(super) fn stop(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Counts what is at `paths`, shown as it goes on.
    fn count(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.counting = true;
        let stop = self.stop.clone();
        let (says, heard) = async_channel::unbounded();
        let counted = cx.background_spawn(async move {
            count(&paths, &stop, &|totals| {
                // Nobody listens any more only once the window is gone.
                says.try_send(totals).ok();
            })
        });
        cx.spawn(async move |this, cx| {
            while let Ok(totals) = heard.recv().await {
                let told = this.update(cx, |this, cx| {
                    this.totals = totals;
                    cx.notify();
                });
                if told.is_err() {
                    return;
                }
            }
            let Some(totals) = counted.await else { return };
            this.update(cx, |this, cx| {
                this.totals = totals;
                this.counting = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn turn(&mut self, part: Part, cx: &mut Context<Self>) {
        if self.folded.contains(&part) {
            self.folded.retain(|folded| *folded != part);
        } else {
            self.folded.push(part);
        }
        cx.notify();
    }

    fn part(
        &self,
        part: Part,
        (key, title): (&str, SharedString),
        lines: Vec<AnyElement>,
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let this = cx.weak_entity();
        fold(
            (key, title),
            !self.folded.contains(&part),
            col().gap(px(8.)).children(lines),
            p,
            move |_, cx| {
                this.update(cx, |this, cx| this.turn(part, cx)).ok();
            },
        )
    }

    /// The first item's picture, in its frame.
    fn picture(&self, entry: &FileEntry, p: &FilesPalette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let wants = Vec::from_iter(Want::for_entry(entry, PICTURE, scale));
        let viewer = cx.entity_id();
        let look = self.thumbnails.update(cx, |thumbnails, cx| {
            thumbnails.show(viewer, LANE, wants, cx);
            thumbnails.look(entry, PICTURE, scale)
        });
        frame(&look, entry, p, cx)
    }

    /// The card at the top: picture, name and type.
    fn overview(&self, found: &Found, p: &FilesPalette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name: SharedString = match found.about.as_slice() {
            [one] => one.name.clone().into(),
            several => plural(several.len(), "item").into(),
        };
        let kind = match found.about.as_slice() {
            [one] => one.kind.clone().into(),
            _ => SharedString::default(),
        };
        let picture = found.entry.as_ref().map(|entry| self.picture(entry, p, window, cx));
        card(p)
            .p(px(12.))
            .gap(px(8.))
            .child(
                row_start().gap(px(12.)).children(picture).child(
                    div()
                        .id("fg-properties-name")
                        .role(Role::Heading)
                        .aria_label(name.clone())
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .text_start()
                        .text_size(size::SM)
                        .child(name),
                ),
            )
            .when(!kind.is_empty(), |card| {
                card.child(text_line("kind", t!("Type"), kind, p))
            })
            .into_any_element()
    }

    /// Where it is, how big it is and its dates.
    fn details(&self, found: &Found, p: &FilesPalette) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        let folders = found.about.iter().any(|item| item.folder);
        if let [one] = found.about.as_slice()
            && let Some(folder) = one.path.parent()
        {
            let place = folder.as_os_str().display().to_string();
            lines.push(text_line("place", t!("Location"), isolate(place), p));
        }
        let (bytes, on_disk) = if folders {
            (self.totals.size, Some(self.totals.on_disk))
        } else {
            let on_disk = found.about.iter().map(|item| item.on_disk).sum();
            (found.about.iter().map(|item| item.size).sum(), on_disk)
        };
        lines.push(text_line("size", t!("Size"), in_full(bytes), p));
        if let Some(on_disk) = on_disk {
            lines.push(text_line("size-on-disk", t!("Size on disk"), in_full(on_disk), p));
        }
        if folders {
            lines.push(self.contents(p));
        }
        if let [one] = found.about.as_slice() {
            lines.push(divider(p));
            lines.push(text_line("created", t!("Created"), dated(one.created), p));
            lines.push(text_line("modified", t!("Modified"), dated(one.modified), p));
            lines.push(text_line("accessed", t!("Last accessed"), dated(one.accessed), p));
        }
        lines
    }

    /// How much is in the folders, counted while it is looked at.
    fn contents(&self, p: &FilesPalette) -> AnyElement {
        let said = files_and_folders(self.totals);
        let unread = usize::try_from(self.totals.unread).unwrap_or(usize::MAX);
        let text = SharedString::from(format!("{}: {said}", t!("Contents")));
        let value = col()
            .child(
                row_start()
                    .gap(px(8.))
                    .child(
                        div()
                            .id(id_of("fg-properties-value", "contents"))
                            .role(Role::Label)
                            .aria_label(text)
                            .test_support()
                            .child(said),
                    )
                    .when(self.counting, |row| {
                        row.child(
                            div()
                                .id("fg-properties-counting")
                                .test_support()
                                .child(Spinner::new().xsmall()),
                        )
                    }),
            )
            .when(unread > 0, |col| {
                let told: SharedString = plural_sentence(
                    unread,
                    "{n} folder couldn't be read",
                    "{n} folders couldn't be read",
                    &[],
                )
                .into();
                col.child(
                    div()
                        .id("fg-properties-unread")
                        .role(Role::Label)
                        .aria_label(told.clone())
                        .test_support()
                        .text_size(size::XS)
                        .text_color(p.text_secondary)
                        .child(told),
                )
            });
        parts::line("contents", t!("Contents"), value, p)
    }
}

/// `look` in the frame Files has round it.
fn frame(look: &Look, entry: &FileEntry, p: &FilesPalette, cx: &App) -> AnyElement {
    row()
        .size(FRAME)
        .flex_none()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(p.card_stroke)
        .child(thumbnail::thumbnail_square(
            look,
            kind_of(entry),
            PICTURE,
            PICTURE,
            false,
            cx,
        ))
        .into_any_element()
}

/// A size as it is read and to the byte: "4.2 MB (4,404,019 bytes)".
fn in_full(bytes: u64) -> SharedString {
    let whole = usize::try_from(bytes).unwrap_or(usize::MAX);
    if bytes < 1024 {
        return plural(whole, "byte").into();
    }
    t!(
        "{size} ({bytes} bytes)",
        size = format_size(bytes),
        bytes = format_count(whole)
    )
}

/// "1,204 files, 96 folders".
fn files_and_folders(totals: Totals) -> SharedString {
    let whole = |n| usize::try_from(n).unwrap_or(usize::MAX);
    format!(
        "{}, {}",
        plural(whole(totals.files), "file"),
        plural(whole(totals.folders), "folder")
    )
    .into()
}

/// A moment with its day and time in full.
fn dated(time: SystemTime) -> SharedString {
    let ms = match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |ms| -ms),
    };
    format_full_date(ms).into()
}

/// The attributes, each with its bit.
fn attributes(about: &About) -> [(&'static str, SharedString, bool); 3] {
    use glint_model::entries::attr;
    let has = |bit| about.attributes & bit != 0;
    [
        ("read-only", t!("Read-only"), has(attr::READONLY)),
        ("hidden", t!("Hidden"), has(attr::HIDDEN)),
        ("compressed", t!("Compress contents"), has(fg_properties::COMPRESSED)),
    ]
}

impl PageView for GeneralPage {
    fn is_changed(&self, _: &App) -> bool {
        false
    }

    fn save(&mut self, _: &mut Context<Self>) -> Task<Saved> {
        Task::ready(Ok(()))
    }
}

impl Render for GeneralPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let found = match &self.state {
            State::Items(found) => found.clone(),
            State::Reading => return parts::page("fg-properties-general", t!("General"), []),
            State::Failed(reason) => {
                let said = div()
                    .id("fg-properties-unreadable")
                    .role(Role::Alert)
                    .aria_label(reason.clone())
                    .test_support()
                    .text_start()
                    .child(reason.clone());
                let card = card(&p).p(px(12.)).child(said).into_any_element();
                return parts::page("fg-properties-general", t!("General"), [card]);
            }
        };
        let mut cards = vec![
            self.overview(&found, &p, window, cx),
            self.part(
                Part::Details,
                ("details", t!("More details")),
                self.details(&found, &p),
                &p,
                cx,
            ),
        ];
        if found.about.iter().any(|item| item.downloaded) {
            let told = div()
                .text_start()
                .child(t!("This file came from another computer and might be blocked."))
                .into_any_element();
            cards.push(self.part(Part::Security, ("security", t!("Security")), vec![told], &p, cx));
        }
        if let [one] = found.about.as_slice() {
            let boxes = attributes(one)
                .into_iter()
                .map(|(key, name, on)| {
                    Checkbox::new(id_of("fg-properties-flag", key))
                        .label(name)
                        .checked(on)
                        .disabled(true)
                        .into_any_element()
                })
                .collect();
            cards.push(self.part(Part::Attributes, ("attributes", t!("Attributes")), boxes, &p, cx));
        }
        parts::page("fg-properties-general", t!("General"), cards)
    }
}
