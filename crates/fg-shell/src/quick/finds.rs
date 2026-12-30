//! What quick search finds beside files: programs, Windows' settings, the browsers' bookmarks and results of sums. The
//! lists are read from Windows when the window comes up, and stay in memory. Of what is started, how often and when is kept,
//! but for bookmarks.

use super::pages::pages;
use crate::notices;
use fg_quick::bookmarks::{self, Bookmark, Source};
use fg_quick::calculator;
use fg_quick::matching::{Typed, best, words_in};
use fg_quick::started::Started;
use fg_views::choices::choices;
use glint_core::host::PathResolver;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::format::{decimal, now_ms};
use glint_model::i18n::Language;
use glint_views::components::quick_search::offers::{Offer, OfferEnter, OfferPicture, Offered, Offering};
use glint_win::CallError;
use glint_win::shell::{StartList, Startable, can_be_elevated, icon_of_startable, open, start_startable, startables};
use gpui_kit::RenderImage;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How many of each group are offered.
const MOST: usize = 3;
/// How long the lists of Windows are good for.
const GOOD_FOR: Duration = Duration::from_secs(60);
/// How long after the start the lists are read for the first time.
const FIRST_AFTER: Duration = Duration::from_secs(5);
/// An icon's pixels on each side: enough for a screen at 200 percent.
const ICON: u16 = 48;
/// What programs that can run as administrator end in.
const PROGRAMS: [&str; 5] = ["exe", "com", "bat", "cmd", "msc"];

/// What is started.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum What {
    /// One of Windows' lists, by its id there.
    Listed(StartList, String),
    /// A page of the Settings app, by its address.
    Page(String),
    /// A bookmark, by its address.
    Web(String),
}

impl What {
    /// It as a text, by which a start is remembered.
    fn key(&self) -> String {
        match self {
            Self::Listed(StartList::Programs, id) => format!("program:{id}"),
            Self::Listed(StartList::Tasks, id) => format!("task:{id}"),
            Self::Page(address) => format!("page:{address}"),
            Self::Web(address) => format!("web:{address}"),
        }
    }

    /// What `key` was made of.
    fn of(key: &str) -> Option<Self> {
        let (kind, rest) = key.split_once(':')?;
        let rest = rest.to_owned();
        Some(match kind {
            "program" => Self::Listed(StartList::Programs, rest),
            "task" => Self::Listed(StartList::Tasks, rest),
            "page" => Self::Page(rest),
            "web" => Self::Web(rest),
            _ => return None,
        })
    }
}

/// Why something didn't start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NotStarted {
    /// Someone declined it.
    Declined,
    /// Windows says why.
    Failed(String),
}

impl NotStarted {
    /// What Windows' error `code` says, an `HRESULT`, with its words for it.
    pub(crate) fn of(code: i32, message: String) -> Self {
        /// `ERROR_CANCELLED`
        const CANCELLED: u32 = 0x8007_04C7;
        if code.cast_unsigned() == CANCELLED {
            Self::Declined
        } else {
            Self::Failed(message)
        }
    }
}

impl From<CallError> for NotStarted {
    fn from(error: CallError) -> Self {
        Self::of(error.code().0, error.message())
    }
}

/// The PC. Everything here may take a while.
pub(crate) trait Pc: Send + Sync {
    /// What Windows has in `list`.
    fn list(&self, list: StartList) -> Vec<Startable>;
    /// The icon of a program.
    fn icon(&self, id: &str) -> Option<Arc<RenderImage>>;
    /// Whether a program of the Store can be started as an administrator.
    fn elevates(&self, id: &str) -> bool;
    /// The files with bookmarks.
    fn sources(&self) -> Vec<Source>;
    /// What is in them, and which of them could be read.
    fn bookmarks(&self, sources: &[Source]) -> (Vec<Bookmark>, Vec<Source>);
    /// What was started before.
    fn started(&self) -> Started;
    /// Keeps for the next time that `key` was started at `now`, and gives all that was, by another GFiles too.
    fn keep(&self, key: &str, now: i64) -> Option<Started>;
    /// Starts it.
    ///
    /// # Errors
    ///
    /// When it doesn't start.
    fn start(&self, what: &What, elevated: bool) -> Result<(), NotStarted>;
}

