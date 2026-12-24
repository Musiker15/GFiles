//! Files' sidebar: the home page, what is pinned, the libraries, the drives, the cloud folders, the network, Linux and
//! the tags, as a tree in a card of its own. What to show is worked out in [`model`]; this draws it and answers the
//! pointer and the keyboard. Measures are Files v4.4's (`Files.App.Controls/Sidebar/SidebarStyles.xaml`, `SidebarView.xaml`).

mod menu;
pub mod model;

use crate::choices::{Chosen, choices};
use crate::drops::{self, Held, OPENS_ROW};
use crate::place::{self, Glyph};
use crate::settings;
use crate::sources::{CloudFolder, LibraryPlace, Marked, PcSources, Sources};
use fg_theme::{FilesPalette, palette};
use glint_core::fsx::DriveKind;
use glint_explorer::explorer::tags::{self, Tags, TagsChanged};
use glint_explorer::explorer::{self, Fut, NavOptions};
use glint_explorer::state::{self, UiState};
use glint_kit::kit::prelude::*;
use glint_kit::{actions, i18n, t, theme};
use glint_model::entries::LeftOut;
use glint_model::location::Location;
use glint_model::marks::Label;
use glint_model::store::{SavedSearch, Settings};
use glint_views::components::hop::{self, Kind, Mark};
use glint_views::components::menus::OpenMenu;
use glint_views::components::sidebar::{label_search, tag_search};
use model::{Children, Input as Shown, Item, Picture, Row, Section, Target};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The width it starts with, and the least and the most it can be dragged to (`AppearanceSettingsService.cs:17-19`,
/// `Constants.cs:77-79`).
const WIDTH: Pixels = px(255.);
const NARROWEST: Pixels = px(180.);
const WIDEST: Pixels = px(500.);
/// The card: its corners and the air round it (`SidebarView.xaml:362-371`).
const RADIUS: Pixels = px(8.);
/// A row, and the pill in it (`SidebarStyles.xaml:44-81`).
const ROW: Pixels = px(32.);
const PILL_AIR: Pixels = px(2.);
const PILL_RADIUS: Pixels = px(4.);
const ENDS: Pixels = px(4.);
/// Each level starts this much further in (`SidebarItem.Properties.cs:58-61`).
const STEP: f32 = 16.;
/// The chevron's column, its sign, the picture and the air round the name (`SidebarStyles.xaml:82-169`).
const CHEVRON_ROOM: Pixels = px(16.);
const CHEVRON: Pixels = px(10.);
const PICTURE: Pixels = px(16.);
const NAME_AIR: Pixels = px(8.);
const TEXT: Pixels = px(14.);
/// The accent bar of the item shown (`SidebarStyles.xaml:98-109`).
const BAR_WIDTH: Pixels = px(3.);
const BAR_HEIGHT: Pixels = px(16.);
const BAR_RADIUS: Pixels = px(2.);
/// The air before a section that follows an open one (`FlatSidebarItem.cs:33-35`).
const SECTION_GAP: Pixels = px(12.);
/// The strip at the end edge that is dragged to make the sidebar wider.
const HANDLE: Pixels = px(6.);
/// The most folders of one folder that are shown: the tree is a way to a place, not a listing.
const MOST_FOLDERS: usize = 500;
/// The most tags under the labels.
const MOST_TAGS: usize = 10;

/// What the sidebar asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum FilesSidebarEvent {
    /// Finds what has a label or a tag.
    Search(SavedSearch),
    /// Opens every file that this finds.
    OpenAll(SavedSearch),
    /// The menu of this place, at this point of the window.
    ContextMenu(Location, Point<Pixels>),
    /// A place was opened: the files want the keyboard.
    Opened,
}

/// How wide the sidebar is, in every window of the app.
struct Width(Pixels);

impl Global for Width {}

/// How wide the sidebar is.
#[must_use]
pub fn width(cx: &App) -> Pixels {
    cx.try_global::<Width>().map_or(WIDTH, |width| width.0)
}

/// Makes the sidebar this wide, within Files' bounds.
pub fn set_width(cx: &mut App, width: Pixels) {
    cx.set_global(Width(width.clamp(NARROWEST, WIDEST)));
    cx.refresh_windows();
}

/// The drag of the sidebar's edge.
struct ResizeDrag;

