//! Files' sidebar: the home page, what is pinned, the libraries, the drives, the cloud folders, the network, Linux and
//! the tags, as a tree in a card of its own. What to show is worked out in [`model`]; this draws it and answers the
//! pointer and the keyboard. Measures are Files v4.4's (`Files.App.Controls/Sidebar/SidebarStyles.xaml`, `SidebarView.xaml`).

mod menu;
pub mod model;

use crate::choices::{self, Chosen, choices};
use crate::clouds::{self, Account, Clouds};
use crate::connections::{self, Connections, State};
use crate::drops::{self, Held, OPENS_ROW};
use crate::eject;
use crate::locked::{self, Locked};
use crate::network::{self, Network};
use crate::pin_groups;
use crate::pins::{self, Pins};
use crate::place::{self, Glyph};
use crate::settings;
use crate::sources::{CloudFolder, LibraryPlace, Marked, PcSources, Sources, Turns};
use crate::split::{seam, step};
use fg_theme::{FilesPalette, palette};
use glint_core::fsx::DriveKind;
use glint_explorer::core_bridge::{self, CoreEvent};
use glint_explorer::explorer::tags::{self, Tags, TagsChanged};
use glint_explorer::explorer::{self, ExplorerEvent, Fut, NavOptions};
use glint_explorer::persistence::{self, Persistence};
use glint_explorer::platform::dragdrop::{Answer, DropPlace, Under};
use glint_explorer::platform::file_dialog;
use glint_explorer::state::{self, UiState};
use glint_kit::kit::prelude::*;
use glint_kit::{actions, i18n, t, theme};
use glint_model::entries::{FileEntry, LeftOut};
use glint_model::file_dialog::Offered;
use glint_model::file_types::{folder_icons, is_marked_folder, kind_of};
use glint_model::location::{Location, Place};
use glint_model::marks::Label;
use glint_model::paths::into_text;
use glint_model::store::{SavedSearch, Settings};
use glint_views::components::file_grid::thumbnail::{self, Look as Seen, Thumbnails, Want};
use glint_views::components::hop::{self, Kind, Mark};
use glint_views::components::menus::{self, OpenMenu};
use glint_views::components::sidebar::{groups, label_search, tag_search};
use glint_views::components::wallpaper;
use glint_views::notices::kept::{self, Change};
use model::{Children, Input as Shown, Item, Picture, Row, Section, Target};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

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
/// The most open folders that are read again after something changed, and how long after it.
const MOST_READ_AGAIN: usize = 64;
const SETTLES: Duration = Duration::from_millis(400);
/// The most tags under the labels.
const MOST_TAGS: usize = 10;

/// What the reads of these are called.
const PINNED: &str = "pinned";
const LIBRARIES: &str = "libraries";

/// What is asked of the connections to servers and clouds. Each goes by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// One more.
    Add,
    /// A share that gets a drive letter.
    Map,
    /// Connects this one, and opens it.
    Connect(String),
    /// Takes it off this PC.
    Disconnect(String),
    /// Changes it.
    Edit(String),
    /// Removes it for good.
    Remove(String),
}

/// What the sidebar asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum FilesSidebarEvent {
    /// Finds what has a label or a tag.
    Search(SavedSearch),
    /// Opens every file that this finds.
    OpenAll(SavedSearch),
    /// Something of a connection to a server or a cloud.
    Connection(Ask),
    /// Something of an open folder with a password.
    Locked(locked::Ask),
    /// The menu of this place, at this point of the window.
    ContextMenu(Location, Point<Pixels>),
    /// A place was opened: the files want the keyboard.
    Opened,
}

/// How wide the sidebar is, in every window of the app, and whether it is hidden.
#[derive(Clone, Copy)]
pub struct Width {
    own: Pixels,
    is_hidden: bool,
}

impl Global for Width {}

impl Default for Width {
    fn default() -> Self {
        Width {
            own: WIDTH,
            is_hidden: false,
        }
    }
}

fn state(cx: &App) -> Width {
    cx.try_global().copied().unwrap_or_default()
}

/// How wide the sidebar is, or was before it was hidden.
#[must_use]
pub fn width(cx: &App) -> Pixels {
    state(cx).own
}

/// Says when no window of this app has it, whether it is hidden or not, as the small one in front.
struct Never(fn(&App) -> bool);

impl Global for Never {}

/// Leaves it out of every window while `when` is true.
pub fn never_while(cx: &mut App, when: fn(&App) -> bool) {
    cx.set_global(Never(when));
}

/// Whether the windows are without it for now, whatever was chosen.
#[must_use]
pub fn is_left_out(cx: &App) -> bool {
    cx.try_global::<Never>().is_some_and(|never| (never.0)(cx))
}

/// How much of its window it takes.
pub(crate) fn taken(cx: &App) -> Pixels {
    let Width { own, is_hidden } = state(cx);
    if is_hidden || is_left_out(cx) { px(0.) } else { own }
}

/// Says whether it is shown.
pub fn set_shown(cx: &mut App, shown: bool) {
    let is_hidden = !shown;
    cx.set_global(Width { is_hidden, ..state(cx) });
}

/// Makes the sidebar this wide, within Files' bounds.
pub fn set_width(cx: &mut App, width: Pixels) {
    let own = width.clamp(NARROWEST, WIDEST);
    cx.set_global(Width { own, ..state(cx) });
    cx.refresh_windows();
}

/// The drag of the sidebar's edge.
struct ResizeDrag;