/// This PC.
struct ThisPc;

fn started_file() -> Option<PathBuf> {
    Some(PathResolver.app_local_data_dir().ok()?.join("started.json"))
}

impl Pc for ThisPc {
    fn list(&self, list: StartList) -> Vec<Startable> {
        startables(list).unwrap_or_else(|error| {
            glint_core::crash::note(format_args!("Windows doesn't list what can be started: {error}"));
            Vec::new()
        })
    }

    fn icon(&self, id: &str) -> Option<Arc<RenderImage>> {
        let mut icon = icon_of_startable(StartList::Programs, id, ICON).ok()??;
        glint_core::thumbs::straighten_alpha(&mut icon.bgra);
        let (width, height) = (u32::try_from(icon.width).ok()?, u32::try_from(icon.height).ok()?);
        let pixels = image::RgbaImage::from_raw(width, height, icon.bgra)?;
        Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
    }

    fn elevates(&self, id: &str) -> bool {
        can_be_elevated(StartList::Programs, id).unwrap_or_default()
    }

    fn sources(&self) -> Vec<Source> {
        let folder = |name| {
            std::env::var_os(name)
                .map(PathBuf::from)
                .filter(|folder| folder.is_absolute())
        };
        match (folder("LOCALAPPDATA"), folder("APPDATA")) {
            (Some(local), Some(roaming)) => bookmarks::sources(&local, &roaming),
            _ => Vec::new(),
        }
    }

    fn bookmarks(&self, sources: &[Source]) -> (Vec<Bookmark>, Vec<Source>) {
        bookmarks::read(sources)
    }

    fn started(&self) -> Started {
        started_file().map(|file| Started::read(&file)).unwrap_or_default()
    }

    fn keep(&self, key: &str, now: i64) -> Option<Started> {
        let kept = Started::add_in(&started_file()?, key, now);
        kept.inspect_err(|error| {
            glint_core::crash::note(format_args!("what was started couldn't be kept: {error}"));
        })
        .ok()
    }

    fn start(&self, what: &What, elevated: bool) -> Result<(), NotStarted> {
        match what {
            What::Listed(list, id) => start_startable(*list, id, elevated)?,
            What::Page(address) | What::Web(address) => open::address(address)?,
        }
        Ok(())
    }
}

/// Something that can be found.
struct Findable {
    what: What,
    name: SharedString,
    /// The name in lower case, and what else it is found by.
    lower: String,
    also: String,
    about: SharedString,
    /// The file that a program is.
    file: Option<PathBuf>,
    elevates: bool,
}

impl Findable {
    fn new(what: What, name: impl Into<SharedString>, also: &str, about: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self {
            what,
            lower: name.to_lowercase(),
            also: also.to_lowercase(),
            name,
            about: about.into(),
            file: None,
            elevates: false,
        }
    }

    fn program(one: Startable) -> Self {
        let file = one.target.as_ref().map(PathBuf::from).filter(|file| file.is_absolute());
        let elevates = match &file {
            Some(file) => file
                .extension()
                .is_some_and(|ending| PROGRAMS.iter().any(|program| ending.eq_ignore_ascii_case(program))),
            // One of the Store is asked for it once it is offered.
            None => false,
        };
        let also = words_in(one.id.split('!').next().unwrap_or_default(), file.as_deref());
        let about = file.as_deref().map_or_else(|| t!("App"), shown);
        Self {
            file,
            elevates,
            ..Self::new(What::Listed(StartList::Programs, one.id), one.name, &also, about)
        }
    }