/// Drawn under the pointer while the edge is dragged: nothing.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The sidebar of a window.
pub struct FilesSidebar {
    sources: Rc<dyn Sources>,
    tags: Entity<Tags>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    pinned: Vec<Location>,
    cloud: Vec<CloudFolder>,
    libraries: Vec<LibraryPlace>,
    /// The open items, by key, with what is in them.
    open: HashMap<String, Children>,
    /// Whether hidden items show, and what is left out besides, as the open items were read.
    showing: (bool, LeftOut),
    /// The item pressed last: of several rows for the place shown, it is the one marked.
    chosen: Option<String>,
    /// The row the keyboard is on, and its key: rows that come or go above it move it, not the keyboard.
    at: usize,
    at_key: String,
    /// The row that dragged files are over, by its key.
    held: Held<String>,
    /// A menu of its own, while it is open.
    menu: Option<OpenMenu>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<FilesSidebarEvent> for FilesSidebar {}

impl Focusable for FilesSidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The sections that can be switched off, each with its key and its title.
#[must_use]
pub fn sections() -> Vec<(&'static str, SharedString)> {
    Section::SWITCHED
        .map(|section| (section.key(), FilesSidebar::title(section)))
        .into()
}

/// The settings' word for a folded section: Glint keeps its own by their titles, these stand apart from them.
fn folded_word(section: Section) -> String {
    format!("files:{}", section.key())
}

/// The sections that fold, each with its word in the settings and its title.
#[must_use]
pub fn folds() -> Vec<(String, SharedString)> {
    Section::SWITCHED
        .map(|section| (folded_word(section), FilesSidebar::title(section)))
        .into()
}

impl FilesSidebar {
    /// The sidebar of this PC (`core_bridge::init` and `explorer::init` must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources = Rc::new(PcSources::new(cx));
        Self::with_sources(sources, window, cx)
    }