/// Where that drag began, and how wide the sidebar was. Its width goes by how far the pointer went since: the sidebar itself
/// is moved by its own width, as the tabs beside it may have to give way.
struct Began {
    at: Pixels,
    width: Pixels,
}

impl Global for Began {}

/// How wide the sidebar is with the pointer at `to`.
fn dragged(to: Pixels, cx: &App) -> Option<Pixels> {
    let Began { at, width } = cx.try_global()?;
    let further = if i18n::is_rtl() { *at - to } else { to - *at };
    Some(*width + further)
}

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
    /// What goes with the program's dialog, in a window that answers one.
    offered: Offered,
    pinned: Vec<Location>,
    libraries: Vec<LibraryPlace>,
    /// How many searches were saved when last looked.
    searches: usize,
    /// The reads that run, by the keys of the items or these names.
    turns: Turns,
    /// The open items, by key, with what is in them.
    open: HashMap<String, Children>,
    /// Whether hidden items show, and what is left out besides, as the open items were read.
    showing: (bool, LeftOut),
    /// The item pressed last: of several rows for the place shown, it is the one marked.
    chosen: Option<String>,
    /// The row the keyboard is on, and its key: rows that come or go above it move it, not the keyboard.
    at: usize,
    at_key: String,
    /// The open items are about to be read again.
    reading: Option<Task<()>>,
    /// The folders among the rows as Windows describes them, which says whether one has an icon of its own. None while
    /// it is found out.
    looks: HashMap<PathBuf, Option<FileEntry>>,
    thumbs: Entity<Thumbnails>,
    /// What icons were asked for last.
    asked: (Vec<PathBuf>, i64),
    /// The row that dragged files are over, by its key.
    held: Held<String>,
    /// The section that a dragged one would take the place of.
    gap: Option<Section>,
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

fn saved_searches(cx: &App) -> &[SavedSearch] {
    persistence::app(cx).map_or(&[], |app| &app.saved_searches)
}