    fn task(one: Startable) -> Self {
        let also = one.words.unwrap_or_default().replace(';', " ");
        let part = one.part.map_or_else(|| t!("Control Panel"), Into::into);
        Self::new(What::Listed(StartList::Tasks, one.id), one.name, &also, part)
    }

    fn bookmark(one: Bookmark) -> Self {
        let server = bookmarks::server_of(&one.address).to_owned();
        let about = format!("{server} · {}", one.browser);
        Self::new(What::Web(one.address), one.name, &server, about)
    }
}

fn shown(file: &Path) -> SharedString {
    glint_model::paths::into_text(file).into()
}

/// What is known by now.
#[derive(Default)]
struct Known {
    programs: Vec<Findable>,
    settings: Vec<Findable>,
    bookmarks: Vec<Findable>,
    /// The files that those came from.
    sources: Vec<Source>,
    started: Started,
    /// When Windows' lists were read.
    read: Option<Instant>,
    reading: bool,
    /// The language that they were read in.
    language: Option<Language>,
    /// More about the programs that were offered, by their ids.
    seen: HashMap<String, Seen>,
}

/// What is asked about a program only once it is offered.
#[derive(Clone, Default)]
struct Seen {
    /// None for one that isn't there yet, or never.
    icon: Option<Arc<RenderImage>>,
    /// It is one of the Store that can be started as an administrator.
    elevates: bool,
}

/// Whether `id` is that of a program of the Store. Others without a file are places of Windows'.
fn is_of_the_store(id: &str) -> bool {
    id.contains('!')
}

/// Finds them.
pub(crate) struct Finds {
    pc: Arc<dyn Pc>,
    known: Rc<RefCell<Known>>,
}

/// Has quick search ask here.
pub(super) fn init(cx: &mut App) {
    init_with(Arc::new(ThisPc), cx);
}

/// [`init`] with another PC.
pub(crate) fn init_with(pc: Arc<dyn Pc>, cx: &mut App) {
    let known = Rc::default();
    cx.set_global(Offered(Rc::new(Finds { pc, known })));
}

/// Reads the lists for the first time in a moment, so that the first press of the key has them.
pub(super) fn warm(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_AFTER).await;
        cx.update(|cx| {
            if let Some(offered) = cx.try_global::<Offered>().map(|offered| offered.0.clone()) {
                offered.shown(cx);
            }
        });
    })
    .detach();
}

/// Says that there is more to offer.
fn said_again(cx: &mut App) {
    if cx.has_global::<Offered>() {
        // Whoever observes it asks again.
        cx.global_mut::<Offered>();
    }
}

impl Finds {
    /// Reads Windows' lists again if they are old.
    fn read_lists(&self, cx: &mut App) {
        let mut known = self.known.borrow_mut();
        // Some of their words are in the language of the app.
        let language = i18n::language();
        let is_good = known.read.is_some_and(|read| read.elapsed() < GOOD_FOR) && known.language == Some(language);
        if known.reading || is_good {
            return;
        }
        known.reading = true;
        let is_first = known.read.is_none();
        let (pc, known) = (self.pc.clone(), self.known.clone());
        let reading = cx.background_spawn(async move {
            let started = is_first.then(|| pc.started());
            let programs = programs_of(pc.list(StartList::Programs));
            (programs, settings_of(pc.list(StartList::Tasks)), started)
        });
        cx.spawn(async move |cx| {
            let (programs, settings, started) = reading.await;
            cx.update(|cx| {
                {
                    let mut known = known.borrow_mut();
                    known.programs = programs;
                    known.settings = settings;
                    known.language = Some(language);
                    if let Some(started) = started {
                        known.started = started;
                    }
                    known.read = Some(Instant::now());
                    known.reading = false;
                }
                said_again(cx);
            });
        })
        .detach();
    }

