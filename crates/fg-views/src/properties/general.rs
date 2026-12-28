//! The page "General" (`Views/Properties/GeneralPage.xaml`): what the item is, where it is, how big, how old, and its
//! attributes.

mod cover;
mod unpacked;

use self::cover::NewCover;
use self::unpacked::Unpacked;
use super::parts::{self, card, divider, fold, in_full, text_line};
use super::readers::{Readers, Reading};
use super::{Asks, Failure, PageView, Saved, SharedHost, reason};
use crate::check_box::check_box;
use crate::sidebar::id_of;
use fg_properties::{
    About, COMPRESSED, Combined, Cover, Flags, Totals, about, combine, count, set_cover, set_flags, unblock,
};
use fg_theme::{FilesPalette, palette};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use glint_model::entries::{FileEntry, attr};
use glint_model::file_types::kind_of;
use glint_model::format::{format_full_date, plural, plural_sentence};
use glint_model::habits::habits;
use glint_model::paths::changes_extension;
use glint_views::components::file_grid::thumbnail::{self, Look, Thumbnails, Want};
use glint_views::components::preview;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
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
    pub(super) about: Arc<[About]>,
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

/// Enter was pressed in the name: all is to be saved.
pub(super) struct Entered;

/// An attribute with a box of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Flag {
    ReadOnly,
    Hidden,
    Compressed,
}

impl Flag {
    const ALL: [Self; 3] = [Self::ReadOnly, Self::Hidden, Self::Compressed];

    fn key(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Hidden => "hidden",
            Self::Compressed => "compressed",
        }
    }

    fn name(self) -> SharedString {
        match self {
            Self::ReadOnly => t!("Read-only"),
            Self::Hidden => t!("Hidden"),
            Self::Compressed => t!("Compress contents"),
        }
    }

    /// Whether `item` has it.
    fn of(self, item: &About) -> bool {
        let bit = match self {
            Self::ReadOnly => attr::READONLY,
            Self::Hidden => attr::HIDDEN,
            Self::Compressed => COMPRESSED,
        };
        item.attributes & bit != 0
    }

    /// Whether all of the items are, or none is. None where they differ.
    fn common(self, items: &Combined) -> Option<bool> {
        match self {
            Self::ReadOnly => items.read_only,
            Self::Hidden => items.hidden,
            Self::Compressed => items.compressed,
        }
    }

    /// What is asked of it in `flags`.
    fn asked(self, flags: &mut Flags) -> &mut Option<bool> {
        match self {
            Self::ReadOnly => &mut flags.read_only,
            Self::Hidden => &mut flags.hidden,
            Self::Compressed => &mut flags.compressed,
        }
    }
}

/// The name in its box.
struct Name {
    input: Entity<InputState>,
    /// What was in it when it was last saved.
    saved: String,
    _heard: Subscription,
}

/// How far the count of what is in the folders is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Counting {
    /// It is done, or there is no folder.
    Done,
    /// It begins once nobody has the items alone.
    Due,
    Running,
}

pub(super) struct GeneralPage {
    state: State,
    /// What the items have in common.
    combined: Combined,
    name: Option<Name>,
    /// The attributes that were pressed and aren't saved.
    wanted: Flags,
    /// Whether the mark of a download is to go.
    unblock: bool,
    /// The cover that was chosen and isn't saved.
    cover: Option<NewCover>,
    /// Asks for one, and reads it.
    choosing: Option<Task<()>>,
    /// Why the last one that was chosen isn't taken.
    refused: Option<SharedString>,
    /// What is in the folders among the items, as far as it is counted.
    totals: Totals,
    counting: Counting,
    /// How big an archive is unpacked.
    unpacked: Unpacked,
    /// Whether what is known of the items has to be read again once nobody has them alone.
    to_read: bool,
    readers: Entity<Readers>,
    folded: Vec<Part>,
    thumbnails: Entity<Thumbnails>,
    host: SharedHost,
    _subscriptions: [Subscription; 3],
}