/// What stands for `search`: what is searched for, and where if that isn't everywhere.
fn item_of_search(search: &SavedSearch) -> Item {
    let (query, folder) = (search.query.clone(), search.folder.clone());
    let name = if folder.is_this_pc() {
        query.clone()
    } else {
        t!("{query} in {place}", query = query, place = folder.base_name()).to_string()
    };
    Item {
        name,
        picture: Picture::Search,
        target: Target::Search { query, folder },
        opens: false,
    }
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

/// How a connection stands, for whoever can't see its picture.
fn said_of(picture: Picture) -> Option<SharedString> {
    match picture {
        Picture::Connection { busy: true, .. } => Some(t!("Connecting…")),
        Picture::Connection { failed: true, .. } => Some(t!("It didn't work")),
        Picture::Connection { on: true, .. } => Some(t!("Connected")),
        Picture::Connection { .. } => Some(t!("Not connected")),
        Picture::Unlocked => Some(t!("Unlocked")),
        Picture::Place(Glyph::LockedDrive) => Some(place::locked()),
        // For translators: said of OneDrive beside its name, when it isn't running.
        Picture::CloudOff => Some(t!("Off")),
        Picture::CloudSignedOut => Some(t!("Not signed in")),
        Picture::CloudStarting => Some(t!("Starting…")),
        _ => None,
    }
}

/// The item of an open folder with a password.
fn item_of_unlocked(one: &locked::Open) -> Item {
    Item {
        name: one.name.clone(),
        picture: Picture::Unlocked,
        target: Target::Unlocked {
            folder: one.folder.clone(),
            place: one.place.clone(),
        },
        opens: true,
    }
}

/// The item of a cloud provider's folder.
fn item_of_cloud(folder: &CloudFolder, cx: &App) -> Item {
    let account = Account::of(folder);
    Item {
        name: folder.name.clone(),
        picture: match account {
            _ if !folder.off => Picture::Cloud,
            _ if clouds::is_starting(account, cx) => Picture::CloudStarting,
            Account::SignedIn => Picture::CloudOff,
            Account::Missing => Picture::CloudSignedOut,
        },
        target: match &folder.path {
            Some(path) => Target::Place(Location::from_path(path)),
            None => Target::OneDrive,
        },
        opens: folder.path.is_some(),
    }
}

/// The item of a connection to a server or a cloud.
fn item_of_connection(one: &connections::Shown) -> Item {
    Item {
        name: one.name.clone(),
        picture: Picture::Connection {
            cloud: one.cloud,
            on: matches!(one.state, State::On(_)),
            failed: one.state == State::Failed,
            busy: one.state == State::Busy,
        },
        target: Target::Connection {
            id: one.id.clone(),
            place: one.place().cloned(),
        },
        opens: one.place().is_some(),
    }
}

impl FilesSidebar {
    /// The sidebar of this PC (`core_bridge::init` and `explorer::init` must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources: Rc<dyn Sources> = Rc::new(PcSources::new(cx));
        // Only here, where they are this PC's own: no test may pin anything to it.
        pins::init(sources.clone(), cx);
        Self::with_sources(sources, window, cx)
    }

    /// The sidebar with sources of your own (tests).
    pub fn with_sources(sources: Rc<dyn Sources>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        let tags = tags::hub(cx);
        clouds::init(sources.clone(), cx);
        network::init(sources.clone(), cx);
        let subscriptions = vec![
            cx.observe(&explorer, |_, _, cx| cx.notify()),
            cx.subscribe(&tags, |_, _, _: &TagsChanged, cx| cx.notify()),
            cx.subscribe(&explorer, |this, _, event, cx| {
                if matches!(event, ExplorerEvent::Operation(_) | ExplorerEvent::Busy(_)) {
                    this.read_again(cx);
                }
            }),
            // A section that comes back wasn't read while it was away.
            cx.observe_global::<Chosen>(Self::read),
            // A search was saved, or one taken out.
            cx.observe_global::<Persistence>(Self::follow_searches),
            cx.observe_global::<Clouds>(|_, cx| cx.notify()),
            cx.observe_global::<Network>(|_, cx| cx.notify()),
            // One was connected, or none any more.
            cx.observe_global::<Connections>(|_, cx| cx.notify()),
            cx.observe_global::<Locked>(|_, cx| cx.notify()),
            // Something was pinned here, or taken out.
            cx.observe_global::<Pins>(Self::read_pinned),
            // Hidden items shown or left out: what is open is read again.
            cx.observe_global::<UiState>(Self::follow_showing),
            // What is pinned changes in File Explorer, while another window is in front.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.read(cx);
                    this.read_again(cx);
                }
            }),
        ];
        let mut subscriptions = subscriptions;
        subscriptions.extend(core_bridge::subscribe(cx, |this: &mut Self, event, cx| {
            if let CoreEvent::DirChanged(folder) = event {
                this.changed(folder, cx);
            }
        }));
        let thumbs = thumbnail::thumbnails(cx);
        subscriptions.push(cx.observe(&thumbs, |_, _, cx| cx.notify()));
        let mut this = Self {
            sources,
            tags,
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            scroll: ScrollHandle::new(),
            offered: if file_dialog::is_one(cx) {
                file_dialog::offered(cx)
            } else {
                Offered::default()
            },
            pinned: Vec::new(),
            libraries: Vec::new(),
            searches: saved_searches(cx).len(),
            turns: Turns::default(),
            open: HashMap::new(),
            showing: (state::settings(cx).show_hidden, LeftOut::now()),
            chosen: None,
            at: 0,
            at_key: String::new(),
            reading: None,
            looks: HashMap::new(),
            thumbs,
            asked: (Vec::new(), 0),
            held: Held::default(),
            gap: None,
            menu: None,
            _subscriptions: subscriptions,
        };
        this.read(cx);
        this
    }

    /// Reads what is pinned, the cloud folders and the libraries again, each shown as it comes. A section that is
    /// hidden isn't read, but for the cloud folders: a bar over them says when nothing takes care of them.
    fn read(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        clouds::read(cx);
        let hidden = &choices(cx).hidden_sections;
        let [pinned, libraries] = [Section::Pinned, Section::Library].map(|section| !hidden.contains(section.key()));
        if pinned {
            self.read_pinned(cx);
        }
        if libraries {
            self.read_libraries(cx);
        }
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
                if this.turns.end(PINNED) {
                    this.read_pinned(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn read_libraries(&mut self, cx: &mut Context<Self>) {
        if !self.turns.begin(LIBRARIES) {
            return;
        }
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
                if this.turns.end(LIBRARIES) {
                    this.read_libraries(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The pinned folders that stand alone and then their groups, each drawn by `pin`, with what is in the unfolded ones
    /// by their names. A group has those that are pinned, and one without any isn't shown.
    fn pinned_items(&self, cx: &App, pin: impl Fn(&Location) -> Item) -> (Vec<Item>, HashMap<String, Vec<Item>>) {
        let kept = &choices(cx).pin_groups;
        let alone = self
            .pinned
            .iter()
            .filter(|pinned| pin_groups::of(kept, pinned).is_none());
        let mut items: Vec<Item> = alone.map(&pin).collect();
        let mut grouped = HashMap::new();
        for group in kept {
            let folders = group.folders.iter().map(|folder| Location::parse(folder));
            let there: Vec<Item> = folders
                .filter_map(|folder| self.pinned.iter().find(|pinned| pinned.same(&folder)))
                .map(&pin)
                .collect();
            if there.is_empty() {
                continue;
            }
            items.push(Item {
                name: group.name.clone(),
                picture: Picture::Folders,
                target: Target::Folders(group.name.clone()),
                opens: true,
            });
            if !group.folded {
                grouped.insert(group.name.clone(), there);
            }
        }
        (items, grouped)
    }

    fn input(&self, cx: &App) -> Shown {
        let explorer = explorer::explorer(cx).read(cx);
        let place = |location: &Location, opens: bool| Item {
            name: place::name(explorer, location).to_string(),
            picture: Picture::Place(place::glyph(explorer, location)),
            target: Target::Place(location.clone()),
            opens,
        };
        let connections = |cloud: bool| {
            let all = connections::shown(cx).iter().filter(move |one| one.cloud == cloud);
            all.map(item_of_connection)
        };
        // The drive of a connection is there once, as the connection.
        let drives = |wanted: fn(DriveKind) -> bool| -> Vec<Item> {
            let drives = explorer.drives().iter().filter(|drive| wanted(drive.kind));
            let places = drives.map(|drive| Location::parse(&drive.path));
            places
                .filter(|path| !connections::is_at(path, cx))
                .map(|path| place(&path, true))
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
        let groups = persistence::pinned_sets(cx).iter().map(|kept| Item {
            name: kept.name.clone().unwrap_or_else(|| groups::own_name(kept)),
            picture: Picture::Group,
            target: Target::Group(kept.id.clone()),
            opens: false,
        });
        let (mut pinned, grouped) = self.pinned_items(cx, |location| {
            let own = place(location, false);
            let name = pins::name(location, cx).unwrap_or(own.name);
            Item { name, ..own }
        });
        pinned.extend(groups);
        // The page with all there is. The computers on it that share folders are here too, once they were found.
        let devices = Item {
            // For translators: the row of the sidebar that opens the page with every computer, printer and so on that is
            // in the same network.
            name: t!("Devices on the network").to_string(),
            ..place(&Location::Place(Place::Network), false)
        };
        let found = network::found(cx);
        let computers = found.iter().filter_map(|device| {
            let server = Location::from_path(device.server.as_ref()?);
            Some(Item {
                name: network::name_of(device, found).to_owned(),
                ..place(&server, true)
            })
        });
        let offered = |folders: &[Location]| folders.iter().map(|folder| place(folder, false)).collect();
        Shown {
            open: offered(&self.offered.open),
            used: offered(&self.offered.used),
            pinned,
            grouped,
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
            drives: drives(|kind| !matches!(kind, DriveKind::Network | DriveKind::Wsl))
                .into_iter()
                .chain(locked::open(cx).iter().map(item_of_unlocked))
                .collect(),
            cloud: clouds::folders(cx)
                .iter()
                .map(|folder| item_of_cloud(folder, cx))
                .chain(connections(true))
                .collect(),
            network: std::iter::once(devices)
                .chain(drives(|kind| kind == DriveKind::Network))
                .chain(connections(false))
                .chain(computers)
                .collect(),
            wsl: drives(|kind| kind == DriveKind::Wsl),
            tags: labels.chain(tags).collect(),
            searches: saved_searches(cx).iter().map(item_of_search).collect(),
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
            &choices(cx).section_order,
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
        let front = groups::front(explorer::explorer(cx).read(cx));
        let group = |row: &Row| matches!(row, Row::Item { item, .. } if matches!(&item.target, Target::Group(id) if Some(id.as_str()) == front));
        if let Some(at) = rows.iter().position(group) {
            return Some(at);
        }
        let shown = tab.location.clone();
        if shown.is_this_pc() {
            return Some(0);
        }
        let stands = |row: &Row| match row {
            Row::Item {
                item:
                    Item {
                        target: Target::Library { file, .. },
                        ..
                    },
                ..
            } => Location::from_path(file).same(&shown),
            _ => place_of(row).is_some_and(|place| place.same(&shown)),
        };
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

    /// Shows the folders of the group `name`, or its name alone.
    fn fold_group(name: &str, cx: &mut App) {
        pin_groups::change(cx, |groups| {
            for group in groups.iter_mut().filter(|group| group.name == name) {
                group.folded = !group.folded;
            }
        });
    }

    /// Opens every folder of the group `name` in a tab of its own.
    fn open_group(name: &str, cx: &mut Context<Self>) {
        let places = pin_groups::places(name, cx);
        if !places.is_empty() {
            explorer::explorer(cx).update(cx, |e, cx| {
                for place in places {
                    e.open_in_new_tab(place, cx);
                }
            });
            cx.emit(FilesSidebarEvent::Opened);
        }
    }

    /// The section shown before `section`, or after it.
    fn neighbor(section: Section, before: bool, cx: &App) -> Option<Section> {
        let choices = choices(cx);
        let mut order = model::in_order(&choices.section_order);
        order.retain(|one| !choices.hidden_sections.contains(one.key()));
        let at = order.iter().position(|one| *one == section)?;
        let at = if before { at.checked_sub(1)? } else { at + 1 };
        order.get(at).copied()
    }

    /// Moves `section` one place up, or down.
    fn move_beside(section: Section, up: bool, cx: &mut App) {
        if let Some(target) = Self::neighbor(section, up, cx) {
            Self::move_to(section, target, cx);
        }
    }

    /// Puts `section` where `target` is.
    fn move_to(section: Section, target: Section, cx: &mut App) {
        choices::change(cx, |choices| {
            choices.section_order = model::moved(&choices.section_order, section, target);
        });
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

    /// The open items whose folders are read from the disk, each with where it is.
    fn open_places(&self, cx: &App) -> Vec<(String, Location)> {
        let place = |row: Row| match row {
            Row::Item {
                key, item, open: true, ..
            } => match item.target {
                Target::Place(location) => Some((key, location)),
                _ => None,
            },
            _ => None,
        };
        self.rows(cx).into_iter().filter_map(place).collect()
    }

    /// Reads what is in the open items again in a moment, after something was done here or elsewhere. None of them is
    /// watched: Windows then lets no folder above it be renamed or moved.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLES).await;
            this.update(cx, |this, cx| {
                for (key, place) in this.open_places(cx).into_iter().take(MOST_READ_AGAIN) {
                    this.read_folders(&key, &place, cx);
                }
                // One of the libraries may have another name.
                if !choices(cx).hidden_sections.contains(Section::Library.key()) {
                    this.read_libraries(cx);
                }
                // Their icons may be others now.
                this.looks.clear();
                cx.notify();
            })
            .ok();
        }));
    }

    /// Something in `folder` changed: where it is open here, what is in it is read again.
    fn changed(&mut self, folder: &str, cx: &mut Context<Self>) {
        let folder = Location::parse(folder);
        for (key, place) in self.open_places(cx) {
            if place.same(&folder) {
                self.read_folders(&key, &place, cx);
            }
        }
    }

    /// Reads the folders in every open item again once lists leave out something else than they did.
    fn follow_showing(&mut self, cx: &mut Context<Self>) {
        let showing = (state::settings(cx).show_hidden, LeftOut::now());
        if std::mem::replace(&mut self.showing, showing) == showing {
            return;
        }
        for (key, place) in self.open_places(cx) {
            self.read_folders(&key, &place, cx);
        }
    }

    /// Reads the folders in `location` for the open item `key`.
    fn read_folders(&mut self, key: &str, location: &Location, cx: &mut Context<Self>) {
        if !self.turns.begin(key) {
            return;
        }
        let place = location.clone();
        let folders = self.sources.folders(location, state::settings(cx).show_hidden);
        let key = key.to_string();
        cx.spawn(async move |this, cx| {
            let found = folders.await.map_or(Children::Failed, |mut folders| {
                folders.truncate(MOST_FOLDERS);
                Children::Ready(folders)
            });
            this.update(cx, |this, cx| {
                let again = this.turns.end(&key);
                // Closed meanwhile: it stays closed.
                if let Some(children) = this.open.get_mut(&key) {
                    *children = found;
                    cx.notify();
                    if again {
                        this.read_folders(&key, &place, cx);
                    }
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
            Row::Heading { section, .. } if section.folds() => Self::fold(*section, cx),
            Row::Item { key, item, .. } => {
                self.chosen = Some(key.clone());
                match &item.target {
                    Target::Place(location)
                    | Target::Unlocked { place: location, .. }
                    | Target::Connection {
                        place: Some(location), ..
                    } => Self::open_place(location, cx),
                    Target::Connection { id, place: None } => {
                        cx.emit(FilesSidebarEvent::Connection(Ask::Connect(id.clone())));
                    }
                    Target::OneDrive => clouds::start(Account::Missing, cx),
                    // All its folders as one.
                    Target::Library { file, .. } => Self::open_place(&Location::from_path(file), cx),
                    Target::Group(id) => {
                        explorer::explorer(cx).update(cx, |e, cx| e.open_pinned(id, cx));
                        cx.emit(FilesSidebarEvent::Opened);
                    }
                    Target::Folders(name) => Self::fold_group(name, cx),
                    Target::Label(_) | Target::Tag(_) | Target::Search { .. } => {
                        if let Some(search) = Self::finds(item, cx) {
                            cx.emit(FilesSidebarEvent::Search(search));
                        }
                    }
                }
            }
            Row::Heading { .. } | Row::Note { .. } => {}
        }
    }

    /// The search that `item` stands for: the saved one, or the one for what has its label or its tag.
    fn finds(item: &Item, cx: &App) -> Option<SavedSearch> {
        match &item.target {
            Target::Label(name) => {
                let label = state::settings(cx).labels.iter().find(|label| label.name == *name);
                Some(label.map_or_else(|| label_search(name), find_marked))
            }
            Target::Tag(name) => Some(tag_search(name)),
            Target::Search { query, folder } => Some(SavedSearch {
                query: query.clone(),
                folder: folder.clone(),
            }),
            Target::Place(_)
            | Target::Library { .. }
            | Target::Group(_)
            | Target::Folders(_)
            | Target::Connection { .. }
            | Target::Unlocked { .. }
            | Target::OneDrive => None,
        }
    }

    /// Takes a saved search out of the sidebar.
    fn forget(target: &Target, window: &mut Window, cx: &mut Context<Self>) {
        let Target::Search { query, folder } = target else {
            return;
        };
        kept::make(Change::RemoveSavedSearch, window, cx, |app| {
            app.saved_searches
                .retain(|search| search.query != *query || !search.folder.same(folder));
        });
        cx.notify();
    }

    /// One more search was saved than there were: its section is shown, or the press on Save would have done nothing
    /// one can see.
    fn follow_searches(&mut self, cx: &mut Context<Self>) {
        let now = saved_searches(cx).len();
        if std::mem::replace(&mut self.searches, now) < now
            && choices(cx).hidden_sections.contains(Section::Searches.key())
        {
            choices::change(cx, |choices| {
                choices.hidden_sections.remove(Section::Searches.key());
            });
        }
        cx.notify();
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
        let keys = event.keystroke.modifiers;
        if keys.alt && keys.shift && !keys.control && matches!(key, "up" | "down") {
            match row {
                Some(Row::Heading { section, .. }) => Self::move_beside(section, key == "up", cx),
                Some(Row::Item {
                    item:
                        Item {
                            target: Target::Folders(name),
                            ..
                        },
                    ..
                }) => pin_groups::move_one(&name, key == "up", cx),
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        match key {
            "up" => self.go(self.at.saturating_sub(1), &rows),
            "down" => self.go(self.at + 1, &rows),
            "home" => self.go(0, &rows),
            "end" => self.go(last, &rows),
            // As on a file in the list.
            "enter" if keys.alt && !keys.control && !keys.shift => {
                if let Some(Row::Item { item, .. }) = &row
                    && let Some(file) = item.target.file()
                {
                    menus::ask_for_properties(vec![file], window, cx);
                }
            }
            "enter" | "space" => {
                if let Some(row) = row {
                    self.press(&row, cx);
                }
            }
            "delete" => {
                if let Some(Row::Item {
                    item:
                        Item {
                            target: target @ Target::Search { .. },
                            ..
                        },
                    ..
                }) = &row
                {
                    Self::forget(target, window, cx);
                }
            }
            _ if asks_for_menu(event) => {
                if let (Some(row), Some(bounds)) = (row, self.scroll.bounds_for_item(self.at)) {
                    self.open_menu(Some(&row), bounds.center(), window, cx);
                }
            }
            _ if key == inward || key == outward => match row {
                Some(Row::Heading { section, open, .. }) if section.folds() && open == (key == outward) => {
                    Self::fold(section, cx);
                }
                Some(Row::Item {
                    key: id, item, open, ..
                }) if item.opens && open == (key == outward) => {
                    if let Target::Folders(name) = &item.target {
                        Self::fold_group(name, cx);
                    } else if let Some(location) = item.target.place() {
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
            Section::Open => t!("Open in Glint"),
            Section::Used => t!("Used before in this program"),
            Section::Pinned => t!("Pinned"),
            Section::Library => t!("Libraries"),
            Section::Drives => t!("Drives"),
            Section::Cloud => t!("Cloud drives"),
            Section::Network => t!("Network"),
            Section::Wsl => t!("WSL"),
            Section::Tags => t!("Tags"),
            Section::Searches => t!("Saved searches"),
        }
    }

    /// The sign of a section.
    fn sign(section: Section) -> IconName {
        match section {
            Section::Home => IconName::House,
            Section::Open => IconName::FolderOpen,
            Section::Used => IconName::Clock,
            Section::Pinned => IconName::Pin,
            Section::Library => IconName::Library,
            Section::Drives => IconName::HardDrive,
            Section::Cloud => IconName::Cloud,
            Section::Network => IconName::Globe,
            Section::Wsl => IconName::Terminal,
            Section::Tags => IconName::Tag,
            Section::Searches => IconName::Search,
        }
    }

    /// The same as it is drawn, in the color Files gives it.
    fn section_sign(section: Section, p: &FilesPalette, cx: &App) -> AnyElement {
        let tone = match section {
            Section::Home => return place::picture(Glyph::Home, PICTURE, cx),
            Section::Pinned => theme::hsl(200., 85., 50.),
            Section::Library => theme::hsl(42., 90., 50.),
            Section::Drives | Section::Wsl | Section::Open | Section::Used => p.text_secondary,
            Section::Cloud => theme::hsl(262., 75., 65.),
            Section::Network => theme::hsl(150., 60., 42.),
            Section::Tags => theme::hsl(32., 90., 55.),
            Section::Searches => theme::hsl(330., 70., 60.),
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
            Picture::CloudOff | Picture::CloudSignedOut => icon(IconName::CloudOff)
                .size(PICTURE)
                .text_color(p.text_secondary)
                .into_any_element(),
            Picture::Unlocked => icon(IconName::LockOpen)
                .size(PICTURE)
                .text_color(theme::hsl(150., 60., 42.))
                .into_any_element(),
            Picture::CloudStarting | Picture::Connection { busy: true, .. } => {
                Spinner::new().with_size(PICTURE).into_any_element()
            }
            Picture::Connection { cloud, on, failed, .. } => icon(match (failed, cloud) {
                (true, _) => IconName::TriangleAlert,
                (false, true) => IconName::Cloud,
                (false, false) => IconName::Server,
            })
            .size(PICTURE)
            .text_color(match (failed, on) {
                (true, _) => theme::hsl(38., 92., 50.),
                (false, true) => theme::hsl(150., 60., 42.),
                (false, false) => p.text_secondary,
            })
            .into_any_element(),
            Picture::Dot(Some(color)) => div()
                .size(PICTURE)
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(10.)).rounded_full().bg(rgb(color)))
                .into_any_element(),
            Picture::Group => icon(IconName::Columns2)
                .size(PICTURE)
                .text_color(p.text_secondary)
                .into_any_element(),
            Picture::Folders => icon(IconName::Folders)
                .size(PICTURE)
                .text_color(p.text_secondary)
                .into_any_element(),
            Picture::Search => icon(IconName::Search)
                .size(PICTURE)
                .text_color(p.text_secondary)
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
        if let Target::Folders(name) = &item.target {
            return self.over_group(key, name, *open, cx);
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

    /// Folders are dragged over the group `name`, which takes them. A folded one opens after a while.
    fn over_group(&mut self, key: &str, name: &str, open: bool, cx: &mut Context<Self>) {
        let takes = !Self::to_group(name, cx).is_empty();
        if takes {
            let words = t!("Add to “{name}”", name = isolate(name.to_owned())).to_string();
            glint_views::drops::answer(
                cx,
                Answer::Accept(Under {
                    name: String::new(),
                    copy: words.clone(),
                    moves: words,
                    place: DropPlace::Aside,
                }),
            );
        }
        let opens = (!open).then(|| {
            let name = name.to_owned();
            move |_: &mut Self, cx: &mut Context<Self>| {
                if choices(cx)
                    .pin_groups
                    .iter()
                    .any(|group| group.name == name && group.folded)
                {
                    Self::fold_group(&name, cx);
                }
            }
        });
        self.held.enter(key.to_owned(), takes, OPENS_ROW, opens, cx);
    }

    /// The folders being dragged that the group `name` can take.
    fn to_group(name: &str, cx: &App) -> Vec<Location> {
        let group = choices(cx).pin_groups.iter().find(|group| group.name == name);
        let folders = glint_views::drops::folders(cx).iter().map(Location::from_path);
        folders
            .filter(|folder| !folder.is_on_device() && !group.is_some_and(|group| pin_groups::has(group, folder)))
            .collect()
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
        // A folder is pinned by dropping it on that title.
        let takes = section == Section::Pinned && !self.to_pin(cx).is_empty();
        if takes {
            let words = t!("Pin to sidebar").to_string();
            glint_views::drops::answer(
                cx,
                Answer::Accept(Under {
                    name: String::new(),
                    copy: words.clone(),
                    moves: words,
                    place: DropPlace::Aside,
                }),
            );
        }
        let opens = (section.folds() && !open).then_some(move |_: &mut Self, cx: &mut Context<Self>| {
            if Self::folded(cx).contains(&section) {
                Self::fold(section, cx);
            }
        });
        self.held.enter(row.key(), takes, OPENS_ROW, opens, cx);
    }

    /// The folders being dragged that can be pinned and aren't yet. Quick access takes none of a phone.
    fn to_pin(&self, cx: &App) -> Vec<Location> {
        let folders = glint_views::drops::folders(cx).iter().map(Location::from_path);
        folders
            .filter(|folder| !folder.is_on_device() && !self.pinned.iter().any(|pin| pin.same(folder)))
            .collect()
    }

    /// A section's title is dragged over the one of `over`, where it may go.
    fn over_section(&mut self, over: Section, event: &DragMoveEvent<SectionDrag>, cx: &mut Context<Self>) {
        let dragged = event.drag(cx).section;
        let at = event.event.position;
        let here = event.bounds.contains(&at) && self.scroll.bounds().contains(&at);
        let gap = (here && over != dragged && over.folds()).then_some(over);
        if gap.is_some() && self.gap != gap || gap.is_none() && self.gap == Some(over) {
            self.gap = gap;
            cx.notify();
        }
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
        let (home, folds) = (section == Section::Home, section.folds());
        let (pressed, over) = (row.clone(), row.clone());
        let ghost = SectionDrag {
            section,
            title: title.clone(),
        };
        let line = Self::shell(
            id_of("fg-side", section.key()),
            id_of("fg-side-bar", section.key()),
            look,
            p,
        )
        .aria_label(title.clone())
        .when(folds, |line| line.aria_expanded(open))
        .test_support()
        .when(gap, |line| line.mt(SECTION_GAP + PILL_AIR))
        .when(look.lit, |line| drops::lit(line, p.accent));
        let chevron = folds.then(|| Self::chevron(open, p).into_any_element());
        line.children(Self::start(0, chevron, Self::section_sign(section, p, cx)))
            .child(Self::name(title).when(!home, |name| name.font_weight(FontWeight::SEMIBOLD)))
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_heading(&over, event, cx)))
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_section(section, event, cx)))
            .on_drop(cx.listener(move |this, _: &ExternalPaths, window, cx| {
                this.held.let_go();
                cx.notify();
                if section == Section::Pinned {
                    pins::set(this.to_pin(cx), true, window, cx);
                }
            }))
            .on_drop(cx.listener(move |this, dragged: &SectionDrag, _, cx| {
                if this.gap.take().is_some() {
                    Self::move_to(dragged.section, section, cx);
                }
            }))
            .when(folds, |line| {
                line.on_drag(ghost, |ghost, _, _, cx| cx.new(|_| ghost.clone()))
            })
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

    fn draw_item(
        at: usize,
        row: &Row,
        look: Look,
        own: Option<AnyElement>,
        p: &FilesPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Row::Item { key, depth, item, open } = row else {
            return Empty.into_any_element();
        };
        let (pressed, over) = (row.clone(), row.clone());
        let place = place_of(row);
        let folders = match &item.target {
            Target::Folders(name) => Some(name.clone()),
            _ => None,
        };
        let chevron = if folders.is_some() {
            // A press anywhere on it does what the arrow stands for.
            Some(Self::chevron(*open, p).into_any_element())
        } else {
            place
                .clone()
                .filter(|_| item.opens)
                .map(|location| Self::opener(key, location, *open, p, cx))
        };
        let tab = match &item.target {
            Target::Library { file, .. } => Some(Location::from_path(file)),
            _ => place.clone(),
        };
        let (dropped, into) = (place, folders.clone());
        let name: SharedString = item.name.clone().into();
        let line = Self::shell(id_of("fg-side", key), id_of("fg-side-bar", key), look, p)
            .aria_label(match said_of(item.picture) {
                Some(state) => format!("{name}, {state}").into(),
                None => name.clone(),
            })
            .aria_level(depth + 1)
            .when(item.opens, |line| line.aria_expanded(*open))
            .when(look.lit, |line| drops::lit(line, p.accent))
            .test_support();
        let sign = own.unwrap_or_else(|| Self::item_sign(item.picture, p, cx));
        // Not on one that is pinned, which is there a second time.
        let own_place = matches!(&dropped, Some(place) if *key == key_of(Section::Drives, place));
        let eject = dropped
            .as_ref()
            .filter(|_| own_place)
            .and_then(|place| eject::ejectable(place, cx))
            .map(|drive| eject::button(key, &drive, p));
        let off = [Picture::CloudOff, Picture::CloudSignedOut]
            .contains(&item.picture)
            .then(|| {
                div()
                    .flex_none()
                    .px(px(8.))
                    .text_size(theme::size::XS)
                    .text_color(p.text_secondary)
                    .children(said_of(item.picture))
            });
        line.children(Self::start(*depth, chevron, sign))
            .child(Self::name(name))
            .children(off)
            .children(eject)
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_item(&over, event, cx)))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, window, cx| {
                this.held.let_go();
                cx.notify();
                if let Some(name) = &into {
                    pin_groups::add(name, Self::to_group(name, cx), window, cx);
                } else if let Some(place) = &dropped {
                    drops::take(place, files, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.click(at, &pressed, cx)))
            .map(|line| Self::hop(line, at, row, item.name.clone().into(), cx))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |_, _, _, cx| {
                    if let Some(name) = &folders {
                        Self::open_group(name, cx);
                    } else if let Some(location) = tab.clone() {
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

    fn draw(
        &self,
        at: usize,
        row: &Row,
        look: Look,
        p: &FilesPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            Row::Heading { .. } => Self::draw_heading(at, row, look, p, cx),
            Row::Item { .. } => {
                let own = self.own_icon(row, window, cx);
                Self::draw_item(at, row, look, own, p, cx)
            }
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

    /// The folder a row stands for that may have an icon of its own: no known one, nor a drive.
    fn plain_folder(row: &Row) -> Option<PathBuf> {
        match row {
            Row::Item { item, .. } if item.picture == Picture::Place(Glyph::Folder) => match item.target.place()? {
                Location::Disk(path) => Some(path.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Finds out which of the folders among `rows` have an icon of their own, and has those made.
    fn look_at(&mut self, rows: &[Row], window: &Window, cx: &mut Context<Self>) {
        let folders: Vec<PathBuf> = rows.iter().filter_map(Self::plain_folder).collect();
        if self.looks.len() > folders.len() {
            let there: HashSet<&PathBuf> = folders.iter().collect();
            self.looks.retain(|folder, _| there.contains(folder));
        }
        let new: Vec<PathBuf> = folders
            .iter()
            .filter(|folder| !self.looks.contains_key(*folder))
            .cloned()
            .collect();
        if !new.is_empty() {
            self.looks.extend(new.iter().map(|folder| (folder.clone(), None)));
            let paths = new.iter().cloned().map(into_text).collect();
            let reading = explorer::explorer(cx).read(cx).basket_rows(paths);
            cx.spawn(async move |this, cx| {
                let entries = reading.await;
                this.update(cx, |this, cx| {
                    this.looks.extend(new.into_iter().zip(entries.into_iter().map(Some)));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let marked = |folder: &&PathBuf| {
            let entry = self.looks.get(*folder).and_then(Option::as_ref);
            entry.is_some_and(is_marked_folder)
        };
        let wanted: Vec<PathBuf> = folders.iter().filter(marked).cloned().collect();
        let wanted = (wanted, folder_icons());
        if wanted != self.asked && self.looks.values().all(Option::is_some) {
            let scale = window.scale_factor();
            let entries = wanted.0.iter().filter_map(|folder| self.looks.get(folder)?.as_ref());
            let wants = entries
                .filter_map(|entry| Want::for_entry(entry, PICTURE.into(), scale))
                .collect();
            let id = cx.entity_id();
            self.thumbs
                .update(cx, |thumbs, cx| thumbs.show(id, "sidebar", wants, cx));
            self.asked = wanted;
        }
    }

    /// The icon that the folder of `row` has of its own, once it is there.
    fn own_icon(&self, row: &Row, window: &Window, cx: &App) -> Option<AnyElement> {
        let entry = self.looks.get(&Self::plain_folder(row)?)?.as_ref()?;
        if !is_marked_folder(entry) {
            return None;
        }
        let side: f32 = PICTURE.into();
        let look = self.thumbs.read(cx).look(entry, side, window.scale_factor());
        let made = !matches!(look, Seen::Icon);
        made.then(|| thumbnail::thumbnail_square(&look, kind_of(entry), side, side, false, cx).into_any_element())
    }

    /// The strip that is dragged to make the sidebar wider or narrower, or moved with the arrow keys. A double click gives
    /// it its own width back.
    fn handle(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let bar = seam(
            "fg-side-handle".into(),
            t!("Resize the sidebar"),
            Axis::Horizontal,
            window,
            cx,
        );
        let strip = div().absolute().top_0().bottom_0().w(HANDLE).child(
            bar.on_drag(ResizeDrag, |_, _, window, cx| {
                let (at, width) = (window.mouse_position().x, width(cx));
                cx.set_global(Began { at, width });
                cx.new(|_| NoGhost)
            })
            .on_click(|event, _, cx| {
                if event.click_count() == 2 {
                    set_width(cx, WIDTH);
                }
            })
            .on_key_down(|event: &KeyDownEvent, _, cx| {
                let by = step(&event.keystroke.key, Axis::Horizontal);
                if let Some(by) = by.filter(|_| !event.keystroke.modifiers.modified()) {
                    cx.stop_propagation();
                    set_width(cx, width(cx) + by);
                }
            }),
        );
        if i18n::is_rtl() {
            strip.left_0()
        } else {
            strip.right_0()
        }
    }
}

/// A section's title that is dragged to another place, and what follows the pointer then.
#[derive(Clone)]
struct SectionDrag {
    section: Section,
    title: SharedString,
}

impl Render for SectionDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(px(12.))
            .py(px(6.))
            .rounded(PILL_RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.file_area)
            .text_size(TEXT)
            .text_color(p.text)
            .child(self.title.clone())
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
            self.gap = None;
        }
        let p = palette(cx);
        let rows = self.rows(cx);
        self.look_at(&rows, window, cx);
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
                    lit: self.held.lights(&row.key())
                        || matches!(row, Row::Heading { section, .. } if self.gap == Some(*section)),
                };
                self.draw(at, row, look, &p, window, cx)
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
                if let Some(width) = dragged(event.event.position.x, cx) {
                    set_width(cx, width);
                }
            })
            .child(
                col()
                    .size_full()
                    .rounded(RADIUS)
                    .border_1()
                    .border_color(p.card_stroke)
                    .relative()
                    .bg(p.sidebar)
                    .children(wallpaper::pane(cx))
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
            .child(Self::handle(window, cx))
            .children(self.menu.as_ref().map(OpenMenu::layer))
    }
}
