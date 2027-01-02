//! The Quick Search window: the shortcut's and the tray's search.
//!
//! Names on every drive as you type, from the instant search index where it runs (fd where it doesn't). Enter opens,
//! Alt+Enter shows the item in Glint ([`QuickSearchEvent::Reveal`]), Esc or a click elsewhere puts it away. Before
//! anything is typed it offers the folders used most. Before the files it lists what the app offers ([`offers`]), if it
//! does. [`QuickSearch`] is a GPUI view in a window of its own (`window`);
//! a [`Source`] finds, opens and drags (core in the app, a fake in tests); `search` has the words and the ranking.
//! Start-up calls [`init`], then [`warm`]; the shortcut and tray call [`toggle`]. Its keys are bound in the context
//! `QuickSearch > Input`, not in `actions::BINDINGS`.

use crate::kit::prelude::*;
use crate::{clipboard, core_bridge, persistence, state, t, theme};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::plain::{Plain, plain_query_with};
use glint_model::rank::Visit;
use offers::{Offer, OfferEnter, offered};
use search::{USED_FOLDERS, folder_entry, used_folders, words_of};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

pub mod offers;
mod rows;
pub mod search;
pub mod source;
mod window;

#[cfg(test)]
mod tests;

pub use source::{CoreSource, Found, Options, Source};
pub use window::{close, init, is_quick_window, is_shown, toggle, warm};

/// How long after the last key a search starts when files have to be walked for it: a walk is worth starting only once
/// the typing rests.
const DEBOUNCE: Duration = Duration::from_millis(120);

/// How long after the last key a search starts. Once the index has answered a search here (`instant`), the
/// results follow the keys: it answers in milliseconds, so only the first letters wait, whose results the next
/// letter would throw away.
fn pause_for(text: &str, instant: bool) -> Duration {
    if !instant {
        return DEBOUNCE;
    }
    Duration::from_millis(match text.chars().count() {
        0 | 1 => 100,
        2 => 60,
        _ => 20,
    })
}
/// How long "Copied path" stays in the footer.
const COPIED_FOR: Duration = Duration::from_millis(1400);
/// How far the pointer moves with the button down on a result before it is dragged out, in pixels.
const DRAG_AFTER: f32 = 6.;
/// The query's text size, larger than any in the type scale (`theme::size` stops at `SM`).
const LG: Rems = rems(1.125);

actions!(
    glint_quick_search,
    [
        /// Down: the next result.
        NextResult,
        /// Up: the previous result.
        PreviousResult,
        /// Enter: open the highlighted result (a folder: in Glint, or in the dialog Quick Search was summoned over).
        OpenResult,
        /// Ctrl+Shift+Enter: start the highlighted program as administrator.
        OpenElevated,
        /// Alt+Enter: show the highlighted result in Glint.
        ShowInGlint,
        /// Ctrl+C with nothing selected in the box: copy the highlighted result's path.
        CopyPath,
        /// Tab: take the filters read from plain words into the box.
        TakeFilters,
        /// Escape: put the window away.
        Dismiss,
    ]
);

/// Marks that the keys are bound in this app.
struct Bound;

impl Global for Bound {}

/// Binds the keys, once per app.
pub(crate) fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let field = "QuickSearch > Input";
    cx.bind_keys([
        KeyBinding::new("down", NextResult, Some(field)),
        KeyBinding::new("up", PreviousResult, Some(field)),
        KeyBinding::new("enter", OpenResult, Some(field)),
        KeyBinding::new("ctrl-shift-enter", OpenElevated, Some(field)),
        KeyBinding::new("alt-enter", ShowInGlint, Some(field)),
        KeyBinding::new("ctrl-c", CopyPath, Some(field)),
        KeyBinding::new("tab", TakeFilters, Some(field)),
        KeyBinding::new("escape", Dismiss, Some(field)),
    ]);
}

/// What the window asks of the rest of Glint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickSearchEvent {
    /// Put the window away. The window's plumbing does it; nothing else needs to.
    Hide,
    /// Show `path` in Glint: a folder (`dir`) opens in a new tab; a file's folder opens with the file selected. The
    /// window has been put away. Heard through the hub [`init`] returns.
    Reveal { path: PathBuf, dir: bool },
}

/// A press on a result that may become a drag out of the window.
struct Drag {
    origin: Point<Pixels>,
    path: PathBuf,
    started: bool,
}