    fn forget_bookmarks(&self) {
        let mut known = self.known.borrow_mut();
        known.bookmarks = Vec::new();
        known.sources = Vec::new();
    }

    /// Reads the bookmarks again if their files have changed. Without the switch there are none in memory either.
    fn read_bookmarks(&self, cx: &mut App) {
        if !choices(cx).quick_bookmarks {
            return self.forget_bookmarks();
        }
        let (pc, known) = (self.pc.clone(), self.known.clone());
        let before = known.borrow().sources.clone();
        let reading = cx.background_spawn(async move {
            let sources = pc.sources();
            (sources != before).then(|| {
                let (all, read) = pc.bookmarks(&sources);
                (all.into_iter().map(Findable::bookmark).collect(), read)
            })
        });
        cx.spawn(async move |cx| {
            let Some((all, sources)) = reading.await else { return };
            cx.update(|cx| {
                // It may have been switched off meanwhile.
                if choices(cx).quick_bookmarks {
                    {
                        let mut known = known.borrow_mut();
                        known.bookmarks = all;
                        known.sources = sources;
                    }
                    said_again(cx);
                }
            });
        })
        .detach();
    }

    /// Asks for what isn't known of `offers`.
    fn see(&self, offers: &[Offer], cx: &mut App) {
        let mut wanted = Vec::new();
        {
            let mut known = self.known.borrow_mut();
            for offer in offers {
                if let Some(What::Listed(StartList::Programs, id)) = What::of(&offer.key)
                    && !known.seen.contains_key(&id)
                {
                    known.seen.insert(id.clone(), Seen::default());
                    wanted.push(id);
                }
            }
        }
        if wanted.is_empty() {
            return;
        }
        let (pc, known) = (self.pc.clone(), self.known.clone());
        let reading = cx.background_spawn(async move {
            let seen = wanted.into_iter().map(|id| {
                let seen = Seen {
                    icon: pc.icon(&id),
                    elevates: is_of_the_store(&id) && pc.elevates(&id),
                };
                (id, seen)
            });
            seen.collect::<Vec<_>>()
        });
        cx.spawn(async move |cx| {
            let seen = reading.await;
            cx.update(|cx| {
                known.borrow_mut().seen.extend(seen);
                said_again(cx);
            });
        })
        .detach();
    }
}

/// The programs, each once.
fn programs_of(all: Vec<Startable>) -> Vec<Findable> {
    let mut seen = HashSet::new();
    all.into_iter()
        .map(Findable::program)
        .filter(|one| seen.insert((one.lower.clone(), one.file.clone())))
        .collect()
}

/// The pages of the Settings app, and those `tasks` of the Control Panel that aren't called the same.
fn settings_of(tasks: Vec<Startable>) -> Vec<Findable> {
    let pages = pages().into_iter().map(|page| {
        let about = t!("Windows Settings");
        Findable::new(What::Page(page.address), page.name, &page.words, about)
    });
    let mut seen = HashSet::new();
    pages
        .chain(tasks.into_iter().map(Findable::task))
        .filter(|one| seen.insert(one.lower.clone()))
        .collect()
}

/// The best of `all` for `typed`, as they are offered.
fn offered_of(typed: &Typed, all: &[Findable], kind: &SharedString, known: &Known) -> Vec<Offer> {
    let now = now_ms();
    let used = |one: &Findable| known.started.use_of(&one.what.key(), now);
    let best = best(typed, all, MOST, |one| (&one.lower, &one.also), used);
    let seen = |one: &Findable| match &one.what {
        What::Listed(StartList::Programs, id) => known.seen.get(id).cloned().unwrap_or_default(),
        _ => Seen::default(),
    };
    best.into_iter()
        .map(|one| (one, seen(one)))
        .map(|(one, seen)| Offer {
            key: one.what.key().into(),
            name: one.name.clone(),
            about: one.about.clone(),
            kind: kind.clone(),
            picture: match &one.what {
                What::Listed(StartList::Programs, _) => match seen.icon {
                    Some(icon) => OfferPicture::Image(icon),
                    None => OfferPicture::Sign(IconName::AppWindow),
                },
                What::Listed(StartList::Tasks, _) | What::Page(_) => OfferPicture::Sign(IconName::Settings),
                What::Web(_) => OfferPicture::Sign(IconName::Bookmark),
            },
            enter: OfferEnter::Start,
            elevates: one.elevates || seen.elevates,
            copy: match &one.what {
                What::Web(address) => Some(address.into()),
                _ => one.file.as_deref().map(shown),
            },
            file: one.file.clone(),
        })
        .collect()
}