impl GeneralPage {
    pub(super) fn new(host: SharedHost, readers: Entity<Readers>, cx: &mut Context<Self>) -> Self {
        let thumbnails = thumbnail::thumbnails(cx);
        let (service, viewer) = (thumbnails.clone(), cx.entity_id());
        let subscriptions = [
            cx.observe(&thumbnails, |_, _, cx| cx.notify()),
            cx.observe(&readers, |this, _, cx| this.catch_up(cx)),
            cx.on_release(move |_, cx| {
                service.update(cx, |thumbnails, cx| thumbnails.release(viewer, cx));
            }),
        ];
        Self {
            state: State::Reading,
            combined: Combined::default(),
            name: None,
            wanted: Flags::default(),
            unblock: false,
            cover: None,
            choosing: None,
            refused: None,
            totals: Totals::default(),
            counting: Counting::Done,
            unpacked: Unpacked::Unknown,
            to_read: false,
            readers,
            folded: Vec::new(),
            thumbnails,
            host,
            _subscriptions: subscriptions,
        }
    }

    /// The items were read.
    pub(super) fn show(&mut self, found: Found, window: &mut Window, cx: &mut Context<Self>) {
        if let [one] = &*found.about {
            self.name = Some(name_box(&one.name, window, cx));
        }
        self.combined = combine(&found.about);
        self.unpack(&found.about, cx);
        self.state = State::Items(found);
        self.count_again(cx);
        cx.notify();
    }

    /// They couldn't be read.
    pub(super) fn fail(&mut self, reason: SharedString, cx: &mut Context<Self>) {
        self.state = State::Failed(reason);
        cx.notify();
    }