/// How the last search ended, as the window says it.
#[derive(Clone, Debug, Default, PartialEq)]
enum Outcome {
    /// Nothing to say: nothing was asked, or the search hasn't ended.
    #[default]
    Unsaid,
    /// It ended: who answered, how many it found and how long it took, as a line.
    Finished(SharedString),
    /// It failed, or the query was refused, with why. What it found before failing stays listed under this.
    Failed(SharedString),
}

/// What the search in flight has said so far.
#[derive(Default)]
struct Heard {
    /// Who answers it.
    engine: Option<glint_core::find::Engine>,
    /// It sent results: those listed are its own, not an earlier search's.
    results: bool,
    /// The drives that aren't connected and that it found something on.
    away: Vec<glint_core::find::AwayDrive>,
}

/// How a result is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// As usual.
    Plainly,
    /// Shown in Glint.
    InGlint,
    /// As administrator.
    Elevated,
}

/// What a row has, by which it is found again when there are others before it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    /// What the app offers, by its key.
    Offer(SharedString),
    File(PathBuf),
}

/// Whether `entry` is a program that can run as administrator.
fn is_program(entry: &FileEntry) -> bool {
    !entry.dir && ["exe", "bat", "cmd", "msi", "com"].contains(&entry.ext())
}

/// How the searches are going.
#[derive(Clone, Copy, Default)]
struct Progress {
    /// A search is running.
    busy: bool,
    /// The last search was answered by the index alone: the next one needn't wait for the typing to rest.
    instant: bool,
    /// The files listed are those of the text in the box, not of the one before.
    answered: bool,
}

/// The Quick Search window's content.
pub struct QuickSearch {
    source: Rc<dyn Source>,
    input: Entity<InputState>,
    /// The text in the box as last read, to tell a change from a repeat.
    query: String,
    /// Filters read from plain words ("photos from 2024"), offered under the box: Tab takes them.
    plain: Option<Plain>,
    /// Summoned over an Open or Save As dialog: a folder chosen goes there.
    over_dialog: bool,
    /// What the app offers for the query, which is listed before the files.
    offers: Vec<Offer>,
    /// How many of them were worked out. They are the first.
    worked_out: usize,
    /// The best results of the current query, best first.
    found: Vec<FileEntry>,
    /// The folders used most, shown before anything is typed.
    recent: Vec<FileEntry>,
    /// The drives searched, read when summoned.
    roots: Vec<String>,
    outcome: Outcome,
    progress: Progress,
    active: usize,
    copied: bool,
    /// Numbers the searches, so an answer to an older one is dropped.
    serial: u64,
    search: Option<Task<()>>,
    sum: Option<Task<()>>,
    copied_timer: Option<Task<()>>,
    scroll: UniformListScrollHandle,
    drag: Option<Drag>,
    /// The window has been the active one since it was last shown: losing that puts it away.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<QuickSearchEvent> for QuickSearch {}

impl QuickSearch {
    /// The view, asking glint-core.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let source: Rc<dyn Source> = Rc::new(CoreSource::new(cx.global::<core_bridge::Core>().app.clone()));
        Self::with_source(source, window, cx)
    }

