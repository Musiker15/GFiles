//! Files' home page, where Glint has This PC: what is pinned, the drives with how full they are, network drives, the
//! tags and the files used lately, each in a part that folds. Measures are Files v4.4's (`Views/HomePage.xaml`,
//! `UserControls/Widgets/`).

mod menu;
mod recent;
mod tags;

use crate::choices::{Chosen, choices};
use crate::drops::{self, Held};
use crate::eject;
use crate::hop;
use crate::pins::{self, Pins};
use crate::place;
use crate::sidebar::{asks_for_menu, id_of, taken as sidebar_taken};
use crate::sources::{Marked, PcSources, Sources, Turns, can_open};
use crate::tab_column;
use fg_theme::{FilesPalette, palette};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::tags::{self as marks, TagsChanged};
use glint_explorer::explorer::{self, NavOptions, drive_name};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::entries::FileEntry;
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::store::SavedSearch;
use glint_views::components::menus::OpenMenu;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

/// What the reads of these are called.
const PINNED: &str = "pinned";
const RECENT: &str = "recent";
/// The air beside a part's contents, and between two parts (`HomePage.xaml:459-530`).
const BESIDE: Pixels = px(16.);
const BETWEEN: Pixels = px(8.);
/// A part's title line and its chevron (`HomePage.xaml:21-26, 217-230`).
const TITLE: Pixels = px(32.);
const CHEVRON: Pixels = px(12.);
/// Text: `Caption` and `Body` (`Styles/TextBlockStyles.xaml`).
const SMALL: Pixels = px(12.);
const TEXT: Pixels = px(14.);
/// Tiles: the room between them, their corners, their least size (`QuickAccessWidget.xaml:16-23`,
/// `DrivesWidget.xaml:17-23`).
const GAP: Pixels = px(8.);
const RADIUS: Pixels = px(4.);
const TILE_HEIGHT: Pixels = px(72.);
const TILE_LEAST: f32 = 100.;
const MOST_COLUMNS: u16 = 6;
const DRIVE_WIDTH: Pixels = px(240.);
const PICTURE: Pixels = px(32.);
/// How full a drive is: `ProgressBarMinHeight`, `ProgressBarTrackHeight` and their corners
/// (`ProgressBar_themeresources.xaml:29-32`).
const FULL_HEIGHT: Pixels = px(3.);
const TRACK_HEIGHT: Pixels = px(1.);
/// How many of the files used lately are listed.
const MOST_RECENT: usize = 20;
/// A line of them (`RecentFilesWidget.xaml:36-90`).
const LINE: Pixels = px(32.);
const SIGN: Pixels = px(16.);

/// A part of the page, in Files' order (`HomeViewModel.cs:104-176`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    QuickAccess,
    Drives,
    Network,
    Tags,
    Recent,
}

/// All of them.
const PARTS: [Part; 5] = [Part::QuickAccess, Part::Drives, Part::Network, Part::Tags, Part::Recent];

/// The page's parts, each with its word in the settings and its title.
#[must_use]
pub fn folds() -> Vec<(String, SharedString)> {
    PARTS.map(|part| (part.word(), part.title())).into()
}

/// The page's parts, each with its key and its title.
#[must_use]
pub fn parts() -> Vec<(&'static str, SharedString)> {
    PARTS.map(|part| (part.key(), part.title())).into()
}

impl Part {
    fn key(self) -> &'static str {
        match self {
            Self::QuickAccess => "quick-access",
            Self::Drives => "drives",
            Self::Network => "network",
            Self::Tags => "tags",
            Self::Recent => "recent",
        }
    }

    fn title(self) -> SharedString {
        match self {
            Self::QuickAccess => t!("Quick access"),
            Self::Drives => t!("Drives"),
            Self::Network => t!("Network"),
            Self::Tags => t!("Tags"),
            Self::Recent => t!("Recent files"),
        }
    }

    /// The settings' word for a part that isn't as it starts: folded, or, for the tags, which start folded
    /// (`GeneralSettingsService.cs:110-136`), open. It stands beside Glint's folded sidebar sections.
    fn word(self) -> String {
        format!("files:home-{}", self.key())
    }

    /// Whether the page has it at all.
    fn is_shown(self, cx: &App) -> bool {
        !choices(cx).hidden_parts.contains(self.key())
    }

    fn is_open(self, cx: &App) -> bool {
        let turned = state::settings(cx).sidebar_folded.contains(&self.word());
        turned == (self == Self::Tags)
    }

    fn turn(self, cx: &mut App) {
        let word = self.word();
        state::update(cx, |settings| {
            let before = settings.sidebar_folded.len();
            settings.sidebar_folded.retain(|folded| *folded != word);
            if settings.sidebar_folded.len() == before {
                settings.sidebar_folded.push(word);
            }
        });
    }
}