    /// The paths of the items, as they are now.
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        match &self.state {
            State::Items(found) => found.about.iter().map(|item| item.path.clone()).collect(),
            State::Reading | State::Failed(_) => Vec::new(),
        }
    }

    /// The name that was typed, where it isn't saved yet.
    fn typed(&self, cx: &App) -> Option<String> {
        let name = self.name.as_ref()?;
        let typed = name.input.read(cx).value();
        (!typed.trim().is_empty() && *typed != name.saved).then(|| typed.to_string())
    }

    /// A press on the box of `flag`, which shows `now`.
    fn press(&mut self, flag: Flag, now: bool, cx: &mut Context<Self>) {
        let has = flag.common(&self.combined);
        *flag.asked(&mut self.wanted) = Some(now).filter(|now| has != Some(*now));
        cx.notify();
    }

    /// The items were written to: they are what they are now.
    fn wrote(&mut self, about: Arc<[About]>, cx: &mut Context<Self>) {
        self.combined = combine(&about);
        self.unblock &= self.combined.downloaded > 0;
        if let State::Items(found) = &mut self.state {
            // Its picture is asked for by its date and size.
            if let (Some(entry), Some(first)) = (&mut found.entry, about.first()) {
                entry.modified = since_epoch(first.modified);
                entry.size = first.size;
            }
            found.about = about;
        }
        for flag in Flag::ALL {
            let has = flag.common(&self.combined);
            let asked = flag.asked(&mut self.wanted);
            if has.is_some() && *asked == has {
                *asked = None;
            }
        }
        cx.notify();
    }

    /// The item has the name that was typed and the path `to`.
    fn renamed(&mut self, typed: String, to: PathBuf, cx: &mut Context<Self>) {
        if let Some(name) = &mut self.name {
            name.saved = typed;
        }
        if let State::Items(found) = &mut self.state
            && let [one] = Arc::make_mut(&mut found.about)
        {
            let name = if one.library.is_some() {
                to.file_stem()
            } else {
                to.file_name()
            };
            one.name = name.unwrap_or_default().display().to_string();
            one.path.clone_from(&to);
            if let Some(entry) = &mut found.entry {
                entry.path = to;
            }
        }
        cx.notify();
    }

    /// Whether the name and the size are there to be seen.
    pub(super) fn is_ready(&self) -> bool {
        !matches!(self.state, State::Reading)
    }

    /// The box the name is typed in.
    #[cfg(test)]
    pub(super) fn name_input(&self) -> Option<Entity<InputState>> {
        self.name.as_ref().map(|name| name.input.clone())
    }

    /// Has what is in the folders counted, where there are any.
    fn count_again(&mut self, cx: &mut Context<Self>) {
        let State::Items(found) = &self.state else { return };
        let folders = holds_others(&found.about);
        self.counting = if folders { Counting::Due } else { Counting::Done };
        self.catch_up(cx);
    }

    /// Reads and counts what is due, once nobody has the items alone.
    fn catch_up(&mut self, cx: &mut Context<Self>) {
        if self.to_read
            && let State::Items(found) = &self.state
            && let Some(reading) = self.readers.update(cx, |readers, _| readers.begin())
        {
            self.to_read = false;
            let items = found.about.clone();
            let read = cx.background_spawn(async move {
                let stop = reading.stop.clone();
                let mut now = Vec::with_capacity(items.len());
                for item in &*items {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    // One that is gone stays as it was.
                    now.push(about(&item.path).unwrap_or_else(|_| item.clone()));
                }
                Some(Arc::<[About]>::from(now))
            });
            cx.spawn(async move |this, cx| {
                let read = read.await;
                this.update(cx, |this, cx| {
                    if let Some(now) = read {
                        this.wrote(now, cx);
                    } else {
                        this.to_read = true;
                        this.catch_up(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        if self.counting == Counting::Due
            && let Some(reading) = self.readers.update(cx, |readers, _| readers.begin())
        {
            self.counting = Counting::Running;
            self.count(reading, cx);
        }
    }

    /// Counts what is in the folders, shown as it goes on.
    fn count(&mut self, reading: Reading, cx: &mut Context<Self>) {
        let State::Items(found) = &self.state else { return };
        let paths = places(&found.about);
        let (says, heard) = async_channel::unbounded();
        let counted = cx.background_spawn(async move {
            count(&paths, &reading.stop, &|totals| {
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
            let counted = counted.await;
            this.update(cx, |this, cx| {
                if let Some(totals) = counted {
                    this.totals = totals;
                    this.counting = Counting::Done;
                    cx.notify();
                } else {
                    this.counting = Counting::Due;
                    this.catch_up(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Writes `writes` to all items, and answers with what couldn't be.
    fn write(&self, writes: Vec<Write>, cx: &mut Context<Self>) -> Task<Vec<Failure>> {
        let State::Items(found) = &self.state else {
            return Task::ready(Vec::new());
        };
        if writes.is_empty() {
            return Task::ready(Vec::new());
        }
        let items = found.about.clone();
        let cover = writes.iter().find_map(|write| match write {
            Write::Cover(cover) => Some(cover.clone()),
            Write::Flag(..) | Write::Unblock => None,
        });
        // The menu's "Unblock" forgets the same.
        let unblocks = writes.iter().any(|write| matches!(write, Write::Unblock));
        let unblocked: Vec<PathBuf> = items
            .iter()
            .filter(|_| unblocks)
            .map(|item| item.path.clone())
            .collect();
        let written = cx.background_spawn(async move { write_all(&items, &writes) });
        cx.spawn(async move |this, cx| {
            let Written {
                now,
                cover_is,
                failures,
            } = written.await;
            if !unblocked.is_empty() {
                cx.update(|cx| preview::unblocked(&unblocked, cx));
            }
            this.update(cx, |this, cx| {
                // Another may have been chosen meanwhile.
                let is = |new: &mut NewCover| cover.is_some_and(|cover| new.is(cover.as_ref()));
                if cover_is {
                    this.cover.take_if(is);
                }
                this.wrote(now, cx);
            })
            .ok();
            failures
        })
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
        let look = self.cover.as_ref().map_or(look, NewCover::look);
        frame(&look, entry, p, cx)
    }

    /// The card at the top: picture, name and type.
    fn overview(&self, found: &Found, p: &FilesPalette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let name = if let Some(name) = &self.name {
            div()
                .id("fg-properties-name")
                .test_support()
                .child(Input::new(&name.input).aria_label(t!("Name")))
        } else {
            let told: SharedString = chosen(&found.about);
            div()
                .id("fg-properties-name")
                .role(Role::Heading)
                .aria_label(told.clone())
                .test_support()
                .text_start()
                .child(told)
        };
        let kind = match &*found.about {
            [one] => one.kind.clone().into(),
            _ => match &self.combined.kind {
                Some(kind) => t!("All of type {kind}", kind = kind.clone()),
                None => t!("Different types"),
            },
        };
        let picture = found.entry.as_ref().map(|entry| {
            let picture = self.picture(entry, p, window, cx);
            div()
                .relative()
                .flex_none()
                .group(cover::GROUP)
                .child(picture)
                .when(cover::take_covers(&found.about), |picture| {
                    picture.child(Self::cover_button(cx))
                })
        });
        card(p)
            .p(px(12.))
            .gap(px(8.))
            .child(
                row_start()
                    .gap(px(12.))
                    .children(picture)
                    .child(div().flex_1().min_w_0().child(name)),
            )
            .children(self.cover_refused())
            .when(!kind.is_empty(), |card| {
                card.child(text_line("kind", t!("Type"), kind, p))
            })
            .into_any_element()
    }

    /// Where it is, how big it is and its dates.
    fn details(&self, found: &Found, p: &FilesPalette) -> Vec<AnyElement> {
        let mut lines = Vec::new();
        let folders = holds_others(&found.about);
        if let [one] = &*found.about
            && let Some(folder) = one.path.parent()
        {
            let place = folder.as_os_str().display().to_string();
            lines.push(text_line("place", t!("Location"), isolate(place), p));
        } else if found.about.len() > 1 {
            let place = match &self.combined.folder {
                Some(folder) => t!("All in {folder}", folder = isolate(folder.display().to_string())),
                None => t!("(multiple values)"),
            };
            lines.push(text_line("place", t!("Location"), place, p));
        }
        if let [one] = &*found.about
            && let Some(target) = &one.leads_to
        {
            let target = isolate(target.display().to_string());
            lines.push(text_line("target", t!("Target"), target, p));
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
        lines.extend(self.unpacked_line(p));
        if let [one] = &*found.about
            && let Some(library) = &one.library
        {
            let locations = plural(library.folders.len(), "location");
            lines.push(text_line("locations", t!("Locations"), locations.into(), p));
        }
        if folders {
            lines.push(self.contents(p));
        }
        if let [one] = &*found.about {
            lines.push(divider(p));
            lines.push(text_line("created", t!("Created"), dated(one.created), p));
            lines.push(text_line("modified", t!("Modified"), dated(one.modified), p));
            lines.push(text_line("accessed", t!("Last accessed"), dated(one.accessed), p));
        }
        lines
    }

    /// The attributes, each with its box.
    fn boxes(&self, found: &Found, p: &FilesPalette, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut lines: Vec<AnyElement> = Flag::ALL
            .into_iter()
            .map(|flag| self.flag_box(flag, found, p, cx))
            .collect();
        if found.about.iter().any(|item| item.folder) {
            lines.push(
                div()
                    .text_start()
                    .text_size(size::XS)
                    .text_color(p.text_secondary)
                    .child(t!("They are the folder's own, and not those of what is in it."))
                    .into_any_element(),
            );
        }
        lines
    }

    /// The box of `flag`. Where the items differ it is empty and says so, until it is pressed.
    fn flag_box(&self, flag: Flag, found: &Found, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let mut wanted = self.wanted;
        let shown = flag.asked(&mut wanted).or_else(|| flag.common(&self.combined));
        let can = flag != Flag::Compressed || found.about.iter().all(|item| item.compressible);
        let this = cx.weak_entity();
        let differ = t!("(multiple values)");
        let said = match shown {
            Some(_) => flag.name(),
            None => format!("{} {differ}", flag.name()).into(),
        };
        row_start()
            .gap(px(8.))
            .child(
                check_box(id_of("fg-properties-flag", flag.key()))
                    .label(flag.name())
                    .accessibility_label(said)
                    .checked(shown == Some(true))
                    .disabled(!can)
                    .on_click(move |on, _, cx| {
                        this.update(cx, |this, cx| this.press(flag, *on, cx)).ok();
                    }),
            )
            .when(shown.is_none(), |row| {
                row.child(div().text_color(p.text_secondary).child(differ))
            })
            .into_any_element()
    }

    /// The first item's name, to say what couldn't be saved.
    fn subject_name(&self) -> String {
        match &self.state {
            State::Items(found) => found.about.first().map(|item| item.name.clone()).unwrap_or_default(),
            State::Reading | State::Failed(_) => String::new(),
        }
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
                    .when(self.counting != Counting::Done, |row| {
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

/// Whether there are files in one of `items`, which have to be counted.
fn holds_others(items: &[About]) -> bool {
    items.iter().any(|item| item.folder || item.library.is_some())
}

/// Where the files of `items` are: those of a library are in its folders.
fn places(items: &[About]) -> Vec<PathBuf> {
    let places = items.iter().flat_map(|item| match &item.library {
        Some(library) => library.folders.clone(),
        None => vec![item.path.clone()],
    });
    places.collect()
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

/// What was chosen: "3 files, 1 folder", without what there is none of.
fn chosen(items: &[About]) -> SharedString {
    let folders = items.iter().filter(|item| item.folder).count();
    let kinds = [(items.len() - folders, "file"), (folders, "folder")];
    let told: Vec<String> = kinds
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, kind)| plural(n, kind))
        .collect();
    told.join(", ").into()
}

/// Why Windows asks before it opens a downloaded file.
fn came_from_elsewhere(items: &[About], downloaded: usize) -> SharedString {
    if items.len() == 1 {
        return t!("This file came from another computer and might be blocked.");
    }
    plural_sentence(
        downloaded,
        "{n} file came from another computer and might be blocked.",
        "{n} files came from another computer and might be blocked.",
        &[],
    )
    .into()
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
pub(super) fn dated(time: SystemTime) -> SharedString {
    format_full_date(since_epoch(time)).into()
}

/// A moment as the lists have it, in milliseconds since 1970.
fn since_epoch(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_millis()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_millis()).map_or(i64::MIN, |ms| -ms),
    }
}

/// A box with `name` in it.
fn name_box(name: &str, window: &mut Window, cx: &mut Context<GeneralPage>) -> Name {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
    let heard = cx.subscribe(&input, |_, _, event: &InputEvent, cx| match event {
        InputEvent::PressEnter { .. } => cx.emit(Entered),
        InputEvent::Change => cx.notify(),
        _ => {}
    });
    Name {
        input,
        saved: name.to_owned(),
        _heard: heard,
    }
}

/// What to write to one item.
#[derive(Clone)]
enum Write {
    Flag(Flag, bool),
    Unblock,
    /// None takes all pictures out.
    Cover(Option<Arc<Cover>>),
}

impl Write {
    /// What is changed, to be told.
    fn name(&self) -> SharedString {
        match self {
            Self::Flag(flag, _) => flag.name(),
            Self::Unblock => t!("Unblock downloaded file"),
            Self::Cover(_) => t!("Album cover"),
        }
    }

    /// Whether `item` needs it.
    fn is_due(&self, item: &About) -> bool {
        match self {
            Self::Flag(flag, on) => flag.of(item) != *on,
            Self::Unblock => item.downloaded,
            Self::Cover(_) => true,
        }
    }

    /// Writes it to `item`.
    ///
    /// # Errors
    ///
    /// When the item is gone, or Windows won't change it.
    fn to(&self, item: &About) -> io::Result<()> {
        match self {
            Self::Flag(flag, on) => {
                let mut flags = Flags::default();
                *flag.asked(&mut flags) = Some(*on);
                set_flags(&item.path, flags)
            }
            Self::Unblock => unblock(&item.path),
            Self::Cover(cover) => set_cover(&item.path, cover.as_deref()),
        }
    }

    /// Why it wasn't written.
    fn why(&self, error: &io::Error) -> SharedString {
        match self {
            Self::Cover(_) => cover::unwritten(error),
            Self::Flag(..) | Self::Unblock => reason(error),
        }
    }
}

/// What became of the items that were written to.
struct Written {
    now: Arc<[About]>,
    /// Whether all of them have the cover they were to have.
    cover_is: bool,
    failures: Vec<Failure>,
}

/// Writes all of `writes` to all of `items`, whatever becomes of one of them.
fn write_all(items: &[About], writes: &[Write]) -> Written {
    let mut failures = Vec::new();
    let mut cover_is = true;
    for item in items {
        for write in writes.iter().filter(|write| write.is_due(item)) {
            if let Err(error) = write.to(item) {
                cover_is &= !matches!(write, Write::Cover(_));
                failures.push(Failure {
                    what: format!("{}, {}", item.name, write.name()).into(),
                    reason: write.why(&error),
                });
            }
        }
    }
    // One that is gone stays as it was.
    let now = items
        .iter()
        .map(|item| about(&item.path).unwrap_or_else(|_| item.clone()))
        .collect();
    Written {
        now,
        cover_is,
        failures,
    }
}

impl EventEmitter<Entered> for GeneralPage {}

impl PageView for GeneralPage {
    fn is_changed(&self, cx: &App) -> bool {
        self.wanted != Flags::default() || self.unblock || self.cover.is_some() || self.typed(cx).is_some()
    }

    /// The attributes and the mark first: they are written by the old name. That nothing may be written to the items is
    /// left to [`protect`](PageView::protect).
    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let mut wanted = self.wanted;
        wanted.read_only = wanted.read_only.filter(|protected| !protected);
        let mut writes: Vec<Write> = Flag::ALL
            .into_iter()
            .filter_map(|flag| flag.asked(&mut wanted).map(|on| Write::Flag(flag, on)))
            .collect();
        writes.extend(self.unblock.then_some(Write::Unblock));
        writes.extend(self.cover.as_ref().map(|new| Write::Cover(new.cover.clone())));
        let typed = self.typed(cx);
        let writing = self.write(writes, cx);
        cx.spawn(async move |this, cx| {
            let mut failures = writing.await;
            if let Some(typed) = typed {
                let renaming = this.update(cx, |this, cx| {
                    let path = this.paths().into_iter().next()?;
                    let host = this.host.clone();
                    // The page shows a library's name without what makes it one.
                    let name = match &this.state {
                        State::Items(found) if found.about.iter().any(|item| item.library.is_some()) => {
                            format!("{typed}.library-ms")
                        }
                        _ => typed.clone(),
                    };
                    Some((this.subject_name(), host.rename(&path, &name, cx)))
                });
                if let Ok(Some((was, renaming))) = renaming {
                    match renaming.await {
                        Ok(to) => {
                            this.update(cx, |this, cx| this.renamed(typed, to, cx)).ok();
                        }
                        Err(why) => failures.push(Failure {
                            what: format!("{was}, {}", t!("Name")).into(),
                            reason: why.into(),
                        }),
                    }
                }
            }
            if failures.is_empty() { Ok(()) } else { Err(failures) }
        })
    }

    /// Another extension may leave a file no program opens. In the lists that is asked too.
    fn question(&self, cx: &App) -> Option<Asks> {
        let State::Items(found) = &self.state else { return None };
        let [item] = &found.about[..] else { return None };
        let is_file = !item.folder && item.library.is_none();
        let typed = self.typed(cx).filter(|_| is_file && habits().warn_extension)?;
        changes_extension(&item.name, &typed).then(|| Asks {
            about: t!("Rename"),
            says: t!(
                "If you change a file name extension, the file might become unusable. Are you sure you want to change it?"
            ),
        })
    }

    /// A name isn't in the items, and that they are to be protected is what is left.
    fn is_unwritten(&self, _: &App) -> bool {
        let mut wanted = self.wanted;
        wanted.read_only = wanted.read_only.filter(|protected| !protected);
        wanted != Flags::default() || self.unblock || self.cover.is_some()
    }

    fn protect(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let protects = self.wanted.read_only == Some(true);
        let writes = protects.then_some(Write::Flag(Flag::ReadOnly, true));
        let writing = self.write(Vec::from_iter(writes), cx);
        cx.spawn(async move |_, _| {
            let failures = writing.await;
            if failures.is_empty() { Ok(()) } else { Err(failures) }
        })
    }

    fn written(&mut self, cx: &mut Context<Self>) {
        self.to_read = true;
        self.count_again(cx);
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
        if self.combined.downloaded > 0 {
            let this = cx.weak_entity();
            let lines = vec![
                div()
                    .text_start()
                    .text_color(p.text_secondary)
                    .child(came_from_elsewhere(&found.about, self.combined.downloaded))
                    .into_any_element(),
                check_box("fg-properties-unblock")
                    .label(t!("Unblock downloaded file"))
                    .checked(self.unblock)
                    .on_click(move |on, _, cx| {
                        this.update(cx, |this, cx| {
                            this.unblock = *on;
                            cx.notify();
                        })
                        .ok();
                    })
                    .into_any_element(),
            ];
            cards.push(self.part(Part::Security, ("security", t!("Security")), lines, &p, cx));
        }
        let boxes = self.boxes(&found, &p, cx);
        cards.push(self.part(Part::Attributes, ("attributes", t!("Attributes")), boxes, &p, cx));
        parts::page("fg-properties-general", t!("General"), cards)
    }
}