    /// The view, asking `source` (tests give a fake).
    pub fn with_source(source: Rc<dyn Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search every drive…")));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.query_changed(cx);
            }
        }));
        // A click elsewhere (the window loses the foreground) puts it away; gaining it gives the box the keyboard.
        subscriptions.push(cx.observe_window_activation(window, QuickSearch::activation_changed));
        // A folder opened in the main window shows in the list at once. While the window is hidden nothing is
        // worked out: `shown` works the list out as the window comes up.
        subscriptions.push(cx.observe_global::<persistence::Persistence>(|this, cx| {
            if is_shown() {
                this.refresh_recent(cx);
            }
        }));
        // There is more to offer than when it was asked.
        subscriptions.push(cx.observe_global::<offers::Offered>(|this, cx| {
            if this.offer(cx) {
                cx.notify();
            }
        }));
        let mut view = Self {
            source,
            input,
            query: String::new(),
            plain: None,
            over_dialog: false,
            offers: Vec::new(),
            worked_out: 0,
            found: Vec::new(),
            recent: Vec::new(),
            roots: Vec::new(),
            outcome: Outcome::Unsaid,
            progress: Progress::default(),
            active: 0,
            copied: false,
            serial: 0,
            search: None,
            sum: None,
            copied_timer: None,
            scroll: UniformListScrollHandle::new(),
            drag: None,
            was_active: false,
            _subscriptions: subscriptions,
        };
        view.refresh_recent(cx);
        view
    }

    /// Whether anything is typed.
    fn is_typed(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// The files that the list holds after what is offered: the results of the query, or before anything is typed the
    /// folders used most.
    fn shown_entries(&self) -> &[FileEntry] {
        if self.is_typed() { &self.found } else { &self.recent }
    }

    /// How many rows the list has.
    fn count(&self) -> usize {
        self.offers.len() + self.shown_entries().len()
    }

    /// The file in `row`. None where something else is.
    fn entry_at(&self, row: usize) -> Option<&FileEntry> {
        self.shown_entries().get(row.checked_sub(self.offers.len())?)
    }

    /// The highlighted row, kept inside the list.
    fn active_row(&self) -> usize {
        self.active.min(self.count().saturating_sub(1))
    }

    /// What the highlighted row has. None when nobody chose it, and it is only the first by now: what comes before it is
    /// highlighted then. Once files are there someone may be about to press Enter on one.
    fn held(&self) -> Option<Held> {
        if self.active == 0 && !self.progress.answered {
            return None;
        }
        let row = self.active_row();
        match self.offers.get(row) {
            Some(offer) => Some(Held::Offer(offer.key.clone())),
            None => self.entry_at(row).map(|entry| Held::File(entry.path.clone())),
        }
    }

    /// Highlights the row that has `held`. Where that is gone, the row in its place is.
    fn hold(&mut self, held: Option<Held>) {
        let row = match held {
            None => Some(0),
            Some(Held::Offer(key)) => self.offers.iter().position(|offer| offer.key == key),
            Some(Held::File(path)) => {
                let file = self.shown_entries().iter().position(|entry| entry.path == path);
                file.map(|file| file + self.offers.len())
            }
        };
        self.active = row.unwrap_or_else(|| self.active_row());
    }

    /// Asks again what is offered for the text in the box, and whether that is anything. What is highlighted stays so.
    fn offer(&mut self, cx: &mut Context<Self>) -> bool {
        let (before, held) = (self.offers.len(), self.held());
        // Over a dialog a folder is looked for.
        let offers = match offered(cx) {
            Some(offering) if self.is_typed() && !self.over_dialog => offering.at_once(self.query.trim(), cx),
            _ => Vec::new(),
        };
        self.offers.truncate(self.worked_out);
        self.offers.extend(offers);
        self.hold(held);
        before > 0 || !self.offers.is_empty()
    }

    /// Puts `sum` in the place of what was worked out before.
    fn put_sum(&mut self, sum: Option<Offer>) {
        let held = self.held();
        let count = usize::from(sum.is_some());
        self.offers.splice(..self.worked_out, sum);
        self.worked_out = count;
        self.hold(held);
    }

    /// Has what was typed worked out, if it can be. What came of the text before is gone at once, if it is `another` now.
    fn work_out(&mut self, another: bool, cx: &mut Context<Self>) {
        self.sum = None;
        let offering = offered(cx).filter(|_| self.is_typed() && !self.over_dialog);
        if another || offering.is_none() {
            self.put_sum(None);
        }
        let Some(offering) = offering else { return };
        let working = offering.worked_out(self.query.trim(), cx);
        self.sum = Some(cx.spawn(async move |this, cx| {
            let sum = working.await;
            this.update(cx, |this, cx| {
                this.put_sum(sum);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The window has been brought up (each time): the settings and folders as the main window left them, the
    /// drives as they are now, and the last query selected, to type over (`ready()`).
    pub fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.over_dialog = self.source.over_dialog();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(t!("Search every drive…"), window, cx);
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let asked = self.source.drives();
        cx.spawn(async move |this, cx| {
            let drives = asked.await;
            this.update(cx, |this, _| {
                if !drives.is_empty() {
                    this.roots = drives;
                }
            })
            .ok();
        })
        .detach();
        self.refresh_recent(cx);
        if let Some(offering) = offered(cx) {
            offering.shown(cx);
        }
        // Over a dialog, or no longer over one.
        self.work_out(false, cx);
        self.offer(cx);
        cx.notify();
    }

    fn activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            self.was_active = true;
            self.input.update(cx, |input, cx| input.focus(window, cx));
        } else if self.was_active {
            self.hide(cx);
        }
    }

    /// Asks for the window to be put away.
    fn hide(&mut self, cx: &mut Context<Self>) {
        self.was_active = false;
        cx.emit(QuickSearchEvent::Hide);
    }

    /// Shows `path` in Glint and puts the window away.
    fn reveal(&mut self, path: PathBuf, dir: bool, cx: &mut Context<Self>) {
        self.was_active = false;
        cx.emit(QuickSearchEvent::Reveal { path, dir });
    }

    /// Recomputes the folders shown before anything is typed, from the visits.
    fn refresh_recent(&mut self, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        // A visit is kept under its folder's map key.
        let visits: Vec<(Location, Visit)> = persistence::app(cx)
            .map(|saved| {
                saved
                    .visits
                    .iter()
                    .map(|(key, visit)| (Location::from_map_key(key), *visit))
                    .collect()
            })
            .unwrap_or_default();
        let folders = used_folders(visits.iter().map(|(folder, visit)| (folder, *visit)), USED_FOLDERS, now);
        let recent: Vec<FileEntry> = folders.iter().map(folder_entry).collect();
        if recent != self.recent {
            self.recent = recent;
            cx.notify();
        }
    }

    /// The box's text changed: read it, offer the filters its plain words make, and search after a pause.
    fn query_changed(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        // The settings' labels are words here too (nothing is read from disk: the names are borrowed).
        let names: Vec<&str> = state::try_settings(cx)
            .map(|s| s.labels.iter().map(|l| l.name.as_str()).collect())
            .unwrap_or_default();
        // What was typed, as it is meant whatever keyboard typed it (a Chinese one's `：` after a filter's key).
        let value = glint_model::keyboard::as_meant(&typed, &names).into_owned();
        if value == self.query {
            return;
        }
        self.query = value;
        self.plain = plain_query_with(&self.query, &names);
        self.active = 0;
        self.progress.answered = false;
        self.work_out(true, cx);
        self.offer(cx);
        self.search_after_a_pause(cx);
        cx.notify();
    }

    /// Searches for the box's text 120 ms after the last key; with nothing typed, ends the search and clears the
    /// results.
    fn search_after_a_pause(&mut self, cx: &mut Context<Self>) {
        self.serial += 1;
        let serial = self.serial;
        let text = self.query.trim().to_string();
        if text.is_empty() {
            self.search = None;
            self.source.cancel();
            self.found.clear();
            self.outcome = Outcome::Unsaid;
            self.progress.busy = false;
            return;
        }
        let source = self.source.clone();
        let pause = pause_for(&text, self.progress.instant);
        self.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let started = this.update(cx, |this, cx| {
                this.progress.busy = true;
                // The last search's line stays until this one ends, but not its failure: this one may not fail.
                if matches!(this.outcome, Outcome::Failed(_)) {
                    this.outcome = Outcome::Unsaid;
                }
                cx.notify();
                let settings = state::settings(cx);
                let options = Options {
                    hidden: settings.show_hidden,
                    exclude: settings.find_exclusions.clone(),
                };
                (this.roots.clone(), options)
            });
            let Ok((known, options)) = started else { return };
            let roots = if known.is_empty() {
                let drives = source.drives().await;
                let kept = drives.clone();
                if this.update(cx, |this, _| this.roots = kept).is_err() {
                    return;
                }
                drives
            } else {
                known
            };
            let receiver = match source.find(roots, text, options).await {
                Ok(receiver) => receiver,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        if this.serial == serial {
                            this.apply(Found::Error(error.to_string()), &mut Heard::default());
                            cx.notify();
                        }
                    })
                    .ok();
                    return;
                }
            };
            let mut heard = Heard::default();
            while let Ok(first) = receiver.recv().await {
                // Everything that arrived meanwhile is applied together: one redraw a frame at most.
                let mut batch = vec![first];
                while let Ok(more) = receiver.try_recv() {
                    batch.push(more);
                }
                let current = this.update(cx, |this, cx| {
                    if this.serial != serial {
                        return false;
                    }
                    for found in batch {
                        this.apply(found, &mut heard);
                    }
                    cx.notify();
                    true
                });
                if !matches!(current, Ok(true)) {
                    return;
                }
            }
            // The search ended without saying so (core went away): don't leave the spinner turning.
            this.update(cx, |this, cx| {
                if this.serial == serial && this.progress.busy {
                    this.progress.busy = false;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// One thing the search said; `heard` is what it said before.
    fn apply(&mut self, found: Found, heard: &mut Heard) {
        match found {
            Found::Started { engine } => {
                self.progress.instant = engine.is_instant();
                heard.engine = Some(engine);
            }
            Found::Results(results) => {
                heard.results = true;
                self.found = results;
                self.progress.answered = true;
            }
            Found::Away(drives) => heard.away.extend(drives),
            Found::Error(reason) => {
                self.ended(heard);
                self.outcome = Outcome::Failed(reason.into());
            }
            Found::Finished {
                count,
                elapsed,
                limited,
                fuzzy,
            } => {
                self.ended(heard);
                // A failure said before the end stands: what was found is part of what was asked.
                if !matches!(self.outcome, Outcome::Failed(_)) {
                    let engine = heard.engine.map_or_else(String::new, |engine| engine.to_string());
                    let line = search::status_line(&engine, fuzzy, count, limited, elapsed);
                    let parts: Vec<SharedString> = std::iter::once(line).chain(self.away_lines(heard)).collect();
                    self.outcome = Outcome::Finished(crate::i18n::join(&parts, crate::i18n::Separator::Dot).into());
                }
            }
        }
    }

    /// What the line says of each drive that isn't connected and has a result that is listed.
    fn away_lines(&self, heard: &Heard) -> Vec<SharedString> {
        let is_listed = |drive: &&glint_core::find::AwayDrive| {
            let drive = drive.volume.as_bytes();
            self.found.iter().any(|entry| {
                let path = entry.path.as_os_str().as_encoded_bytes();
                path.get(..drive.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(drive))
            })
        };
        let listed = heard.away.iter().filter(is_listed);
        listed.map(|drive| super::pane_bars::away_words(drive, None)).collect()
    }

    /// The search ended: the spinner stops, and when it found nothing, an earlier search's results go.
    fn ended(&mut self, heard: &Heard) {
        self.progress.busy = false;
        if !heard.results {
            self.found.clear();
            self.active = self.active_row();
        }
    }

    /// Up and Down (clamped at the ends).
    fn move_active(&mut self, by: isize, cx: &mut Context<Self>) {
        let len = self.count();
        if len == 0 {
            return;
        }
        let next = self.active_row().saturating_add_signed(by).min(len - 1);
        self.set_active(next, cx);
        self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
    }

    fn set_active(&mut self, row: usize, cx: &mut Context<Self>) {
        if self.active != row {
            self.active = row;
            cx.notify();
        }
    }

    /// Enter, Alt+Enter and Ctrl+Shift+Enter on the highlighted row.
    fn open_active(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        self.open_row(self.active_row(), how, window, cx);
    }

    fn open_row(&mut self, row: usize, how: How, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(offer) = self.offers.get(row).cloned() {
            self.take(&offer, how, window, cx);
        } else if let Some(entry) = self.entry_at(row).cloned() {
            match how {
                // Over a dialog folders are looked for. Nor is there another file that can be started so.
                How::Elevated if is_program(&entry) && !self.over_dialog => self.open_elevated(entry.path, cx),
                How::Elevated => {}
                How::Plainly | How::InGlint => self.open(entry, how == How::InGlint, cx),
            }
        }
    }

    /// Does with `offer` what it is there for.
    fn take(&mut self, offer: &Offer, how: How, window: &mut Window, cx: &mut Context<Self>) {
        if how == How::InGlint {
            if let Some(file) = offer.file.clone() {
                self.reveal(file, false, cx);
            }
            return;
        }
        if how == How::Elevated && !offer.elevates {
            return;
        }
        match (offer.enter, &offer.copy) {
            (OfferEnter::Copy, Some(text)) => {
                // Back to where it is to be pasted.
                if self.copy(text.to_string(), window, cx) {
                    self.hide(cx);
                }
            }
            (OfferEnter::Copy, None) => {}
            (OfferEnter::Start, _) => {
                self.hide(cx);
                if let Some(offering) = offered(cx) {
                    offering.start(&offer.key, how == How::Elevated, cx);
                }
            }
        }
    }

    /// Runs the program at `path` as administrator.
    fn open_elevated(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.hide(cx);
        let opening = self.source.open_elevated(path.clone());
        cx.spawn(async move |this, cx| {
            // It wouldn't open: show where it is.
            if let Err(error) = opening.await {
                glint_core::crash::note(format_args!("Quick Search couldn't run a program: {error}"));
                this.update(cx, |this, cx| this.reveal(path, false, cx)).ok();
            }
        })
        .detach();
    }

    /// Folders open in Glint (or, summoned over an Open or Save As dialog, in that dialog); files with their app,
    /// or in Glint with Alt.
    fn open(&mut self, entry: FileEntry, in_glint: bool, cx: &mut Context<Self>) {
        let path = entry.path;
        if entry.dir && !in_glint && self.over_dialog {
            // The dialog is put in a folder by its text (glint-core's `quick_jump`).
            let jumping = self.source.jump(into_text(&path));
            cx.spawn(async move |this, cx| {
                // A dialog that didn't take the folder is as one that has gone: the folder opens in Glint.
                let jumped = jumping.await.unwrap_or_else(|error| {
                    glint_core::crash::note(format_args!("a file dialog didn't go to a folder: {error}"));
                    false
                });
                this.update(cx, |this, cx| {
                    if jumped {
                        this.hide(cx);
                    } else {
                        this.reveal(path, true, cx);
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        if in_glint || entry.dir {
            self.reveal(path, entry.dir, cx);
            return;
        }
        self.hide(cx);
        let opening = self.source.open(path.clone());
        cx.spawn(async move |this, cx| match opening.await {
            // A shortcut to a folder opens the folder in Glint.
            Ok(Some(folder)) => {
                this.update(cx, |this, cx| this.reveal(folder, true, cx)).ok();
            }
            Ok(None) => {}
            // It wouldn't open: show where it is.
            Err(error) => {
                glint_core::crash::note(format_args!("Quick Search couldn't open a file: {error}"));
                this.update(cx, |this, cx| this.reveal(path, false, cx)).ok();
            }
        })
        .detach();
    }

    /// Tab: the filters read from plain words go in the box.
    fn take_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(query) = self.plain.as_ref().map(|plain| plain.query.clone()) else {
            // Nothing to take: Tab does what it does in the box.
            cx.propagate();
            return;
        };
        self.input.update(cx, |input, cx| {
            input.set_value(query, window, cx);
            input.focus(window, cx);
        });
        self.query_changed(cx);
    }

    /// Ctrl+C with nothing selected in the box: the highlighted result's path goes to the clipboard, or `window` says
    /// it didn't.
    fn copy_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nothing_selected = self.input.read(cx).selected_value().is_empty();
        let row = self.active_row();
        let text = match self.offers.get(row) {
            Some(offer) => offer.copy.as_ref().map(ToString::to_string),
            None => self.entry_at(row).map(|entry| into_text(entry.path.clone())),
        };
        let Some(text) = text.filter(|_| nothing_selected) else {
            // A selection in the box is copied as usual.
            cx.propagate();
            return;
        };
        self.copied = self.copy(text, window, cx);
        cx.notify();
        if !self.copied {
            return;
        }
        self.copied_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Puts `text` on the clipboard, and whether it is there. `window` says it when it isn't.
    fn copy(&self, text: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let copied = clipboard::copy_text(cx, text).is_ok();
        if !copied {
            let what = if self.offers.get(self.active_row()).is_some() {
                t!("Couldn't copy it")
            } else {
                t!("Couldn't copy the path")
            };
            window.push_notification(clipboard::not_copied(what), cx);
        }
        copied
    }

    /// The pointer moved over row `row`: it is the highlighted one, and a press that has moved far enough is
    /// dragged out of the window.
    fn row_moved(&mut self, row: usize, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.set_active(row, cx);
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some(drag) = self.drag.as_mut().filter(|drag| !drag.started) else {
            return;
        };
        let (dx, dy) = (
            f32::from(event.position.x - drag.origin.x),
            f32::from(event.position.y - drag.origin.y),
        );
        if dx.hypot(dy) < DRAG_AFTER {
            return;
        }
        drag.started = true;
        // The drag's loop runs from the message pump (core posts it); this resolves when it ends.
        let dragging = self.source.drag(cx, vec![drag.path.clone()]);
        cx.spawn_in(window, async move |this, cx| {
            let ended = dragging.await;
            this.update_in(cx, |this, window, cx| {
                this.drag = None;
                // The results show no folder to read again: they are what the search found.
                crate::platform::dragdrop::finish_drag(ended, window, cx, |_| {});
            })
            .ok();
        })
        .detach();
    }

    /// The rows in view: `row` of each, in `range`.
    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let words = words_of(&self.query);
        let active = self.active_row();
        range
            .filter_map(|row| match self.offers.get(row) {
                Some(offer) => Some(Self::offer_row(row, offer, row == active, &words, &t, cx)),
                None => Some(Self::row(
                    row,
                    &self.entry_at(row)?.clone(),
                    row == active,
                    &words,
                    &t,
                    cx,
                )),
            })
            .collect()
    }
}

impl QuickSearch {
    /// The box. The icon beside it is the window's drag handle: the box itself is for typing.
    fn header(&self, t: &theme::Tokens) -> Div {
        let lead = div()
            .id("quick-search-lead")
            .test_support()
            .window_control_area(WindowControlArea::Drag)
            // Over the rows' pictures, as what is typed is over their names.
            .w(space(6.))
            .flex()
            .justify_center()
            .flex_none()
            .child(if self.progress.busy {
                Spinner::new().large().color(t.primary).into_any_element()
            } else {
                icon(IconName::Search)
                    .size_5()
                    .text_color(t.muted_foreground)
                    .into_any_element()
            });
        row_start()
            .flex_none()
            .px(space(4.5))
            .border_b_1()
            .border_color(t.border)
            .child(lead)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(space(14.))
                    .flex()
                    .items_center()
                    .text_size(LG)
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .large()
                            .aria_label(t!("Search file names on every drive")),
                    ),
            )
    }

    /// Plain words read as filters ("photos from 2024"), offered under the box: Tab takes them.
    fn plain_filters(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let plain = self.plain.as_ref()?;
        let chips = plain.chips.clone();
        Some(
            row_start()
                .id("quick-search-plain")
                .role(Role::Button)
                .aria_label(t!("Use these filters: {filters}", filters = crate::i18n::list(&chips)))
                .test_support()
                .flex_none()
                .gap(space(2.))
                .px(space(4.))
                .py(space(2.))
                .border_b_1()
                .border_color(t.border)
                .text_size(theme::size::XS)
                .cursor_pointer()
                .hover(|s| s.bg(t.accent))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(|this, _, window, cx| this.take_filters(window, cx)))
                .children(Keystroke::parse("tab").ok().map(Kbd::new))
                .child(
                    row_start()
                        .min_w_0()
                        .flex_wrap()
                        .gap(space(1.))
                        .children(chips.into_iter().map(|chip| {
                            div()
                                .rounded(theme::size::RADIUS_SM)
                                .bg(t.primary.opacity(0.12))
                                .px(space(1.5))
                                .py(space(0.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.primary)
                                .child(chip)
                        })),
                )
                .into_any_element(),
        )
    }

    /// The results, or what to do when there are none.
    fn list(&self, t: &theme::Tokens, typed: bool, count: usize, cx: &mut Context<Self>) -> AnyElement {
        if count > 0 {
            return div()
                .flex_1()
                .min_h_0()
                .relative()
                .child(
                    uniform_list(
                        "quick-search-rows",
                        count,
                        cx.processor(|this, range: Range<usize>, _, cx| this.rows(range, cx)),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .vertical_scrollbar(&self.scroll)
                .into_any_element();
        }
        let said = if !typed {
            t!("Type part of a name. Filters work too: ext:pdf, size:>10mb, dm:7d")
        } else if self.progress.busy {
            t!("Searching…")
        } else {
            match &self.outcome {
                Outcome::Unsaid => t!("Nothing found"),
                Outcome::Finished(line) => line.clone(),
                Outcome::Failed(reason) => return Self::failed(t, reason.clone()),
            }
        };
        div()
            .id("quick-search-empty")
            .role(Role::Status)
            .aria_label(said.clone())
            .test_support()
            .px(space(3.))
            .py(space(8.))
            .text_center()
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
            .child(said)
            .into_any_element()
    }

    /// The search failed and found nothing: that it failed, and why in the engine's own words.
    fn failed(t: &theme::Tokens, reason: SharedString) -> AnyElement {
        let heading = t!("The search failed");
        col()
            .id("quick-search-failed")
            .role(Role::Alert)
            .aria_label(heading.clone())
            .aria_description(reason.clone())
            .test_support()
            .items_center()
            .gap(space(1.5))
            .px(space(3.))
            .py(space(8.))
            .text_center()
            .text_size(theme::size::SM)
            .child(icon(IconName::TriangleAlert).size_5().text_color(t.destructive))
            .child(div().font_weight(FontWeight::MEDIUM).child(heading))
            .child(
                div()
                    .max_w_full()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason),
            )
            .into_any_element()
    }

    /// The list under its heading, which is outside the list: that holds only results.
    fn results(&self, t: &theme::Tokens, typed: bool, count: usize, cx: &mut Context<Self>) -> Div {
        let list = self.list(t, typed, count, cx);
        col()
            .flex_1()
            .min_h_0()
            .p(space(1.5))
            .when(!typed && !self.recent.is_empty(), |results| {
                results.child(
                    div()
                        .id("quick-search-heading")
                        .role(Role::Heading)
                        .aria_label(t!("Folders you use most"))
                        .test_support()
                        .flex_none()
                        .px(space(3.))
                        .pt(space(1.5))
                        .pb(space(1.))
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.muted_foreground)
                        .child(t!("Folders you use most")),
                )
            })
            .child(
                col()
                    .id("quick-search-results")
                    .role(Role::ListBox)
                    .aria_label(t!("Results"))
                    .test_support()
                    .flex_1()
                    .min_h_0()
                    .child(list),
            )
    }

    /// The footer: how the search went (or that the path was copied), then the keys.
    fn footer(&self, t: &theme::Tokens) -> Div {
        let copied = if self.offers.get(self.active_row()).is_some() {
            t!("Copied")
        } else {
            t!("Copied path")
        };
        let note: AnyElement = if self.copied {
            row_start()
                .id("quick-search-copied")
                .role(Role::Status)
                .aria_label(copied.clone())
                .test_support()
                .gap(space(1.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.success)
                .child(icon(IconName::Check).size_3p5())
                .child(copied)
                .into_any_element()
        } else if self.found.is_empty() {
            div().into_any_element()
        } else {
            match &self.outcome {
                Outcome::Unsaid => div().into_any_element(),
                Outcome::Finished(line) => div()
                    .id("quick-search-status")
                    .role(Role::Status)
                    .aria_label(line.clone())
                    .test_support()
                    .truncate()
                    .child(line.clone())
                    .into_any_element(),
                // What is listed is what it found before it failed.
                Outcome::Failed(reason) => {
                    let said = t!("The search failed partway: {reason}", reason = reason);
                    row_start()
                        .id("quick-search-failed-partway")
                        .role(Role::Alert)
                        .aria_label(t!("The search failed partway"))
                        .aria_description(reason.clone())
                        .test_support()
                        .min_w_0()
                        .gap(space(1.))
                        .child(
                            icon(IconName::TriangleAlert)
                                .size_3p5()
                                .flex_none()
                                .text_color(t.destructive),
                        )
                        .child(div().min_w_0().truncate().child(said))
                        .into_any_element()
                }
            }
        };
        row_start()
            .flex_none()
            .h(space(8.))
            .gap(space(4.))
            .px(space(4.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(div().flex_1().min_w_0().child(note))
            .children(self.hints())
    }
}

impl Render for QuickSearch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let typed = self.is_typed();
        let count = self.count();
        let header = self.header(&t);
        let plain = self.plain_filters(&t, cx);
        let results = self.results(&t, typed, count, cx);
        let footer = self.footer(&t);

        col()
            .id("quick-search")
            .role(Role::Group)
            .aria_label(t!("Glint quick search"))
            .test_support()
            .key_context("QuickSearch")
            .size_full()
            .overflow_hidden()
            .border_1()
            .border_color(t.border)
            .bg(t.background)
            .text_color(t.foreground)
            .text_start()
            .on_action(cx.listener(|this, _: &NextResult, _, cx| this.move_active(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousResult, _, cx| this.move_active(-1, cx)))
            .on_action(cx.listener(|this, _: &OpenResult, window, cx| this.open_active(How::Plainly, window, cx)))
            .on_action(cx.listener(|this, _: &OpenElevated, window, cx| this.open_active(How::Elevated, window, cx)))
            .on_action(cx.listener(|this, _: &ShowInGlint, window, cx| this.open_active(How::InGlint, window, cx)))
            .on_action(cx.listener(|this, _: &CopyPath, window, cx| this.copy_path(window, cx)))
            .on_action(cx.listener(|this, _: &TakeFilters, window, cx| this.take_filters(window, cx)))
            .on_action(cx.listener(|this, _: &Dismiss, _, cx| this.hide(cx)))
            .child(header)
            .children(plain)
            .child(results)
            .child(footer)
    }
}