/// What the page asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum HomeEvent {
    /// The menu of this place, at this point of the window.
    ContextMenu(Location, Point<Pixels>),
    /// This search: a label was pressed.
    Search(SavedSearch),
    /// Opens every file that this finds.
    OpenAll(SavedSearch),
    /// The settings, at this section of them.
    Settings(Option<&'static str>),
}

impl EventEmitter<HomeEvent> for HomePage {}

/// The home page of a tab.
pub struct HomePage {
    sources: Rc<dyn Sources>,
    pinned: Vec<Location>,
    recent: Vec<FileEntry>,
    /// The parts whose contents came, empty or not.
    has_read: HashSet<Part>,
    turns: Turns,
    /// The files with a tag, by the search that finds them.
    marked: HashMap<String, Marked>,
    /// What `marked` answers or is about to, and the search for it.
    looked_for: Option<tags::LookedFor>,
    looking: Option<Task<()>>,
    menu: Option<OpenMenu>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The tile that dragged files are over, by its key.
    held: Held<String>,
    _subscriptions: [Subscription; 6],
}

/// How much of a drive is used, from 0 to 1. `None` where its size isn't known.
fn used(drive: &Drive) -> Option<f32> {
    if drive.total == 0 {
        return None;
    }
    let used = drive.total.saturating_sub(drive.free);
    Some((glint_model::num::nearest_f32(used) / glint_model::num::nearest_f32(drive.total)).clamp(0., 1.))
}