    /// The sidebar with sources of your own (tests).
    pub fn with_sources(sources: Rc<dyn Sources>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let tags = tags::hub(cx);
        let subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.subscribe(&tags, |_, _, _: &TagsChanged, cx| cx.notify()),
            // A section that comes back wasn't read while it was away.
            cx.observe_global::<Chosen>(Self::read),
            // Hidden items shown or left out: what is open is read again.
            cx.observe_global::<UiState>(Self::follow_showing),
            // What is pinned changes in File Explorer, while another window is in front.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read(cx);
                }
            }),
        ];
        let mut this = Self {
            sources,
            tags,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            scroll: ScrollHandle::new(),
            pinned: Vec::new(),
            cloud: Vec::new(),
            libraries: Vec::new(),
            open: HashMap::new(),
            showing: (state::settings(cx).show_hidden, LeftOut::now()),
            chosen: None,
            at: 0,
            at_key: String::new(),
            held: Held::default(),
            menu: None,
            _subscriptions: subscriptions,
        };
        this.read(cx);
        this
    }

    /// Reads what is pinned, the cloud folders and the libraries again, each shown as it comes. A section that is
    /// hidden isn't read.
    fn read(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let hidden = &choices(cx).hidden_sections;
        let [pinned, cloud, libraries] =
            [Section::Pinned, Section::Cloud, Section::Library].map(|section| !hidden.contains(section.key()));
        if pinned {
            self.read_pinned(cx);
        }
        if cloud {
            self.read_cloud(cx);
        }
        if libraries {
            self.read_libraries(cx);
        }
    }

    fn read_pinned(&self, cx: &mut Context<Self>) {
        let pinned = self.sources.pinned();
        cx.spawn(async move |this, cx| {
            let pinned = pinned.await;
            this.update(cx, |this, cx| {
                this.pinned = pinned;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_cloud(&self, cx: &mut Context<Self>) {
        let cloud = self.sources.cloud();
        cx.spawn(async move |this, cx| {
            let cloud = cloud.await;
            this.update(cx, |this, cx| {
                this.cloud = cloud;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_libraries(&self, cx: &mut Context<Self>) {
        let libraries = self.sources.libraries();
        cx.spawn(async move |this, cx| {
            let libraries = libraries.await;
            this.update(cx, |this, cx| {
                // An open one shows the folders it has now.
                for library in &libraries {
                    if let Some(children) = this.open.get_mut(&key_of_library(library)) {
                        *children = Children::Ready(library.folders.clone());
                    }
                }
                this.libraries = libraries;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn input(&self, cx: &App) -> Shown {
        let explorer = explorer::explorer(cx).read(cx);
        let place = |location: &Location, opens: bool| Item {
            name: place::name(explorer, location).to_string(),
            picture: Picture::Place(place::glyph(explorer, location)),
            target: Target::Place(location.clone()),
            opens,
        };
        let drives = |wanted: fn(DriveKind) -> bool| -> Vec<Item> {
            explorer
                .drives()
                .iter()
                .filter(|drive| wanted(drive.kind))
                .map(|drive| place(&Location::parse(&drive.path), true))
                .collect()
        };
        let labels = state::settings(cx).labels.iter().map(|label| Item {
            name: label.name.clone(),
            picture: Picture::Dot(Some(label.color)),
            target: Target::Label(label.name.clone()),
            opens: false,
        });
        let tags = self.tags.read(cx).recent().iter().take(MOST_TAGS).map(|tag| Item {
            name: tag.clone(),
            picture: Picture::Dot(None),
            target: Target::Tag(tag.clone()),
            opens: false,
        });
        Shown {
            pinned: self.pinned.iter().map(|location| place(location, false)).collect(),
            library: self
                .libraries
                .iter()
                .map(|library| Item {
                    name: library.name.clone(),
                    picture: Picture::Place(place::glyph(explorer, &library.folder)),
                    target: target_of(library),
                    opens: true,
                })
                .collect(),
            drives: drives(|kind| !matches!(kind, DriveKind::Network | DriveKind::Wsl)),
            cloud: self
                .cloud
                .iter()
                .map(|folder| Item {
                    name: folder.name.clone(),
                    picture: Picture::Cloud,
                    target: Target::Place(Location::from_path(&folder.path)),
                    opens: true,
                })
                .collect(),
            network: drives(|kind| kind == DriveKind::Network),
            wsl: drives(|kind| kind == DriveKind::Wsl),
            tags: labels.chain(tags).collect(),
        }
    }

    fn folded(cx: &App) -> HashSet<Section> {
        let words = &state::settings(cx).sidebar_folded;
        Section::SWITCHED
            .into_iter()
            .filter(|section| words.contains(&folded_word(*section)))
            .collect()
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        model::rows(
            &self.input(cx),
            &choices(cx).hidden_sections,
            &Self::folded(cx),
            &self.open,
        )
    }

    /// Which row stands for the place shown: the one pressed, if it does, else the first.
    fn current(&self, rows: &[Row], cx: &App) -> Option<usize> {
        let tab = explorer::explorer(cx).read(cx).active_tab()?;
        if settings::shows(tab, cx) {
            // The line at the foot stands for them.
            return None;
        }
        let shown = tab.location.clone();
        if shown.is_this_pc() {
            return Some(0);
        }
        let stands = |row: &Row| place_of(row).is_some_and(|place| place.same(&shown));
        let chosen = rows
            .iter()
            .position(|row| matches!(row, Row::Item { key, .. } if Some(key) == self.chosen.as_ref()) && stands(row));
        chosen.or_else(|| rows.iter().position(stands))
    }

    fn fold(section: Section, cx: &mut Context<Self>) {
        let word = folded_word(section);
        state::update(cx, |settings| {
            let before = settings.sidebar_folded.len();
            settings.sidebar_folded.retain(|folded| *folded != word);
            if settings.sidebar_folded.len() == before {
                settings.sidebar_folded.push(word);
            }
        });
        cx.notify();
    }

    /// Shows the folders in the item `key`, or hides them. They are read in the background, but for those of a library,
    /// which are known.
    fn toggle(&mut self, key: &str, location: &Location, cx: &mut Context<Self>) {
        if self.open.remove(key).is_some() {
            cx.notify();
            return;
        }
        if let Some(library) = self.libraries.iter().find(|library| key_of_library(library) == key) {
            self.open
                .insert(key.to_string(), Children::Ready(library.folders.clone()));
            cx.notify();
            return;
        }
        self.open.insert(key.to_string(), Children::Loading);
        cx.notify();
        self.read_folders(key, location, cx);
    }

    /// Reads the folders in every open item again once lists leave out something else than they did.
    fn follow_showing(&mut self, cx: &mut Context<Self>) {
        let showing = (state::settings(cx).show_hidden, LeftOut::now());
        if std::mem::replace(&mut self.showing, showing) == showing {
            return;
        }
        for row in self.rows(cx) {
            if let Row::Item {
                key, item, open: true, ..
            } = &row
                && let Target::Place(location) = &item.target
            {
                self.read_folders(key, location, cx);
            }
        }
    }

    /// Reads the folders in `location` for the open item `key`.
    fn read_folders(&self, key: &str, location: &Location, cx: &mut Context<Self>) {
        let folders = self.sources.folders(location, state::settings(cx).show_hidden);
        let key = key.to_string();
        cx.spawn(async move |this, cx| {
            let found = folders.await.map_or(Children::Failed, |mut folders| {
                folders.truncate(MOST_FOLDERS);
                Children::Ready(folders)
            });
            this.update(cx, |this, cx| {
                // Closed meanwhile: it stays closed.
                if let Some(children) = this.open.get_mut(&key) {
                    *children = found;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_place(location: &Location, cx: &mut Context<Self>) {
        explorer::explorer(cx).update(cx, |explorer, cx| {
            explorer.navigate(location.clone(), NavOptions::default(), cx);
        });
        cx.emit(FilesSidebarEvent::Opened);
    }

    /// A press on `row`, or Enter on it.
    fn press(&mut self, row: &Row, cx: &mut Context<Self>) {
        match row {
            Row::Heading {
                section: Section::Home, ..
            } => Self::open_place(&Location::default(), cx),
            Row::Heading { section, .. } => Self::fold(*section, cx),
            Row::Item { key, item, .. } => {
                self.chosen = Some(key.clone());
                match &item.target {
                    Target::Place(location) | Target::Library { folder: location, .. } => {
                        Self::open_place(location, cx);
                    }
                    Target::Label(_) | Target::Tag(_) => {
                        if let Some(search) = Self::finds(item, cx) {
                            cx.emit(FilesSidebarEvent::Search(search));
                        }
                    }
                }
            }
            Row::Note { .. } => {}
        }
    }

    /// The search for what has the label or the tag that `item` stands for.
    fn finds(item: &Item, cx: &App) -> Option<SavedSearch> {
        match &item.target {
            Target::Label(name) => {
                let label = state::settings(cx).labels.iter().find(|label| label.name == *name);
                Some(label.map_or_else(|| label_search(name), find_marked))
            }
            Target::Tag(name) => Some(tag_search(name)),
            Target::Place(_) | Target::Library { .. } => None,
        }
    }

    /// Every file and folder that `search` for a label or a tag finds, as the settings have searches find them.
    pub fn all_marked(&self, search: &SavedSearch, cx: &App) -> Fut<Marked> {
        let settings = state::settings(cx);
        let left_out = left_out(settings);
        self.sources
            .marked(&search.query, usize::MAX, settings.show_hidden, left_out)
    }

    /// Puts the keyboard on row `at`.
    fn go(&mut self, at: usize, rows: &[Row]) {
        self.at = at.min(rows.len().saturating_sub(1));
        self.at_key = rows.get(self.at).map(Row::key).unwrap_or_default();
    }

    /// Finds the keyboard's row again among `rows`: by its key, or where it was if that one is gone.
    fn find_again(&mut self, rows: &[Row]) {
        let at = rows.iter().position(|row| row.key() == self.at_key);
        self.go(at.unwrap_or(self.at), rows);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let last = rows.len().saturating_sub(1);
        let (inward, outward) = if i18n::is_rtl() {
            ("left", "right")
        } else {
            ("right", "left")
        };
        let key = event.keystroke.key.as_str();
        self.find_again(&rows);
        let row = rows.get(self.at).cloned();
        match key {
            "up" => self.go(self.at.saturating_sub(1), &rows),
            "down" => self.go(self.at + 1, &rows),
            "home" => self.go(0, &rows),
            "end" => self.go(last, &rows),
            "enter" | "space" => {
                if let Some(row) = row {
                    self.press(&row, cx);
                }
            }
            _ if asks_for_menu(event) => {
                if let (Some(row), Some(bounds)) = (row, self.scroll.bounds_for_item(self.at)) {
                    self.open_menu(Some(&row), bounds.center(), window, cx);
                }
            }
            _ if key == inward || key == outward => match row {
                Some(Row::Heading { section, open, .. }) if section != Section::Home && open == (key == outward) => {
                    Self::fold(section, cx);
                }
                Some(Row::Item {
                    key: id, item, open, ..
                }) if item.opens && open == (key == outward) => {
                    if let Some(location) = item.target.place() {
                        self.toggle(&id, location, cx);
                    }
                }
                _ => {}
            },
            _ => return,
        }
        cx.stop_propagation();
        self.scroll.scroll_to_item(self.at);
        cx.notify();
    }

    fn title(section: Section) -> SharedString {
        match section {
            Section::Home => t!("Home page"),
            Section::Pinned => t!("Pinned"),
            Section::Library => t!("Libraries"),
            Section::Drives => t!("Drives"),
            Section::Cloud => t!("Cloud drives"),
            Section::Network => t!("Network"),
            Section::Wsl => t!("WSL"),
            Section::Tags => t!("Tags"),
        }
    }

    /// The sign of a section.
    fn sign(section: Section) -> IconName {
        match section {
            Section::Home => IconName::House,
            Section::Pinned => IconName::Pin,
            Section::Library => IconName::Library,
            Section::Drives => IconName::HardDrive,
            Section::Cloud => IconName::Cloud,
            Section::Network => IconName::Globe,
            Section::Wsl => IconName::Terminal,
            Section::Tags => IconName::Tag,
        }
    }

    /// The same as it is drawn, in the color Files gives it.
    fn section_sign(section: Section, p: &FilesPalette, cx: &App) -> AnyElement {
        let tone = match section {
            Section::Home => return place::picture(Glyph::Home, PICTURE, cx),
            Section::Pinned => theme::hsl(200., 85., 50.),
            Section::Library => theme::hsl(42., 90., 50.),
            Section::Drives | Section::Wsl => p.text_secondary,
            Section::Cloud => theme::hsl(262., 75., 65.),
            Section::Network => theme::hsl(150., 60., 42.),
            Section::Tags => theme::hsl(32., 90., 55.),
        };
        icon(Self::sign(section))
            .size(PICTURE)
            .text_color(tone)
            .into_any_element()
    }

    fn item_sign(picture: Picture, p: &FilesPalette, cx: &App) -> AnyElement {
        match picture {
            Picture::Place(glyph) => place::picture(glyph, PICTURE, cx),
            Picture::Cloud => icon(IconName::Cloud)
                .size(PICTURE)
                .text_color(theme::hsl(206., 90., 52.))
                .into_any_element(),
            Picture::Dot(Some(color)) => div()
                .size(PICTURE)
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(10.)).rounded_full().bg(rgb(color)))
                .into_any_element(),
            Picture::Dot(None) => icon(IconName::Tag)
                .size(PICTURE)
                .text_color(p.text_secondary)
                .into_any_element(),
        }
    }

    fn chevron(open: bool, p: &FilesPalette) -> Icon {
        let closed = if i18n::is_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        };
        icon(if open { IconName::ChevronDown } else { closed })
            .size(CHEVRON)
            .text_color(p.text_secondary)
    }

    /// Whether the pointer is on a row: the ones scrolled out of sight hear of a drag too.
    fn on_row(&self, event: &DragMoveEvent<ExternalPaths>) -> bool {
        let at = event.event.position;
        event.bounds.contains(&at) && self.scroll.bounds().contains(&at)
    }

    /// Files are dragged somewhere. Over an item they may go into its folder, and a closed one opens after a while.
    fn over_item(&mut self, row: &Row, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let Row::Item { key, item, open, .. } = row else { return };
        if !self.on_row(event) {
            self.held.leave(key, cx);
            return;
        }
        let place = place_of(row);
        let takes = place
            .as_ref()
            .is_some_and(|place| drops::answer(place, &item.name, event, cx));
        let opens = place.filter(|_| item.opens && !open).map(|place| {
            let key = key.clone();
            move |this: &mut Self, cx: &mut Context<Self>| {
                if !this.open.contains_key(&key) {
                    this.toggle(&key, &place, cx);
                }
            }
        });
        self.held.enter(key.clone(), takes, OPENS_ROW, opens, cx);
    }

    /// Files are dragged somewhere. Over the title of a folded section they open it after a while.
    fn over_heading(&mut self, row: &Row, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let Row::Heading { section, open, .. } = *row else {
            return;
        };
        if !self.on_row(event) {
            self.held.leave(&row.key(), cx);
            return;
        }
        let opens = (section != Section::Home && !open).then_some(move |_: &mut Self, cx: &mut Context<Self>| {
            if Self::folded(cx).contains(&section) {
                Self::fold(section, cx);
            }
        });
        self.held.enter(row.key(), false, OPENS_ROW, opens, cx);
    }

    /// The shape every row has: the pill, its fills, the accent bar of the place shown, and the keyboard's ring.
    fn shell(id: ElementId, bar: ElementId, look: Look, p: &FilesPalette) -> Stateful<Div> {
        let (fill, hover, held) = if look.current {
            (Some(p.control), p.control_secondary, p.control_tertiary)
        } else {
            (None, p.subtle_secondary, p.subtle_tertiary)
        };
        row_start()
            .id(id)
            .role(Role::TreeItem)
            .aria_selected(look.current)
            .relative()
            .flex_none()
            .h(ROW - PILL_AIR * 2.)
            .my(PILL_AIR)
            .mx(ENDS)
            .rounded(PILL_RADIUS)
            .text_size(TEXT)
            .text_color(p.text)
            .when_some(fill, Styled::bg)
            .hover(move |style| style.bg(hover))
            .active(move |style| style.bg(held))
            .when(look.current, |row| {
                let holder = div().absolute().top_0().bottom_0().flex().items_center();
                let holder = if i18n::is_rtl() {
                    holder.right_0()
                } else {
                    holder.left_0()
                };
                row.child(
                    holder.child(
                        div()
                            .id(bar)
                            .test_support()
                            .w(BAR_WIDTH)
                            .h(BAR_HEIGHT)
                            .rounded(BAR_RADIUS)
                            .bg(p.accent),
                    ),
                )
            })
            .when(look.keyboard, |row| {
                row.border_1().border_color(p.accent).aria_active_descendant()
            })
    }

    /// Air as wide as `depth` levels, with the chevron's column after it.
    fn indent(depth: usize) -> Div {
        let levels = glint_model::num::nearest_f32(depth);
        div().flex_none().w(BAR_WIDTH + px(STEP * levels))
    }

    /// What stands before a row's name: the air of its depth, the chevron's column with `chevron` in it, its sign.
    fn start(depth: usize, chevron: Option<AnyElement>, sign: AnyElement) -> [Div; 3] {
        [
            Self::indent(depth),
            row()
                .flex_none()
                .w(CHEVRON_ROOM)
                .h_full()
                .justify_center()
                .children(chevron),
            div().flex_none().mx(px(4.)).child(sign),
        ]
    }

    fn draw_heading(at: usize, row: &Row, look: Look, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        let Row::Heading { section, open, gap } = *row else {
            return Empty.into_any_element();
        };
        let title = Self::title(section);
        let home = section == Section::Home;
        let (pressed, over) = (row.clone(), row.clone());
        let line = Self::shell(
            id_of("fg-side", section.key()),
            id_of("fg-side-bar", section.key()),
            look,
            p,
        )
        .aria_label(title.clone())
        .when(!home, |line| line.aria_expanded(open))
        .test_support()
        .when(gap, |line| line.mt(SECTION_GAP + PILL_AIR));
        let chevron = (!home).then(|| Self::chevron(open, p).into_any_element());
        line.children(Self::start(0, chevron, Self::section_sign(section, p, cx)))
            .child(Self::name(title).when(!home, |name| name.font_weight(FontWeight::SEMIBOLD)))
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_heading(&over, event, cx)))
            .on_click(cx.listener(move |this, _, _, cx| this.click(at, &pressed, cx)))
            .on_mouse_down(MouseButton::Right, Self::asks(row, cx))
            .map(|line| Self::hop(line, at, row, Self::title(section), cx))
            .into_any_element()
    }

    /// The right button on `row`: its menu, and not the one of the empty part.
    fn asks(row: &Row, cx: &Context<Self>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        let row = row.clone();
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            // The press would take the keyboard from the menu again.
            window.prevent_default();
            this.open_menu(Some(&row), event.position, window, cx);
        })
    }

    /// A press on a row: the keyboard's place in the sidebar is there from now on.
    fn click(&mut self, at: usize, row: &Row, cx: &mut Context<Self>) {
        self.at = at;
        self.at_key = row.key();
        self.press(row, cx);
    }

    /// The row as a target of hop mode, whose letters press it.
    fn hop<E: ParentElement>(line: E, at: usize, row: &Row, name: SharedString, cx: &Context<Self>) -> E {
        hop::mark(line, || {
            let (sidebar, row) = (cx.entity().downgrade(), row.clone());
            Mark::new(Kind::Place, cx.entity_id().as_u64(), name, move |_, cx| {
                sidebar.update(cx, |this, cx| this.click(at, &row, cx)).ok();
            })
        })
    }

    fn name(name: SharedString) -> Div {
        div().flex_1().min_w_0().mx(NAME_AIR).truncate().child(name)
    }

    /// The arrow that opens an item into its folders.
    fn opener(key: &str, location: Location, open: bool, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        let id = id_of("fg-side-chevron", key);
        let key = key.to_string();
        row()
            .id(id)
            .test_support()
            .size_full()
            .justify_center()
            .child(Self::chevron(open, p))
            .on_click(cx.listener(move |this, _, _, cx| {
                // Not the row's own press, which would open the folder.
                cx.stop_propagation();
                this.toggle(&key, &location, cx);
            }))
            .into_any_element()
    }

    fn draw_item(at: usize, row: &Row, look: Look, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        let Row::Item { key, depth, item, open } = row else {
            return Empty.into_any_element();
        };
        let (pressed, over) = (row.clone(), row.clone());
        let place = place_of(row);
        let chevron = place
            .clone()
            .filter(|_| item.opens)
            .map(|location| Self::opener(key, location, *open, p, cx));
        let (tab, dropped) = (place.clone(), place);
        let name: SharedString = item.name.clone().into();
        let line = Self::shell(id_of("fg-side", key), id_of("fg-side-bar", key), look, p)
            .aria_label(name.clone())
            .aria_level(depth + 1)
            .when(item.opens, |line| line.aria_expanded(*open))
            .when(look.lit, |line| drops::lit(line, p.accent))
            .test_support();
        line.children(Self::start(*depth, chevron, Self::item_sign(item.picture, p, cx)))
            .child(Self::name(name))
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_item(&over, event, cx)))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, _, cx| {
                this.held.let_go();
                cx.notify();
                if let Some(place) = &dropped {
                    drops::take(place, files, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.click(at, &pressed, cx)))
            .map(|line| Self::hop(line, at, row, item.name.clone().into(), cx))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |_, _, _, cx| {
                    if let Some(location) = tab.clone() {
                        explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_tab(location, cx));
                    }
                }),
            )
            .on_mouse_down(MouseButton::Right, Self::asks(row, cx))
            .into_any_element()
    }

    fn draw_note(key: &str, depth: usize, failed: bool, p: &FilesPalette) -> AnyElement {
        let said = if failed {
            t!("Can't open this folder")
        } else {
            t!("Loading…")
        };
        row_start()
            .id(id_of("fg-side-note", key))
            .role(Role::Status)
            .aria_label(said.clone())
            .test_support()
            .flex_none()
            .h(ROW)
            .mx(ENDS)
            .text_size(TEXT)
            .text_color(p.text_secondary)
            .child(Self::indent(depth))
            .child(div().flex_none().w(CHEVRON_ROOM))
            .child(Self::name(said))
            .into_any_element()
    }

    fn draw(at: usize, row: &Row, look: Look, p: &FilesPalette, cx: &mut Context<Self>) -> AnyElement {
        match row {
            Row::Heading { .. } => Self::draw_heading(at, row, look, p, cx),
            Row::Item { .. } => Self::draw_item(at, row, look, p, cx),
            Row::Note { key, depth, failed } => Self::draw_note(key, *depth, *failed, p),
        }
    }

    /// Settings, under a line at the foot of the card, in line with the sections' titles (`MainPage.xaml:304-337`).
    fn footer(p: &FilesPalette, cx: &App) -> impl IntoElement + use<> {
        let tab = explorer::explorer(cx).read(cx).active_tab();
        let look = Look {
            current: tab.is_some_and(|tab| settings::shows(tab, cx)),
            keyboard: false,
            lit: false,
        };
        let hover = p.subtle_secondary;
        let sign = icon(IconName::Settings).size(PICTURE).into_any_element();
        let settings = Self::shell("fg-side-settings".into(), "fg-side-settings-bar".into(), look, p)
            .role(Role::Button)
            .aria_label(t!("Settings"))
            .tab_index(0)
            .test_support()
            .focus_visible(move |style| style.bg(hover))
            .children(Self::start(0, None, sign))
            .child(Self::name(t!("Settings")))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(actions::OpenSettings), cx));
        col()
            .flex_none()
            .py(px(2.))
            .child(div().h(px(1.)).mx(ENDS).bg(p.divider))
            .child(settings)
    }

    /// The strip that is dragged to make the sidebar wider or narrower. A double click gives it its own width back.
    fn handle() -> impl IntoElement {
        let strip = div()
            .id("fg-side-handle")
            .test_support()
            .absolute()
            .top_0()
            .bottom_0()
            .w(HANDLE)
            .cursor_col_resize()
            .on_drag(ResizeDrag, |_, _, _, cx| cx.new(|_| NoGhost))
            .on_click(|event, _, cx| {
                if event.click_count() == 2 {
                    set_width(cx, WIDTH);
                }
            });
        if i18n::is_rtl() {
            strip.left_0()
        } else {
            strip.right_0()
        }
    }
}

/// How a row stands among the others.
#[derive(Clone, Copy)]
struct Look {
    /// It stands for the place shown.
    current: bool,
    /// The keyboard is on it.
    keyboard: bool,
    /// Dragged files are over it, and would go into it.
    lit: bool,
}

/// Whether a key asks for the menu of what the keyboard is on: the menu key, or Shift+F10.
pub(crate) fn asks_for_menu(event: &KeyDownEvent) -> bool {
    let (key, modifiers) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
    match key {
        "menu" => !modifiers.modified(),
        "f10" => modifiers == Modifiers::shift(),
        _ => false,
    }
}

/// The place a row stands for. A label or a tag is none, nor is a section's title.
fn place_of(row: &Row) -> Option<Location> {
    match row {
        Row::Item { item, .. } => item.target.place().cloned(),
        Row::Heading { .. } | Row::Note { .. } => None,
    }
}

fn target_of(library: &LibraryPlace) -> Target {
    Target::Library {
        file: library.file.clone(),
        folder: library.folder.clone(),
    }
}

/// The key of a library's row.
#[must_use]
pub fn key_of_library(library: &LibraryPlace) -> String {
    target_of(library).key(Section::Library.key())
}

/// An element's id: what it is, and the row's key.
#[must_use]
pub fn id_of(what: &str, key: &str) -> ElementId {
    ElementId::from(format!("{what}:{key}"))
}

/// The folders where nothing is looked for what has a tag: those of the settings, and what was deleted.
pub(crate) fn left_out(settings: &Settings) -> Vec<String> {
    /// The folder of what was deleted, on every drive.
    const BIN: &str = "$Recycle.Bin";
    settings
        .find_exclusions
        .iter()
        .cloned()
        .chain([BIN.to_string()])
        .collect()
}

/// What a press on `label` searches for: what has it, on every drive. An item has one label and any number of tags, so
/// the label counts as a tag too, and so do the names it was called before.
pub(crate) fn find_marked(label: &Label) -> SavedSearch {
    // `tag:` takes a comma for the end of a name. Both take a semicolon for it, and drop quotes.
    let as_tag = !label.name.contains(',');
    let splits = |name: &str| name.contains([';', '"']) || as_tag && name.contains(',');
    let names: Vec<&str> = std::iter::once(&label.name)
        .chain(label.was.iter().filter(|name| !splits(name)))
        .map(String::as_str)
        .collect();
    let names = names.join(";");
    if as_tag {
        tag_search(&names)
    } else {
        label_search(&names)
    }
}

/// The key of the explorer's active place in a section, as tests and the window's menu name it.
#[must_use]
pub fn key_of(section: Section, location: &Location) -> String {
    format!("{}/{}", section.key(), location.fold_key())
}

impl Render for FilesSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.held.let_go();
        }
        let p = palette(cx);
        let rows = self.rows(cx);
        let current = self.current(&rows, cx);
        let focused = self.focus.is_focused(window);
        self.find_again(&rows);
        let lines: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(at, row)| {
                let look = Look {
                    current: Some(at) == current,
                    keyboard: focused && at == self.at,
                    lit: self.held.lights(&row.key()),
                };
                Self::draw(at, row, look, &p, cx)
            })
            .collect();
        let rtl = i18n::is_rtl();
        div()
            .id("fg-sidebar")
            .test_support()
            .relative()
            .flex_none()
            .w(width(cx))
            .h_full()
            .pb(px(8.))
            .map(|side| {
                if rtl {
                    side.pr(px(8.)).pl(px(2.))
                } else {
                    side.pl(px(8.)).pr(px(2.))
                }
            })
            .on_drag_move(|event: &DragMoveEvent<ResizeDrag>, _, cx| {
                let to = event.event.position.x;
                let width = if i18n::is_rtl() {
                    event.bounds.right() - to
                } else {
                    to - event.bounds.left()
                };
                set_width(cx, width);
            })
            .child(
                col()
                    .size_full()
                    .rounded(RADIUS)
                    .border_1()
                    .border_color(p.card_stroke)
                    .bg(p.card_secondary)
                    .overflow_hidden()
                    .child(
                        col()
                            .id("fg-side-tree")
                            .role(Role::Tree)
                            .aria_label(t!("Sidebar"))
                            .test_support()
                            .track_focus(&self.focus)
                            .on_key_down(cx.listener(Self::on_key))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    window.prevent_default();
                                    this.open_menu(None, event.position, window, cx);
                                }),
                            )
                            .flex_1()
                            .min_h_0()
                            .pt(px(2.))
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(lines),
                    )
                    .child(Self::footer(&p, cx)),
            )
            .child(Self::handle())
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}