impl Offering for Finds {
    fn shown(&self, cx: &mut App) {
        let chosen = choices(cx);
        if chosen.quick_programs || chosen.quick_settings {
            self.read_lists(cx);
        }
        self.read_bookmarks(cx);
    }

    fn at_once(&self, typed: &str, cx: &mut App) -> Vec<Offer> {
        let Some(typed) = Typed::new(typed) else {
            return Vec::new();
        };
        let chosen = choices(cx);
        if !chosen.quick_bookmarks {
            self.forget_bookmarks();
        }
        let mut offers = Vec::new();
        {
            let known = self.known.borrow();
            for (on, all, kind) in [
                (chosen.quick_programs, &known.programs, t!("Program")),
                (chosen.quick_settings, &known.settings, t!("Setting")),
                (chosen.quick_bookmarks, &known.bookmarks, t!("Bookmark")),
            ] {
                if on {
                    offers.extend(offered_of(&typed, all, &kind, &known));
                }
            }
        }
        self.see(&offers, cx);
        offers
    }

    fn worked_out(&self, typed: &str, cx: &mut App) -> Task<Option<Offer>> {
        if !choices(cx).quick_sums {
            return Task::ready(None);
        }
        // As numbers are written on this PC.
        let comma = decimal(0.5, 1).contains(',');
        let typed = typed.to_owned();
        let (about, kind) = (t!("Enter copies the result"), t!("Result"));
        cx.background_spawn(async move {
            let result = calculator::work_out(&typed, comma)?;
            Some(Offer {
                key: "sum".into(),
                name: format!("{} {}", if result.rounded { "≈" } else { "=" }, result.text).into(),
                about,
                kind,
                picture: OfferPicture::Sign(IconName::Calculator),
                enter: OfferEnter::Copy,
                elevates: false,
                copy: Some(result.text.into()),
                file: None,
            })
        })
    }

    fn start(&self, key: &str, elevated: bool, cx: &mut App) {
        let Some(what) = What::of(key) else { return };
        let name = {
            let known = self.known.borrow();
            let all = [&known.programs, &known.settings, &known.bookmarks];
            let one = all.into_iter().flatten().find(|one| one.what == what);
            one.map(|one| one.name.clone()).unwrap_or_default()
        };
        if matches!(&what, What::Web(address) if !bookmarks::is_web(address)) {
            return;
        }
        // Where someone goes on the web isn't written down.
        let kept = (!matches!(what, What::Web(_))).then(|| (key.to_owned(), now_ms()));
        if let Some((key, now)) = &kept {
            self.known.borrow_mut().started.add(key, *now);
        }
        let (pc, known) = (self.pc.clone(), self.known.clone());
        let starting = cx.background_spawn(async move {
            let started = kept.and_then(|(key, now)| pc.keep(&key, now));
            (pc.start(&what, elevated), started)
        });
        cx.spawn(async move |cx| {
            let (done, started) = starting.await;
            if let Some(started) = started {
                known.borrow_mut().started = started;
            }
            if let Err(NotStarted::Failed(why)) = done {
                let title = t!("Couldn't start “{name}”", name = name);
                cx.update(|cx| notices::say(Notification::error(why).title(title), cx));
            }
        })
        .detach();
    }
}
