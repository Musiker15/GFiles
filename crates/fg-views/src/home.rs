//! Files' home page, where Glint has This PC: what is pinned, the drives with how full they are, network drives, the
//! tags and the files used lately, each in a part that folds. Measures are Files v4.4's (`Views/HomePage.xaml`,
//! `UserControls/Widgets/`).

use crate::drops::{self, Held};
use crate::place;
use crate::sidebar::{asks_for_menu, find_marked, id_of, width as sidebar_width};
use crate::sources::{PcSources, Sources};
use fg_theme::{FilesPalette, palette};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::{self, NavOptions, drive_name};
use glint_explorer::state;
use glint_kit::kit::prelude::*;
use glint_kit::{art, i18n, t};
use glint_model::entries::FileEntry;
use glint_model::file_types::kind_of;
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::store::SavedSearch;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    QuickAccess,
    Drives,
    Network,
    Tags,
    Recent,
}

/// The page's parts, each with its word in the settings and its title.
#[must_use]
pub fn folds() -> Vec<(String, SharedString)> {
    [Part::QuickAccess, Part::Drives, Part::Network, Part::Tags, Part::Recent]
        .map(|part| (part.word(), part.title()))
        .into()
}

/// The page's parts, each with its key and its title.
#[must_use]
pub fn parts() -> Vec<(&'static str, SharedString)> {
    [Part::QuickAccess, Part::Drives, Part::Network, Part::Tags, Part::Recent]
        .map(|part| (part.key(), part.title()))
        .into()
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
}

impl EventEmitter<HomeEvent> for HomePage {}

/// The home page of a tab.
pub struct HomePage {
    sources: Rc<dyn Sources>,
    pinned: Vec<Location>,
    recent: Vec<FileEntry>,
    scroll: ScrollHandle,
    /// The tile that dragged files are over, by its key.
    held: Held<String>,
    _subscriptions: [Subscription; 2],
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
        let subscriptions = [
            cx.observe(&explorer, |_, _, cx| cx.notify()),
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
            scroll: ScrollHandle::new(),
            held: Held::default(),
            _subscriptions: subscriptions,
        };
        this.read(cx);
        this
    }

    /// Reads what is pinned and what was used lately again, each shown as it comes.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        let (pinned, recent) = (self.sources.pinned(), self.sources.recent());
        cx.spawn(async move |this, cx| {
            let pinned = pinned.await;
            this.update(cx, |this, cx| {
                this.pinned = pinned;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let mut recent = recent.await;
            recent.truncate(MOST_RECENT);
            this.update(cx, |this, cx| {
                this.recent = recent;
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
        div()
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
            .on_click(move |_, _, cx| Self::go(&location, cx))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &MouseDownEvent, _, cx| {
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
            })
    }

    fn quick_access(&self, window: &Window, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let explorer = explorer::explorer(cx).read(cx);
        // As many columns as tiles of the least width fit, six at most, stretched over the page.
        let room = window.viewport_size().width - sidebar_width(cx) - BESIDE * 4.;
        let columns = (2..=MOST_COLUMNS)
            .rev()
            .find(|&n| f32::from(room) >= f32::from(n) * (TILE_LEAST + f32::from(GAP)))
            .unwrap_or(1);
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
            .grid_cols(columns)
            .gap(GAP)
            .children(tiles)
            .into_any_element()
    }

    fn drive_tile(&self, drive: &Drive, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let name: SharedString = drive_name(drive).into();
        let glyph = place::Glyph::Drive(drive.kind);
        let location = Location::parse(&drive.path);
        let free = used(drive).map(|used| {
            let said = t!(
                "{free} free of {total}",
                free = format_size(drive.free),
                total = format_size(drive.total)
            );
            (used, said)
        });
        let described = free.as_ref().map(|(_, said)| said.clone()).unwrap_or_default();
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
                    .child(lines),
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

    fn tags(p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let labels = state::settings(cx).labels.iter().map(|label| {
            let search = find_marked(label);
            row_start()
                .id(id_of("fg-home-label", &label.name))
                .role(Role::Button)
                .aria_label(label.name.clone())
                .tab_index(0)
                .test_support()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(held))
                .focus_visible(move |style| style.bg(hover))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::Search(search.clone()))))
                .h(px(24.))
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(12.))
                .bg(p.control)
                .text_size(SMALL)
                .text_color(p.text)
                .child(div().size(px(8.)).rounded_full().bg(rgb(label.color)))
                .child(label.name.clone())
        });
        row_start().flex_wrap().gap(GAP).children(labels).into_any_element()
    }

    fn recent(&self, p: &FilesPalette, cx: &App) -> AnyElement {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let lines = self.recent.iter().enumerate().map(|(at, entry)| {
            let opened = entry.clone();
            let folder: SharedString = entry
                .path
                .parent()
                .map(|folder| Location::from_path(folder).text().into_owned())
                .unwrap_or_default()
                .into();
            row_start()
                .id(("fg-home-recent", at))
                .role(Role::Button)
                .aria_label(entry.name.clone())
                .aria_description(folder.clone())
                .tab_index(0)
                .test_support()
                .h(LINE)
                .px(GAP)
                .gap(px(14.))
                .rounded(RADIUS)
                .text_color(p.text)
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(held))
                .focus_visible(move |style| style.bg(hover))
                .child(div().flex_none().child(art::kind(kind_of(entry), SIGN, cx)))
                .child(
                    div()
                        .flex_initial()
                        .min_w_0()
                        .text_size(TEXT)
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(SMALL)
                        .text_color(p.text_secondary)
                        .truncate()
                        .child(folder),
                )
                .on_click(move |_, _, cx| {
                    explorer::explorer(cx).update(cx, |e, cx| e.open_entry(&opened, cx).detach());
                })
        });
        col().children(lines).into_any_element()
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
                row_start()
                    .id(id_of("fg-home-title", part.key()))
                    .role(Role::Button)
                    .aria_label(part.title())
                    .aria_expanded(open)
                    .tab_index(0)
                    .test_support()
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
                    )
                    .on_click(move |_, _, cx| part.turn(cx)),
            )
            .when(open, |part| part.child(contents))
            .into_any_element()
    }
}

impl Render for HomePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.held.let_go();
        }
        let p = palette(cx);
        let local = |kind| !matches!(kind, DriveKind::Network | DriveKind::Wsl);
        let parts = [
            (!self.pinned.is_empty()).then(|| (Part::QuickAccess, self.quick_access(window, &p, cx))),
            self.drives(local, &p, cx).map(|drives| (Part::Drives, drives)),
            self.drives(|kind| kind == DriveKind::Network, &p, cx)
                .map(|drives| (Part::Network, drives)),
            Some((Part::Tags, Self::tags(&p, cx))),
            (!self.recent.is_empty()).then(|| (Part::Recent, self.recent(&p, cx))),
        ];
        col()
            .id("fg-home")
            .role(Role::Group)
            .aria_label(t!("Home page"))
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(BESIDE)
            .gap(BETWEEN)
            .children(
                parts
                    .into_iter()
                    .flatten()
                    .map(|(part, contents)| Self::part(part, contents, &p, cx)),
            )
    }
}