impl HomePage {
    /// The page of this PC (`core_bridge::init` and `explorer::init` must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources = Rc::new(PcSources::new(cx));
        Self::with_sources(sources, window, cx)
    }

    /// The page with sources of your own (tests).
    pub fn with_sources(sources: Rc<dyn Sources>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let marks = marks::hub(cx);
        let subscriptions = [
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.observe_global::<state::UiState>(|_, cx| cx.notify()),
            // A part that comes back wasn't read while it was away.
            cx.observe_global::<Chosen>(Self::read),
            cx.observe_global::<Pins>(Self::read_pinned),
            cx.subscribe(&marks, |this, _, _: &TagsChanged, cx| {
                this.looked_for = None;
                cx.notify();
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read(cx);
                }
            }),
        ];
        let mut this = Self {
            sources,
            pinned: Vec::new(),
            recent: Vec::new(),
            has_read: HashSet::new(),
            turns: Turns::default(),
            marked: HashMap::new(),
            looked_for: None,
            looking: None,
            menu: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            held: Held::default(),
            _subscriptions: subscriptions,
        };
        this.read(cx);
        this
    }

    /// What has the keyboard while nothing on the page has it.
    #[must_use]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Reads what is pinned, what was used lately and what has a tag again, each shown as it comes, and none of it for
    /// a part that isn't shown.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        if Part::QuickAccess.is_shown(cx) {
            self.read_pinned(cx);
        }
        if Part::Recent.is_shown(cx) {
            self.read_recent(cx);
        }
        // Looked for as the page is drawn (`follow_tags`).
        self.looked_for = None;
        cx.notify();
    }

    fn read_pinned(&mut self, cx: &mut Context<Self>) {
        if !self.turns.begin(PINNED) {
            return;
        }
        let pinned = pins::read(&self.sources, cx);
        cx.spawn(async move |this, cx| {
            let pinned = pinned.await;
            this.update(cx, |this, cx| {
                // What was there stays where Windows can't say.
                if let Some(pinned) = pinned {
                    pins::seen(&pinned, cx);
                    this.pinned = pinned;
                }
                this.has_read.insert(Part::QuickAccess);
                if this.turns.end(PINNED) {
                    this.read_pinned(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_recent(&mut self, cx: &mut Context<Self>) {
        if !self.turns.begin(RECENT) {
            return;
        }
        let recent = self.sources.recent();
        cx.spawn(async move |this, cx| {
            let mut recent = recent.await;
            recent.truncate(MOST_RECENT);
            this.update(cx, |this, cx| {
                this.recent = recent;
                this.has_read.insert(Part::Recent);
                if this.turns.end(RECENT) {
                    this.read_recent(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn go(location: &Location, cx: &mut App) {
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.navigate(location.clone(), NavOptions::default(), cx);
        });
    }

    /// Files are dragged somewhere: over the tile `key` they may go into `location`.
    fn over_tile(
        &mut self,
        key: &String,
        (name, location): (&str, &Location),
        event: &DragMoveEvent<ExternalPaths>,
        cx: &mut Context<Self>,
    ) {
        let at = event.event.position;
        // The ones scrolled out of sight hear of it too.
        if !event.bounds.contains(&at) || !self.scroll.bounds().contains(&at) {
            self.held.leave(key, cx);
            return;
        }
        let takes = drops::answer(location, name, event, cx);
        let stays = None::<fn(&mut Self, &mut Context<Self>)>;
        self.held.enter(key.clone(), takes, Duration::ZERO, stays, cx);
    }

    /// A tile: a button's fill, and a press that opens `location`; the wheel's button opens it in a new tab, the right
    /// one and the menu key open its menu.
    fn tile(
        &self,
        key: String,
        name: SharedString,
        location: Location,
        p: &FilesPalette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (hover, held, ring) = (p.control_secondary, p.control_tertiary, p.accent);
        let (aside, pointed, chosen) = (location.clone(), location.clone(), location.clone());
        let (over, dropped, called) = (location.clone(), location.clone(), name.clone());
        let lit = self.held.lights(&key);
        // Where the tile was drawn, for the menu that the keyboard opens.
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        let letters = name.clone();
        let tile = div()
            .id(id_of("fg-home-tile", &key))
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .relative()
            .h(TILE_HEIGHT)
            .rounded(RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.control)
            .text_color(p.text)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .focus_visible(move |style| style.border_color(ring))
            .when(lit, |tile| drops::lit(tile, ring))
            .on_drag_move(cx.listener(move |this, event, _, cx| {
                this.over_tile(&key, (&called, &over), event, cx);
            }))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, _, cx| {
                this.held.let_go();
                cx.notify();
                drops::take(&dropped, files, cx);
            }))
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
                    // The page has a menu too.
                    cx.stop_propagation();
                    cx.emit(HomeEvent::ContextMenu(pointed.clone(), event.position));
                }),
            )
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                if asks_for_menu(event) {
                    cx.stop_propagation();
                    cx.emit(HomeEvent::ContextMenu(chosen.clone(), place.get().center()));
                }
            }))
            .on_mouse_up(MouseButton::Middle, move |_, _, cx| {
                explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_tab(aside.clone(), cx));
            });
        hop::pressed(tile, letters, move |_, _, cx| Self::go(&location, cx))
    }

    /// As many columns as cards of the width `least` fit, six at most, stretched over the page.
    fn columns(least: f32, window: &Window, cx: &App) -> u16 {
        let tabs = tab_column::width_in(window, cx).unwrap_or_default();
        let room = window.viewport_size().width - tabs - sidebar_taken(cx) - BESIDE * 4.;
        (2..=MOST_COLUMNS)
            .rev()
            .find(|&n| f32::from(room) >= f32::from(n) * (least + f32::from(GAP)))
            .unwrap_or(1)
    }

    fn quick_access(&self, window: &Window, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let explorer = explorer::explorer(cx).read(cx);
        let tiles = self.pinned.iter().map(|location| {
            let name = place::name(explorer, location);
            let picture = place::picture(place::glyph(explorer, location), PICTURE, cx);
            let pin = div().absolute().top(px(8.));
            let pin = if i18n::is_rtl() {
                pin.left(px(8.))
            } else {
                pin.right(px(8.))
            };
            self.tile(
                format!("pin/{}", location.fold_key()),
                name.clone(),
                location.clone(),
                p,
                cx,
            )
            .test_support()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .p(GAP)
            .child(picture)
            .child(div().max_w_full().text_size(TEXT).truncate().child(name))
            .child(pin.child(icon(IconName::Pin).size(px(12.)).text_color(p.text_secondary)))
        });
        div()
            .grid()
            .grid_cols(Self::columns(TILE_LEAST, window, cx))
            .gap(GAP)
            .children(tiles)
            .into_any_element()
    }

    fn drive_tile(&self, drive: &Drive, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name: SharedString = drive_name(drive).into();
        let glyph = place::drive_glyph(drive);
        let location = Location::parse(&drive.path);
        let free = used(drive).map(|used| {
            let said = t!(
                "{free} free of {total}",
                free = format_size(drive.free),
                total = format_size(drive.total)
            );
            (used, said)
        });
        let locked = drive.locked.then(place::locked);
        let described = free.as_ref().map(|(_, said)| said.clone()).or_else(|| locked.clone());
        let described = described.unwrap_or_default();
        let lines = col()
            .flex_1()
            .min_w_0()
            .justify_center()
            .gap(px(4.))
            .child(
                div()
                    .text_size(TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(name.clone()),
            )
            .children(free.map(|(used, said)| {
                col()
                    .gap(px(4.))
                    .child(Self::fullness(&drive.path, used, p))
                    .child(div().text_size(SMALL).truncate().child(said))
            }))
            .children(locked.map(|said| {
                div()
                    .text_size(SMALL)
                    .text_color(p.text_secondary)
                    .truncate()
                    .child(said)
            }));
        self.tile(format!("drive/{}", location.fold_key()), name, location, p, cx)
            .aria_description(described)
            .test_support()
            .flex_none()
            .w(DRIVE_WIDTH)
            .p(GAP)
            .child(
                row_start()
                    .size_full()
                    .gap(GAP)
                    .child(place::picture(glyph, PICTURE, cx))
                    .child(lines)
                    .children(
                        drive
                            .is_ejectable()
                            .then(|| eject::button(&format!("home/{}", drive.path), drive, p)),
                    ),
            )
            .into_any_element()
    }

    /// How full a drive is, as a bar on a hairline.
    fn fullness(key: &str, used: f32, p: &FilesPalette) -> impl IntoElement {
        let bar = div()
            .id(id_of("fg-home-used", key))
            .test_support()
            .absolute()
            .top_0()
            .h(FULL_HEIGHT)
            .w(relative(used))
            .rounded(px(1.5))
            .bg(p.accent);
        div()
            .id(id_of("fg-home-room", key))
            .test_support()
            .relative()
            .w_full()
            .h(FULL_HEIGHT)
            .child(
                div()
                    .absolute()
                    .top((FULL_HEIGHT - TRACK_HEIGHT) / 2.)
                    .w_full()
                    .h(TRACK_HEIGHT)
                    .bg(p.track),
            )
            .child(if i18n::is_rtl() { bar.right_0() } else { bar.left_0() })
    }

    fn drives(&self, wanted: fn(DriveKind) -> bool, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        let tiles: Vec<AnyElement> = explorer::explorer(cx)
            .read(cx)
            .drives()
            .iter()
            .filter(|drive| wanted(drive.kind))
            .map(|drive| self.drive_tile(drive, p, cx))
            .collect();
        (!tiles.is_empty()).then(|| row_start().flex_wrap().gap(GAP).children(tiles).into_any_element())
    }

    /// A part: its title, which folds it, and its contents while it is open.
    fn part(part: Part, contents: AnyElement, p: &FilesPalette, cx: &App) -> AnyElement {
        let open = part.is_open(cx);
        let sign = if open {
            IconName::ChevronUp
        } else {
            IconName::ChevronDown
        };
        let hover = p.subtle_secondary;
        col()
            .id(id_of("fg-home-part", part.key()))
            .role(Role::Group)
            .aria_label(part.title())
            .test_support()
            .gap(px(4.))
            .child(
                hop::pressed(
                    row_start()
                        .relative()
                        .id(id_of("fg-home-title", part.key()))
                        .role(Role::Button)
                        .aria_label(part.title())
                        .aria_expanded(open)
                        .tab_index(0)
                        .h(TITLE)
                        .gap(px(4.))
                        .rounded(RADIUS)
                        .hover(move |style| style.bg(hover))
                        .focus_visible(move |style| style.bg(hover))
                        .child(
                            row()
                                .size(TITLE)
                                .justify_center()
                                .child(icon(sign).size(CHEVRON).text_color(p.text_secondary)),
                        )
                        .child(
                            div()
                                .text_size(SMALL)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_secondary)
                                .child(part.title()),
                        ),
                    part.title(),
                    move |_, _, cx| part.turn(cx),
                )
                .test_support(),
            )
            .when(open, |part| part.child(contents))
            .into_any_element()
    }

    /// A part's contents; none where it has nothing to show.
    fn contents(&self, part: Part, window: &Window, p: &FilesPalette, cx: &Context<Self>) -> Option<AnyElement> {
        match part {
            Part::QuickAccess => (!self.pinned.is_empty()).then(|| self.quick_access(window, p, cx)),
            Part::Drives => self.drives(|kind| !matches!(kind, DriveKind::Network | DriveKind::Wsl), p, cx),
            Part::Network => self.drives(|kind| kind == DriveKind::Network, p, cx),
            Part::Tags => Some(self.tags(window, p, cx)),
            Part::Recent => {
                let some = self.recent.iter().any(|entry| can_open(entry, cx));
                some.then(|| self.recent(p, cx))
            }
        }
    }

    /// Whether it is known what `part` has to show.
    fn is_read(&self, part: Part, cx: &App) -> bool {
        match part {
            Part::QuickAccess | Part::Recent => self.has_read.contains(&part),
            Part::Drives | Part::Network => !explorer::explorer(cx).read(cx).drives().is_empty(),
            Part::Tags => true,
        }
    }

    /// What the page says when it is empty, and `says` why, with the way to more of it.
    fn nothing(says: SharedString, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (hover, held, ring) = (p.control_secondary, p.control_tertiary, p.accent);
        let place = Rc::new(Cell::new(Bounds::default()));
        let drawn = place.clone();
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .child(div().text_size(TEXT).text_color(p.text_secondary).child(says))
            .child(
                row()
                    .id("fg-home-choose")
                    .role(Role::Button)
                    .aria_label(t!("Choose widgets"))
                    .tab_index(0)
                    .test_support()
                    .relative()
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(RADIUS)
                    .border_1()
                    .border_color(p.card_stroke)
                    .bg(p.control)
                    .text_size(TEXT)
                    .text_color(p.text)
                    .hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(held))
                    .focus_visible(move |style| style.border_color(ring))
                    .child(
                        canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(t!("Choose widgets"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let under: Bounds<Pixels> = place.get();
                        this.open_page_menu(point(under.left(), under.bottom()), window, cx);
                    })),
            )
            .into_any_element()
    }
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.held.let_go();
        }
        self.follow_tags(cx);
        let p = palette(cx);
        let shown: Vec<Part> = PARTS.into_iter().filter(|part| part.is_shown(cx)).collect();
        let all_read = shown.iter().all(|part| self.is_read(*part, cx));
        let chosen = !shown.is_empty();
        let parts: Vec<AnyElement> = shown
            .into_iter()
            .filter_map(|part| Some(Self::part(part, self.contents(part, window, &p, cx)?, &p, cx)))
            .collect();
        let empty = (parts.is_empty() && all_read).then(|| {
            let says = if chosen {
                t!("The widgets that are turned on have nothing to show.")
            } else {
                t!("Every widget is turned off.")
            };
            Self::nothing(says, &p, cx)
        });
        col()
            .id("fg-home")
            .role(Role::Group)
            .aria_label(t!("Home page"))
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    // The press would take the keyboard from the menu again.
                    window.prevent_default();
                    this.open_page_menu(event.position, window, cx);
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if asks_for_menu(event) {
                    cx.stop_propagation();
                    let corner = this.scroll.bounds().origin;
                    this.open_page_menu(corner + point(BESIDE, BESIDE), window, cx);
                }
            }))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(BESIDE)
            .gap(BETWEEN)
            .children(parts)
            .children(empty)
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}
