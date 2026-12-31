//! What Files' settings are in GFiles, and which have no counterpart there.

use crate::colors::{Area, Colored, Coloring, Colors, Material, PRESETS, Theme as OwnTheme, color, free_name};
use crate::defaults;
use crate::keys::{Takes, read_keys, toolbar_here};
use crate::layouts::{date_unit, folders, group_by, in_order, of_id, sort_key};
use crate::toolbar::{Toolbar, first_toolbar, read_toolbar};
use glint_model::aliases::{Alias, bare, can_be_called};
use glint_model::columns::ColumnId;
use glint_model::entries::{Folders, Sort, Then};
use glint_model::grid::{CARDS_DEFAULT, CARDS_SIZES, NAMES_DEFAULT, NAMES_SIZES, TILE_SIZES, TileSize};
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::habits::{Dates, FirstLayout, Habits, SWITCHES, Sizes};
use glint_model::num::{nearest_f32, saturating_u8};
use glint_model::store::{Backdrop, Settings, Theme};
use glint_model::wallpaper::{Look, Percent, Placing, WallpaperSettings};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

/// How narrow and how wide GFiles' sidebar can be, as Files'.
const SIDEBAR: (f64, f64) = (180., 500.);
/// How narrow and how wide a column can be dragged in GFiles.
const COLUMN: (f64, f64) = (40., 480.);
/// The word for the home page's tags. Its presence means open, that of every other word folded.
const HOME_TAGS: &str = "files:home-tags";

/// Settings that are taken over together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// What the window looks like.
    Look,
    /// What is shown of files, and what asks first.
    Files,
    /// The view of a folder.
    Layout,
    /// The sidebar and the home page.
    Sidebar,
    /// How the app starts and closes.
    Start,
}

/// What GFiles shows and opens beyond Glint's settings. The parts and sections go by their keys.
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the settings"
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    /// The parts of the home page that are switched off.
    pub hidden_parts: BTreeSet<String>,
    /// The sections of the sidebar that are switched off.
    pub hidden_sections: BTreeSet<String>,
    /// Whether the toolbar over the files is shown.
    pub toolbar: bool,
    /// Whether the status bar is shown.
    pub status_bar: bool,
    /// What opens at a start that brings no tabs back, each in a tab. Empty for what Glint's settings say.
    pub start_pages: Vec<String>,
    /// How lists behave.
    pub habits: Habits,
    /// The status bar counts files and folders apart.
    pub files_and_folders: bool,
    /// The entries the context menu leaves out.
    pub menu_left_out: BTreeSet<String>,
    /// The language's code, or none for that of Windows.
    pub language: Option<String>,
    /// Whether the status bar and the columns say something of Git.
    pub git: bool,
    /// The code editor that folders open in, by its id: none for the first there is, and an empty one for no editor.
    pub editor: Option<String>,
    /// Whether its button is there in every folder, not only in Git repositories.
    pub editor_everywhere: bool,
    /// The keys someone changed: for a command, by its name, all it has instead of its first ones.
    pub keys: BTreeMap<String, Vec<String>>,
    /// The buttons of the toolbar, once someone changed them.
    pub toolbar_items: Option<Toolbar>,
    /// Whether the bar that filters the list is over it.
    pub filter_bar: bool,
    /// Whether each folder has a head over its files: its name, what is in it, and a filter for each kind.
    pub folder_head: bool,
    /// What of the desktop shows through the window, where anything does.
    pub material: Material,
    /// The colors of the window.
    pub coloring: Coloring,
    /// The themes someone made or took in.
    pub themes: Vec<OwnTheme>,
    /// The sections of the sidebar in the order someone put them in, by their keys. What isn't in it has its usual place.
    pub section_order: Vec<String>,
    /// The short names of folders, once someone changed them.
    pub aliases: Option<Vec<Alias>>,
    /// Whether the Shelf is at the end of the window.
    pub shelf: bool,
    /// Whether its button is in the navigation toolbar.
    pub shelf_button: bool,
    /// Whether the button for tab actions is before the tabs.
    pub tab_actions: bool,
    /// Whether the tabs stand below each other at the side of the window, not in its title bar.
    pub side_tabs: bool,
    /// Whether the button for running operations is there all the time.
    pub status_center: bool,
    /// What a new tab opens.
    pub new_tab: NewTab,
    /// The folder that [`NewTab::Picked`] is, empty until one is picked.
    pub new_tab_folder: String,
    /// Whether a new tab has two panes.
    pub two_panes: bool,
    /// Whether the second pane comes under the first instead of beside it.
    pub panes_over: bool,
    /// Whether the menu of PDFs has the tools for them.
    pub pdf_tools: bool,
    /// Whether quick search finds programs.
    pub quick_programs: bool,
    /// Whether it finds Windows' settings.
    pub quick_settings: bool,
    /// Whether it finds the browsers' bookmarks.
    pub quick_bookmarks: bool,
    /// Whether it works out sums.
    pub quick_sums: bool,
    /// Whether a portable copy reads the drives itself while it runs, where no service does.
    pub own_index: bool,
    /// Whether what it read is kept beside it for the next start.
    pub own_index_kept: bool,
    /// Whether a folder that another program opens gets a window on the virtual desktop in front.
    pub same_desktop: bool,
    /// The keys that take the Open or Save dialog in front to the folder shown here, as Settings writes them.
    pub dialog_keys: Option<String>,
    /// The groups of the pinned folders, in their order.
    pub pin_groups: Vec<PinGroup>,
}

/// Pinned folders that stand together in the sidebar, under a name. Windows knows nothing of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PinGroup {
    /// What it is called. No two have the same name.
    pub name: String,
    /// Its folders, as their places' text, in their order.
    pub folders: Vec<String>,
    /// Whether it shows its name alone.
    pub folded: bool,
}

/// What a new tab opens that is opened for no folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewTab {
    /// The home page, as in Files.
    #[default]
    HomePage,
    /// The folder of the tab in front.
    Here,
    /// The folder that was picked for it, or the home page while there is none.
    Picked,
}

impl NewTab {
    /// Each of them, in the order Settings has them.
    pub const ALL: [Self; 3] = [Self::HomePage, Self::Here, Self::Picked];

    /// The word it is kept by.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::HomePage => "home-page",
            Self::Here => "here",
            Self::Picked => "picked",
        }
    }

    /// The one kept by the word `key`.
    #[must_use]
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.key() == key)
    }
}

/// How lists behave in Files, but with dates and sizes written as before anyone has chosen, and with the names of the
/// tags after an item's own.
#[must_use]
pub fn habits_of_files() -> Habits {
    Habits {
        system_files: false,
        warn_extension: true,
        blank_goes_up: true,
        check_boxes: true,
        // Two tags can have one color.
        mark_names: true,
        slow_click_renames: true,
        all_layouts: true,
        all_columns: true,
        first_layout: FirstLayout::Adaptive,
        ..Habits::default()
    }
}

impl Default for Choices {
    /// Files' own, but with the tags on the home page.
    fn default() -> Self {
        Self {
            hidden_parts: BTreeSet::new(),
            hidden_sections: BTreeSet::from(["library".to_string()]),
            toolbar: true,
            status_bar: true,
            start_pages: Vec::new(),
            habits: habits_of_files(),
            files_and_folders: false,
            // Files leaves these two to those who want them.
            menu_left_out: BTreeSet::from(["create-stream".to_string(), "flatten".to_string()]),
            language: None,
            git: true,
            editor: None,
            editor_everywhere: false,
            keys: BTreeMap::new(),
            toolbar_items: None,
            filter_bar: false,
            folder_head: false,
            material: Material::default(),
            coloring: Coloring::default(),
            themes: Vec::new(),
            section_order: Vec::new(),
            aliases: None,
            shelf: false,
            shelf_button: false,
            tab_actions: true,
            side_tabs: false,
            status_center: true,
            new_tab: NewTab::default(),
            new_tab_folder: String::new(),
            two_panes: false,
            panes_over: false,
            pdf_tools: false,
            quick_programs: true,
            quick_settings: true,
            // They are read from what other programs keep, so someone has to want that.
            quick_bookmarks: false,
            quick_sums: true,
            own_index: false,
            own_index_kept: false,
            same_desktop: true,
            dialog_keys: Some("Ctrl+G".to_string()),
            pin_groups: Vec::new(),
        }
    }
}

/// The part of the window's look that isn't in [`Settings`].
#[derive(Clone, Debug, PartialEq)]
pub struct WindowLook {
    /// In pixels.
    pub sidebar_width: f32,
    /// How wide the tabs at the side are.
    pub tabs_width: f32,
    /// Whether the sidebar shows more than its icons.
    pub sidebar_open: bool,
    /// The step of the lists' rows, 1 to 5.
    pub row_size: usize,
    /// The step of the names in the layout List, 1 to 5.
    pub names_size: usize,
    /// The step of the cards, 1 to 4.
    pub cards_size: usize,
    /// What is shown besides, and what opens at the start.
    pub choices: Choices,
}

impl Default for WindowLook {
    /// Files' own.
    fn default() -> Self {
        Self {
            sidebar_width: 255.,
            tabs_width: 220.,
            sidebar_open: true,
            row_size: 2,
            names_size: NAMES_DEFAULT,
            cards_size: CARDS_DEFAULT,
            choices: Choices::default(),
        }
    }
}

/// A setting of GFiles' and its value.
#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    /// Dark, light, or as Windows.
    Theme(Theme),
    /// What is behind the window.
    Backdrop(Backdrop),
    /// What of the desktop shows through.
    Material(Material),
    /// The colors of the window, with the themes there are.
    Colors(Box<Colored>),
    /// A picture behind the window.
    Picture(Box<WallpaperSettings>),
    /// The font's family, empty for GFiles' own.
    Font(String),
    /// Whether the toolbar is shown.
    Toolbar(bool),
    /// The step of the lists' rows, 1 to 5.
    RowSize(usize),
    /// Whether the info pane is shown.
    InfoPane(bool),
    /// Whether hidden files are shown.
    Hidden(bool),
    /// Whether moving something to the Recycle Bin asks first.
    ConfirmDelete(bool),
    /// Whether lists show pictures of the files.
    Thumbnails(bool),
    /// How a folder is sorted, and by what else, which Files hasn't.
    Sort(Sort, Then),
    /// Where folders stand among the files.
    Place(Folders),
    /// How a folder is grouped.
    GroupBy(GroupBy),
    /// How long a stretch of time each group by a date is.
    GroupUnit(DateUnit),
    /// Whether the groups stand from the last to the first, or as they usually do.
    GroupDescending(Option<bool>),
    /// Whether columns fit what is in them when a folder opens.
    FitColumns(bool),
    /// Whether each folder keeps a view of its own.
    PerFolder(bool),
    /// The columns after the name.
    Columns(Vec<ColumnId>),
    /// A column's width in pixels.
    Width(ColumnId, f64),
    /// How a folder without a layout of its own opens.
    FirstLayout(FirstLayout),
    /// How big the grid's tiles are.
    TileSize(TileSize),
    /// The step of the names in the layout List, 1 to 5.
    NamesSize(usize),
    /// The step of the cards, 1 to 4.
    CardsSize(usize),
    /// In pixels.
    SidebarWidth(f32),
    /// Whether the sidebar shows more than its icons.
    SidebarOpen(bool),
    /// Whether a section of the sidebar or the home page is open.
    Section {
        /// Its word in the settings.
        word: &'static str,
        /// Whether it is.
        open: bool,
    },
    /// Whether a part of the home page is there.
    Part {
        /// The part.
        key: &'static str,
        /// Whether it is.
        shown: bool,
    },
    /// Whether a section of the sidebar is there.
    ShownSection {
        /// The section.
        key: &'static str,
        /// Whether it is.
        shown: bool,
    },
    /// Whether the status bar is shown.
    StatusBar(bool),
    /// Whether the status bar counts files and folders apart.
    CountParts(bool),
    /// The keys that were changed, by command.
    Keys(BTreeMap<String, Vec<String>>),
    /// The buttons of the toolbar, or none for the first ones.
    ToolbarItems(Option<Toolbar>),
    /// Whether the bar that filters the list is over it.
    FilterBar(bool),
    /// Whether the button for tab actions is before the tabs.
    TabActions(bool),
    /// The short names of folders.
    Aliases(Option<Vec<Alias>>),
    /// Whether the Shelf shows.
    Shelf(bool),
    /// Whether the button for the Shelf shows.
    ShelfButton(bool),
    /// Whether the button for running operations is there all the time.
    StatusCenter(bool),
    /// Whether a new tab has two panes.
    TwoPanes(bool),
    /// Whether the second pane comes under the first.
    PanesOver(bool),
    /// The code editor that folders open in, by its id.
    Editor(Option<String>),
    /// Whether its button is there in every folder.
    EditorEverywhere(bool),
    /// A switch for how lists behave.
    Habit {
        /// Its word in [`SWITCHES`].
        key: &'static str,
        /// Whether it is on.
        on: bool,
    },
    /// How dates are written.
    Dates(Dates),
    /// How sizes are written.
    Sizes(Sizes),
    /// Whether the context menu has an entry.
    MenuEntry {
        /// The entry.
        key: &'static str,
        /// Whether it is there.
        shown: bool,
    },
    /// What opens at a start that brings no tabs back.
    StartPages(Vec<String>),
    /// Whether the last tabs open again.
    RestoreTabs(bool),
    /// Whether the app runs on when its window closes.
    KeepInTray(bool),
    /// Whether its icon is by the clock.
    TrayIcon(bool),
}

impl Set {
    /// The value this setting has today. None where GFiles' own holds, which only a column's width can have.
    #[must_use]
    pub fn now(&self, settings: &Settings, look: &WindowLook) -> Option<Self> {
        Some(match self {
            Self::Theme(_) => Self::Theme(settings.theme),
            Self::Backdrop(_) => Self::Backdrop(settings.backdrop),
            Self::Material(_) => Self::Material(look.choices.material),
            Self::Colors(_) => Self::Colors(Box::new(Colored {
                coloring: look.choices.coloring.clone(),
                themes: look.choices.themes.clone(),
            })),
            Self::Picture(_) => Self::Picture(Box::new(settings.wallpaper.clone())),
            Self::Font(_) => Self::Font(settings.font.clone()),
            Self::Toolbar(_) => Self::Toolbar(look.choices.toolbar),
            Self::RowSize(_) => Self::RowSize(look.row_size),
            Self::InfoPane(_) => Self::InfoPane(settings.preview.show_preview_pane),
            Self::Hidden(_) => Self::Hidden(settings.show_hidden),
            Self::ConfirmDelete(_) => Self::ConfirmDelete(settings.file_ops.confirm_delete),
            Self::Thumbnails(_) => Self::Thumbnails(settings.preview.list_thumbnails),
            Self::Sort(..) => Self::Sort(settings.sort, settings.then),
            Self::Place(_) => Self::Place(settings.folders()),
            Self::GroupBy(_) => Self::GroupBy(settings.group_by),
            Self::GroupUnit(_) => Self::GroupUnit(settings.group_unit),
            Self::GroupDescending(_) => Self::GroupDescending(settings.list.groups_desc),
            Self::FitColumns(_) => Self::FitColumns(settings.list.fit_columns),
            Self::PerFolder(_) => Self::PerFolder(settings.folder.per_folder_views),
            Self::Columns(_) => Self::Columns(settings.list_columns.clone()),
            Self::Width(column, _) => Self::Width(*column, settings.columns.get(column.def().width)?),
            Self::FirstLayout(_) => Self::FirstLayout(look.choices.habits.first_layout),
            Self::TileSize(_) => Self::TileSize(settings.tile_size),
            Self::NamesSize(_) => Self::NamesSize(look.names_size),
            Self::CardsSize(_) => Self::CardsSize(look.cards_size),
            Self::SidebarWidth(_) => Self::SidebarWidth(look.sidebar_width),
            Self::SidebarOpen(_) => Self::SidebarOpen(look.sidebar_open),
            Self::Section { word, .. } => Self::Section {
                word,
                open: settings.sidebar_folded.iter().any(|w| w == word) == (*word == HOME_TAGS),
            },
            Self::Part { key, .. } => Self::Part {
                key,
                shown: !look.choices.hidden_parts.contains(*key),
            },
            Self::ShownSection { key, .. } => Self::ShownSection {
                key,
                shown: !look.choices.hidden_sections.contains(*key),
            },
            Self::StatusBar(_) => Self::StatusBar(look.choices.status_bar),
            Self::CountParts(_) => Self::CountParts(look.choices.files_and_folders),
            Self::Keys(_) => Self::Keys(look.choices.keys.clone()),
            Self::ToolbarItems(_) => Self::ToolbarItems(look.choices.toolbar_items.clone()),
            Self::FilterBar(_) => Self::FilterBar(look.choices.filter_bar),
            Self::TabActions(_) => Self::TabActions(look.choices.tab_actions),
            Self::Aliases(_) => Self::Aliases(look.choices.aliases.clone()),
            Self::Shelf(_) => Self::Shelf(look.choices.shelf),
            Self::ShelfButton(_) => Self::ShelfButton(look.choices.shelf_button),
            Self::StatusCenter(_) => Self::StatusCenter(look.choices.status_center),
            Self::TwoPanes(_) => Self::TwoPanes(look.choices.two_panes),
            Self::PanesOver(_) => Self::PanesOver(look.choices.panes_over),
            Self::Editor(_) => Self::Editor(look.choices.editor.clone()),
            Self::EditorEverywhere(_) => Self::EditorEverywhere(look.choices.editor_everywhere),
            Self::Habit { key, .. } => Self::Habit {
                key,
                on: *switch(&mut { look.choices.habits }, key)?,
            },
            Self::Dates(_) => Self::Dates(look.choices.habits.dates),
            Self::Sizes(_) => Self::Sizes(look.choices.habits.sizes),
            Self::MenuEntry { key, .. } => Self::MenuEntry {
                key,
                shown: !look.choices.menu_left_out.contains(*key),
            },
            Self::StartPages(_) => Self::StartPages(look.choices.start_pages.clone()),
            Self::RestoreTabs(_) => Self::RestoreTabs(settings.startup.restore_tabs),
            Self::KeepInTray(_) => Self::KeepInTray(settings.startup.keep_in_tray),
            Self::TrayIcon(_) => Self::TrayIcon(!settings.tray.hide_icon),
        })
    }
}

/// The switch that is kept as `key`.
fn switch<'a>(habits: &'a mut Habits, key: &str) -> Option<&'a mut bool> {
    let (_, field) = SWITCHES.iter().find(|(own, _)| *own == key)?;
    Some(field(habits))
}

/// Takes `key` out of what is `hidden`, or puts it in.
fn show(hidden: &mut BTreeSet<String>, key: &str, shown: bool) {
    if shown {
        hidden.remove(key);
    } else {
        hidden.insert(key.to_string());
    }
}

/// A setting that gets another value.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// What it is taken over with.
    pub group: Group,
    /// Which setting, and its new value.
    pub set: Set,
}

impl Change {
    /// Makes it so.
    pub fn apply(&self, settings: &mut Settings, look: &mut WindowLook) {
        match &self.set {
            Set::Theme(theme) => settings.theme = *theme,
            Set::Backdrop(backdrop) => settings.backdrop = *backdrop,
            Set::Material(material) => look.choices.material = *material,
            Set::Colors(colored) => {
                look.choices.coloring.clone_from(&colored.coloring);
                look.choices.themes.clone_from(&colored.themes);
            }
            Set::Picture(picture) => settings.wallpaper = (**picture).clone(),
            Set::Font(font) => settings.font.clone_from(font),
            Set::Toolbar(shown) => look.choices.toolbar = *shown,
            Set::RowSize(step) => look.row_size = *step,
            Set::InfoPane(shown) => settings.preview.show_preview_pane = *shown,
            Set::Hidden(shown) => settings.show_hidden = *shown,
            Set::ConfirmDelete(asks) => settings.file_ops.confirm_delete = *asks,
            Set::Thumbnails(shown) => settings.preview.list_thumbnails = *shown,
            Set::Sort(sort, then) => {
                settings.sort = *sort;
                settings.then = *then;
            }
            Set::Place(folders) => settings.set_folders(*folders),
            Set::GroupBy(by) => settings.group_by = *by,
            Set::GroupUnit(unit) => settings.group_unit = *unit,
            Set::GroupDescending(desc) => settings.list.groups_desc = *desc,
            Set::FitColumns(on) => settings.list.fit_columns = *on,
            Set::PerFolder(own) => settings.folder.per_folder_views = *own,
            Set::Columns(columns) => settings.list_columns.clone_from(columns),
            Set::Width(column, width) => settings.columns.set(column.def().width, Some(*width)),
            Set::FirstLayout(layout) => look.choices.habits.first_layout = *layout,
            Set::TileSize(size) => settings.tile_size = *size,
            Set::NamesSize(step) => look.names_size = *step,
            Set::CardsSize(step) => look.cards_size = *step,
            Set::SidebarWidth(width) => look.sidebar_width = *width,
            Set::SidebarOpen(open) => look.sidebar_open = *open,
            Set::Section { word, open } => {
                settings.sidebar_folded.retain(|w| w != word);
                if *open == (*word == HOME_TAGS) {
                    settings.sidebar_folded.push((*word).to_string());
                }
            }
            Set::Part { key, shown } => show(&mut look.choices.hidden_parts, key, *shown),
            Set::ShownSection { key, shown } => show(&mut look.choices.hidden_sections, key, *shown),
            Set::StatusBar(shown) => look.choices.status_bar = *shown,
            Set::CountParts(apart) => look.choices.files_and_folders = *apart,
            Set::Keys(keys) => look.choices.keys.clone_from(keys),
            Set::ToolbarItems(items) => look.choices.toolbar_items.clone_from(items),
            Set::FilterBar(shown) => look.choices.filter_bar = *shown,
            Set::TabActions(shown) => look.choices.tab_actions = *shown,
            Set::Aliases(aliases) => look.choices.aliases.clone_from(aliases),
            Set::Shelf(shown) => look.choices.shelf = *shown,
            Set::ShelfButton(shown) => look.choices.shelf_button = *shown,
            Set::StatusCenter(always) => look.choices.status_center = *always,
            Set::TwoPanes(on) => look.choices.two_panes = *on,
            Set::PanesOver(over) => look.choices.panes_over = *over,
            Set::Editor(editor) => look.choices.editor.clone_from(editor),
            Set::EditorEverywhere(on) => look.choices.editor_everywhere = *on,
            Set::Habit { key, on } => {
                if let Some(switch) = switch(&mut look.choices.habits, key) {
                    *switch = *on;
                }
            }
            Set::Dates(dates) => look.choices.habits.dates = *dates,
            Set::Sizes(sizes) => look.choices.habits.sizes = *sizes,
            Set::MenuEntry { key, shown } => show(&mut look.choices.menu_left_out, key, *shown),
            Set::StartPages(pages) => look.choices.start_pages.clone_from(pages),
            Set::RestoreTabs(on) => settings.startup.restore_tabs = *on,
            Set::KeepInTray(on) => settings.startup.keep_in_tray = *on,
            Set::TrayIcon(shown) => settings.tray.hide_icon = !shown,
        }
    }
}

impl Change {
    /// Puts back `was`, what [`Set::now`] said before this was applied. A setting that has another value by now keeps
    /// it: someone chose that since.
    pub fn take_back(&self, was: Option<&Set>, settings: &mut Settings, look: &mut WindowLook) {
        if self.set.now(settings, look).as_ref() != Some(&self.set) {
            return;
        }
        match (was, &self.set) {
            (Some(was), _) => {
                let set = was.clone();
                let group = self.group;
                Self { group, set }.apply(settings, look);
            }
            (None, Set::Width(column, _)) => settings.columns.set(column.def().width, None),
            (None, _) => {}
        }
    }
}

/// A setting someone changed in Files that GFiles hasn't.
#[derive(Clone, Debug, PartialEq)]
pub struct Without {
    /// Its name in Files' file.
    pub key: String,
    /// What it is there.
    pub value: Value,
}

/// What Files' settings change in GFiles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mapped {
    /// What gets another value, by group.
    pub changes: Vec<Change>,
    /// What stays behind, by name.
    pub without: Vec<Without>,
}

/// What `files` change in a GFiles that is set as `now` and `look`. A setting that isn't in `files` has Files'
/// default. One whose value makes no sense is left out.
#[must_use]
pub fn map(files: &Map<String, Value>, now: &Settings, look: &WindowLook, takes: Takes<'_>) -> Mapped {
    let mut read = Reader {
        files,
        now,
        look,
        used: HashSet::new(),
        mapped: Mapped::default(),
    };
    read.window();
    read.commands(takes);
    read.items();
    read.habits();
    read.menus();
    read.layout();
    read.columns();
    read.sidebar();
    read.aliases();
    read.start();
    read.finish()
}

/// Goes through Files' settings.
struct Reader<'a> {
    files: &'a Map<String, Value>,
    now: &'a Settings,
    look: &'a WindowLook,
    /// The settings that have a counterpart.
    used: HashSet<&'static str>,
    mapped: Mapped,
}

impl Reader<'_> {
    /// What is saved for `key`, or Files' default.
    fn value(&mut self, key: &'static str) -> Value {
        self.used.insert(key);
        match self.files.get(key) {
            None | Some(Value::Null) => defaults::of(key).map_or(Value::Null, defaults::Own::value),
            Some(value) => value.clone(),
        }
    }

    /// Whether `key` has a value in Files' file.
    fn chosen(&mut self, key: &'static str) -> bool {
        self.used.insert(key);
        self.files.get(key).is_some_and(|value| !value.is_null())
    }

    fn flag(&mut self, key: &'static str) -> Option<bool> {
        self.value(key).as_bool()
    }

    fn number(&mut self, key: &'static str) -> Option<u64> {
        self.value(key).as_u64()
    }

    /// Takes `set` over, if there is one and it is another value than today's.
    fn set(&mut self, group: Group, set: Option<Set>) {
        if let Some(set) = set
            && set.now(self.now, self.look).as_ref() != Some(&set)
        {
            self.mapped.changes.push(Change { group, set });
        }
    }

    /// Names the value of `key` as one GFiles hasn't.
    fn without(&mut self, key: &str) {
        if let Some(value) = self.files.get(key) {
            self.mapped.without.push(Without {
                key: key.to_string(),
                value: value.clone(),
            });
        }
    }

    /// The colors someone gave parts of the window. Files has one set, for the light and the dark. The color of the
    /// window alone, one of those Files offers, is that one here too.
    fn colors(&mut self) {
        let mut colors = Colors::default();
        for area in Area::ALL {
            let set = self.value(area.in_files());
            colors.set(area, set.as_str().and_then(color));
        }
        if colors.is_empty() {
            return;
        }
        let window = colors.get(Area::Window);
        let mut alone = Colors::default();
        alone.set(Area::Window, window);
        let preset = PRESETS
            .iter()
            .find(|(_, _, color)| colors == alone && Some(*color) == window);
        let mut themes = self.look.choices.themes.clone();
        let coloring = if let Some((word, ..)) = preset {
            Coloring::Preset((*word).into())
        } else {
            let mut theme = OwnTheme::of_both("Files", colors);
            // One with these colors is there from an import before.
            let same = themes
                .iter()
                .find(|one| (one.light, one.dark) == (theme.light, theme.dark));
            let name = if let Some(one) = same {
                one.name.clone()
            } else {
                theme.name = free_name("Files", &themes);
                let name = theme.name.clone();
                themes.push(theme);
                name
            };
            Coloring::Own(name)
        };
        self.set(Group::Look, Some(Set::Colors(Box::new(Colored { coloring, themes }))));
    }

    /// The picture behind the window. Files lays it in without a veil over it.
    fn picture(&mut self) {
        let source = self.value("AppThemeBackgroundImageSource");
        let fit = self.number("AppThemeBackgroundImageFit");
        let opacity = self.value("AppThemeBackgroundImageOpacity").as_f64().unwrap_or(1.);
        // Windows may be told to put it at an edge, which nothing here does.
        for edge in [
            "AppThemeBackgroundImageVerticalAlignment",
            "AppThemeBackgroundImageHorizontalAlignment",
        ] {
            let kept = self.value(edge);
            if !kept.is_null() && !defaults::is_default(edge, &kept) {
                self.without(edge);
            }
        }
        let Some(path) = source.as_str().map(str::trim).filter(|path| !path.is_empty()) else {
            return;
        };
        if !Path::new(path).is_file() {
            // Without it the cards would only get a veil.
            self.without("AppThemeBackgroundImageSource");
            return;
        }
        let mut picture = WallpaperSettings {
            on: true,
            pictures: vec![path.into()],
            // `Stretch`: its own size, stretched, as large as fits, and covering all.
            placing: match fit {
                Some(0) => Placing::Center,
                Some(1) => Placing::Stretch,
                Some(2) => Placing::Fit,
                _ => Placing::Fill,
            },
            ..WallpaperSettings::default()
        };
        // As in Files: the picture as it is, with nothing of Glint's over it or under the cards.
        picture.look = Look {
            dim: Percent::NONE,
            readable: false,
            blur: Percent::NONE,
            tint: Percent::NONE,
            vignette: Percent::NONE,
            grain: Percent::NONE,
            texture_strength: Percent::NONE,
            frost: false,
            cover: Percent::NONE,
            ..Look::default()
        };
        picture.look.opacity = Percent::new(saturating_u8((opacity * 100.).round()));
        self.set(Group::Look, Some(Set::Picture(Box::new(picture))));
    }

    fn window(&mut self) {
        let theme = match self.value("AppThemeMode").as_str() {
            Some("Default") => Some(Theme::System),
            Some("Light") => Some(Theme::Light),
            Some("Dark") => Some(Theme::Dark),
            _ => None,
        };
        self.set(Group::Look, theme.map(Set::Theme));

        let backdrop = match self.number("AppThemeBackdropMaterial") {
            Some(0) => Some(Backdrop::Solid),
            Some(1..=4) => Some(Backdrop::Mica),
            _ => None,
        };
        self.set(Group::Look, backdrop.map(Set::Backdrop));
        let material = match self.number("AppThemeBackdropMaterial") {
            Some(1) => Some(Material::Mica),
            Some(2) => Some(Material::MicaAlt),
            Some(3) => Some(Material::Acrylic),
            Some(4) => Some(Material::ThinAcrylic),
            _ => None,
        };
        self.set(Group::Look, material.map(Set::Material));
        self.colors();
        self.picture();

        let font = self.value("AppThemeFontFamily");
        let own = defaults::is_default("AppThemeFontFamily", &font);
        let font = if own { Some("") } else { font.as_str() };
        self.set(Group::Look, font.map(|font| Set::Font(font.to_string())));

        let shown = self.flag("ShowToolbar");
        self.set(Group::Look, shown.map(Set::Toolbar));
        let step = self.step("DetailsViewSize", 5);
        self.set(Group::Look, step.map(Set::RowSize));
        let shown = self.flag("IsInfoPaneEnabled");
        self.set(Group::Look, shown.map(Set::InfoPane));
        let shown = self.flag("ShowStatusBar");
        self.set(Group::Look, shown.map(Set::StatusBar));
        let apart = match self.number("StatusBarItemCountFormat") {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        };
        self.set(Group::Look, apart.map(Set::CountParts));
        let shown = self.flag("ShowTabActions");
        self.set(Group::Look, shown.map(Set::TabActions));
        let shown = self.flag("ShowShelfPane");
        self.set(Group::Look, shown.map(Set::Shelf));
        let shown = self.flag("ShowShelfPaneToggleButton");
        self.set(Group::Look, shown.map(Set::ShelfButton));
        let always = match self.number("StatusCenterVisibility") {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        };
        self.set(Group::Look, always.map(Set::StatusCenter));
        self.editor();
    }

    /// The keys, and the buttons of the toolbar.
    fn commands(&mut self, takes: Takes<'_>) {
        let shown = self.flag("ShowFilterHeader");
        self.set(Group::Look, shown.map(Set::FilterBar));
        if self.chosen("ActionsV2") {
            let (keys, whole) = read_keys(&self.value("ActionsV2"), takes);
            self.set(Group::Look, (!keys.is_empty()).then_some(Set::Keys(keys)));
            if !whole {
                self.without("ActionsV2");
            }
        }
        if self.chosen("CustomToolbarItems")
            && let Some(theirs) = read_toolbar(&self.value("CustomToolbarItems"))
        {
            // Files saves its own as well once someone opened the dialog.
            let own = theirs.is_empty() || theirs == first_toolbar();
            let (items, whole) = toolbar_here(theirs, takes);
            self.set(Group::Look, Some(Set::ToolbarItems((!own).then_some(items))));
            if !whole {
                self.without("CustomToolbarItems");
            }
        }
    }

    /// `DevToolsSettingsService.cs`
    fn editor(&mut self) {
        /// The programs of the editors that are known here, and their ids (`glint_core::openers`).
        const EDITORS: [(&str, &str); 5] = [
            ("code", "vscode"),
            ("cursor", "cursor"),
            ("zed", "zed"),
            ("antigravity", "antigravity"),
            ("antigravity ide", "antigravity"),
        ];
        let everywhere = match self.number("OpenInIDEOption") {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        };
        self.set(Group::Look, everywhere.map(Set::EditorEverywhere));
        let path = self.value("IDEPath");
        // Without one, and with Visual Studio Code's as it begins, both take what there is.
        if let Some(path) = path.as_str().filter(|_| !defaults::is_default("IDEPath", &path)) {
            let name = path
                .trim()
                .trim_matches('"')
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            match EDITORS.iter().find(|(own, _)| *own == name) {
                Some((_, id)) => self.set(Group::Look, Some(Set::Editor(Some((*id).to_string())))),
                None => self.without("IDEPath"),
            }
        }
    }

    fn items(&mut self) {
        let shown = self.flag("ShowHiddenItems");
        self.set(Group::Files, shown.map(Set::Hidden));
        let asks = match self.number("DeleteConfirmationPolicy") {
            Some(0) => Some(true),
            Some(1) => Some(false),
            // Never. Deleting for good always asks in GFiles.
            Some(2) => {
                self.without("DeleteConfirmationPolicy");
                Some(false)
            }
            _ => None,
        };
        self.set(Group::Files, asks.map(Set::ConfirmDelete));
        let shown = self.flag("ShowThumbnails");
        self.set(Group::Files, shown.map(Set::Thumbnails));
    }

    fn habits(&mut self) {
        /// Files' switches, and their words in GFiles.
        const SAME: [(&str, &str); 10] = [
            ("ShowProtectedSystemFiles", "system_files"),
            ("ShowDotFiles", "dot_files"),
            ("ShowFileExtensions", "extensions"),
            ("ShowFileExtensionWarning", "warn_extension"),
            ("ShowCheckboxesWhenSelectingItems", "check_boxes"),
            ("SelectFilesOnHover", "hover_selects"),
            ("DoubleClickToGoUp", "blank_goes_up"),
            ("OpenFoldersInNewTab", "folders_in_new_tab"),
            ("ScrollToPreviousFolderWhenNavigatingUp", "select_left_folder"),
            ("AlwaysSwitchToNewlyOpenedTab", "follow_new_tab"),
        ];
        /// `SingleClickOpenMode.cs`: never, with a finger alone, with a mouse alone, always.
        const CLICKS: [(&str, &str); 2] = [
            ("OpenFilesWithSingleClick", "click_opens_files"),
            ("OpenFoldersWithSingleClick", "click_opens_folders"),
        ];
        for (name, key) in SAME {
            let on = self.flag(name);
            self.set(Group::Files, on.map(|on| Set::Habit { key, on }));
        }
        for (name, key) in CLICKS {
            let on = match self.number(name) {
                Some(0 | 1) => Some(false),
                Some(2 | 3) => Some(true),
                _ => None,
            };
            self.set(Group::Files, on.map(|on| Set::Habit { key, on }));
        }
        // Files begins with formats of its own. Nobody asked for those, so only one that was chosen counts.
        if self.chosen("DateTimeFormat") {
            let dates = match self.number("DateTimeFormat") {
                Some(0) => Some(Dates::Relative),
                Some(1) => Some(Dates::System),
                Some(2) => Some(Dates::Universal),
                _ => None,
            };
            self.set(Group::Files, dates.map(Set::Dates));
        }
        if self.chosen("SizeUnitFormat") {
            let sizes = match self.number("SizeUnitFormat") {
                Some(0) => Some(Sizes::Binary),
                Some(1) => Some(Sizes::Decimal),
                _ => None,
            };
            self.set(Group::Files, sizes.map(Set::Sizes));
        }
    }

    fn menus(&mut self) {
        /// The entries of the context menu, and their words in GFiles.
        const ENTRIES: [(&str, &str); 14] = [
            ("ShowCopyPath", "copy-path"),
            ("ShowPinToSideBar", "pin"),
            ("ShowEditTagsMenu", "marks"),
            ("ShowOpenInNewTab", "new-tab"),
            ("ShowOpenInNewPane", "other-pane"),
            ("ShowOpenTerminal", "terminal"),
            ("ShowSendToMenu", "copy-to"),
            ("ShowCompressionOptions", "compress"),
            ("ShowOpenInNewWindow", "new-window"),
            ("ShowCreateShortcut", "create-shortcut"),
            ("ShowCreateFolderWithSelection", "folder-with-selection"),
            ("ShowPinToStart", "pin-to-start"),
            ("ShowFlattenOptions", "flatten"),
            ("ShowCreateAlternateDataStream", "create-stream"),
        ];
        for (name, key) in ENTRIES {
            let shown = self.flag(name);
            self.set(Group::Files, shown.map(|shown| Set::MenuEntry { key, shown }));
        }
    }

    /// The size that `key` has, of `steps`.
    fn step(&mut self, key: &'static str, steps: usize) -> Option<usize> {
        let step = usize::try_from(self.number(key)?).ok()?;
        (1..=steps).contains(&step).then_some(step)
    }

    fn layout(&mut self) {
        let named = self.value("DefaultSortColumnId");
        let key = self.number("DefaultSortOption").and_then(|option| match option {
            // Only the Recycle Bin has something to sort by there.
            7 | 8 => {
                self.without("DefaultSortOption");
                None
            }
            _ => sort_key(option, named.as_str().unwrap_or_default()),
        });
        let desc = self.descending("DefaultDirectorySortDirection");
        let sort = key.zip(desc).map(|(key, desc)| {
            let sort = Sort { key, desc };
            // A list that goes by it already goes on by the ones behind it.
            let then = if sort == self.now.sort {
                self.now.then
            } else {
                Then::default()
            };
            Set::Sort(sort, then)
        });
        self.set(Group::Layout, sort);

        let among = self.flag("DefaultSortDirectoriesAlongsideFiles");
        let files_first = self.flag("DefaultSortFilesFirst");
        let place = among.zip(files_first).map(|(among, first)| folders(among, first));
        self.set(Group::Layout, place.map(Set::Place));

        let named = self.value("DefaultGroupColumnId");
        let by = self.number("DefaultGroupOption").and_then(|option| match option {
            8 | 9 => {
                self.without("DefaultGroupOption");
                None
            }
            _ => group_by(option, named.as_str().unwrap_or_default()),
        });
        self.set(Group::Layout, by.map(Set::GroupBy));
        let unit = self.number("DefaultGroupByDateUnit").and_then(date_unit);
        self.set(Group::Layout, unit.map(Set::GroupUnit));
        // Files begins with the oldest dates. Only who chose that wants it here too.
        let chosen = self.chosen("DefaultDirectoryGroupDirection");
        let desc = self.descending("DefaultDirectoryGroupDirection").filter(|_| chosen);
        self.set(Group::Layout, desc.map(|desc| Set::GroupDescending(Some(desc))));

        let all_alike = self.flag("SyncFolderPreferencesAcrossDirectories");
        self.set(Group::Layout, all_alike.map(|alike| Set::PerFolder(!alike)));

        // `FolderLayoutModes.cs`
        let first = match self.number("DefaultLayoutMode") {
            Some(0) => Some(FirstLayout::Details),
            Some(1) => Some(FirstLayout::Names),
            Some(2) => Some(FirstLayout::Cards),
            Some(3) => Some(FirstLayout::Columns),
            Some(4) => Some(FirstLayout::Grid),
            Some(5) => Some(FirstLayout::Adaptive),
            _ => None,
        };
        self.set(Group::Layout, first.map(Set::FirstLayout));
        // `ListViewSizeKind.cs`, `CardsViewSizeKind.cs`
        let step = self.step("ListViewSize", NAMES_SIZES);
        self.set(Group::Layout, step.map(Set::NamesSize));
        let step = self.step("CardsViewSize", CARDS_SIZES);
        self.set(Group::Layout, step.map(Set::CardsSize));

        // `LayoutSizeKindHelper.cs`, `GetGridViewItemWidth`: 80 px, and 20 more with each step.
        let tile = self.number("GridViewSize").filter(|step| (1..=12).contains(step));
        self.set(
            Group::Layout,
            tile.map(|step| Set::TileSize(nearest_tile(60 + 20 * step))),
        );
    }

    /// `SortDirection.cs`
    fn descending(&mut self, key: &'static str) -> Option<bool> {
        match self.number(key)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn columns(&mut self) {
        /// Files' columns that say something in any folder: the name in `ColumnOrder`, whether it is shown, its width.
        const COLUMNS: [(&str, &str, &str); 5] = [
            ("Files.Tags", "ShowFileTagColumn", "TagColumnWidth"),
            ("System.DateModified", "ShowDateColumn", "DateModifiedColumnWidth"),
            ("System.DateCreated", "ShowDateCreatedColumn", "DateCreatedColumnWidth"),
            ("System.ItemTypeText", "ShowTypeColumn", "TypeColumnWidth"),
            ("System.Size", "ShowSizeColumn", "SizeColumnWidth"),
        ];
        let fits = self.flag("AutoSizeColumnsInDetailsLayout");
        self.set(Group::Layout, fits.map(Set::FitColumns));

        let words = |value: &Value| -> Option<Vec<String>> {
            match value {
                Value::Null => Some(Vec::new()),
                Value::Array(words) => Some(words.iter().filter_map(|n| n.as_str().map(String::from)).collect()),
                _ => None,
            }
        };
        let order = words(&self.value("ColumnOrder"));
        // Each is a property's name and the width it has, if someone dragged it.
        let added = words(&self.value("DefaultPropertyColumns")).unwrap_or_default();
        let added: Vec<(&str, Option<f64>)> = added
            .iter()
            .map(|entry| match entry.rsplit_once('|') {
                Some((id, width)) => (id, width.parse().ok()),
                None => (entry.as_str(), None),
            })
            .collect();
        let properties: Vec<&str> = added.iter().map(|(id, _)| *id).collect();
        let mut shown = Some(properties.clone());
        for (id, flag, _) in COLUMNS {
            let flag = self.flag(flag);
            shown = shown.zip(flag).map(|(mut shown, flag)| {
                if flag {
                    shown.push(id);
                }
                shown
            });
        }
        let columns = order.zip(shown).map(|(order, shown)| {
            let order: Vec<&str> = order.iter().map(String::as_str).collect();
            let ids = in_order(&order, &properties)
                .into_iter()
                .filter(|id| shown.contains(id));
            let mut columns: Vec<ColumnId> = ids.filter_map(of_id).collect();
            let theirs = |column: &ColumnId| COLUMNS.iter().any(|(id, ..)| of_id(id) == Some(*column));
            for column in &self.now.list_columns {
                if !theirs(column) && !columns.contains(column) {
                    columns.push(*column);
                }
            }
            columns
        });
        self.set(Group::Layout, columns.map(Set::Columns));

        for (id, _, key) in COLUMNS {
            let value = self.value(key);
            // Someone dragged it. The width Files begins with says nothing about GFiles' columns.
            if !defaults::is_default(key, &value) {
                self.width(id, value.as_f64());
            }
        }
        for (id, width) in added {
            self.width(id, width);
        }
    }

    fn width(&mut self, id: &str, width: Option<f64>) {
        let set = of_id(id).zip(width.filter(|width| width.is_finite()));
        self.set(
            Group::Layout,
            set.map(|(column, width)| Set::Width(column, width.clamp(COLUMN.0, COLUMN.1))),
        );
    }

    fn sidebar(&mut self) {
        /// The parts that fold, and their words in GFiles' settings.
        const SECTIONS: [(&str, &str); 12] = [
            ("IsPinnedSectionExpanded", "files:pinned"),
            ("IsLibrarySectionExpanded", "files:library"),
            ("IsDriveSectionExpanded", "files:drives"),
            ("IsCloudDriveSectionExpanded", "files:cloud"),
            ("IsNetworkSectionExpanded", "files:network"),
            ("IsWslSectionExpanded", "files:wsl"),
            ("IsFileTagsSectionExpanded", "files:tags"),
            ("FoldersWidgetExpanded", "files:home-quick-access"),
            ("DrivesWidgetExpanded", "files:home-drives"),
            ("NetworkLocationsWidgetExpanded", "files:home-network"),
            ("FileTagsWidgetExpanded", HOME_TAGS),
            ("RecentFilesWidgetExpanded", "files:home-recent"),
        ];
        /// The parts of the home page, and their keys in GFiles.
        const WIDGETS: [(&str, &str); 5] = [
            ("ShowQuickAccessWidget", "quick-access"),
            ("ShowDrivesWidget", "drives"),
            ("ShowNetworkLocationsWidget", "network"),
            ("ShowFileTagsWidget", "tags"),
            ("ShowRecentFilesWidget", "recent"),
        ];
        /// The sections of the sidebar, and their keys in GFiles.
        const SHOWN: [(&str, &str); 7] = [
            ("ShowPinnedSection", "pinned"),
            ("ShowLibrarySection", "library"),
            ("ShowDrivesSection", "drives"),
            ("ShowCloudDrivesSection", "cloud"),
            ("ShowNetworkSection", "network"),
            ("ShowWslSection", "wsl"),
            ("ShowFileTagsSection", "tags"),
        ];
        let width = self.value("SidebarWidth").as_f64();
        let width = width.map(|width| nearest_f32(width.clamp(SIDEBAR.0, SIDEBAR.1)));
        self.set(Group::Sidebar, width.map(Set::SidebarWidth));
        let open = self.flag("IsSidebarOpen");
        self.set(Group::Sidebar, open.map(Set::SidebarOpen));
        for (key, word) in SECTIONS {
            let open = self.flag(key);
            self.set(Group::Sidebar, open.map(|open| Set::Section { word, open }));
        }
        for (name, key) in SHOWN {
            let shown = self.flag(name);
            self.set(Group::Sidebar, shown.map(|shown| Set::ShownSection { key, shown }));
        }
        for (name, key) in WIDGETS {
            let shown = self.flag(name);
            self.set(Group::Sidebar, shown.map(|shown| Set::Part { key, shown }));
        }
    }

    /// The short names of folders. As long as nobody changed them, Files keeps none.
    fn aliases(&mut self) {
        let Value::Array(all) = self.value("FolderAliases") else {
            return;
        };
        let mut aliases: Vec<Alias> = Vec::new();
        for one in all {
            let (Some(name), Some(path)) = (one["Name"].as_str(), one["Path"].as_str()) else {
                continue;
            };
            let name = bare(name);
            let there = |alias: &Alias| alias.name.to_lowercase() == name.to_lowercase();
            if can_be_called(name) && !path.trim().is_empty() && !aliases.iter().any(there) {
                aliases.push(Alias {
                    name: name.into(),
                    path: path.trim().into(),
                });
            }
        }
        self.set(Group::Files, Some(Set::Aliases(Some(aliases))));
    }

    fn start(&mut self) {
        let on = self.flag("ContinueLastSessionOnStartUp");
        self.set(Group::Start, on.map(Set::RestoreTabs));
        // One of three in Files: a new tab, the last tabs, or a list of pages (`MainPageViewModel.cs:286-315`).
        self.used.insert("OpenNewTabOnStartup");
        let pages = match (self.flag("OpenSpecificPageOnStartup"), self.value("TabsOnStartupList")) {
            (Some(true), Value::Array(pages)) => {
                Some(pages.iter().filter_map(Value::as_str).filter_map(page).collect())
            }
            (Some(false), _) | (Some(true), Value::Null) => Some(Vec::new()),
            _ => None,
        };
        self.set(Group::Start, pages.map(Set::StartPages));
        let two = self.flag("AlwaysOpenDualPaneInNewTab");
        self.set(Group::Start, two.map(Set::TwoPanes));
        // `ShellPaneArrangement.cs`: none, one over the other, side by side.
        let over = match self.number("ShellPaneArrangementOption") {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        };
        self.set(Group::Start, over.map(Set::PanesOver));
        let on = self.flag("CloseToBackground");
        self.set(Group::Start, on.map(Set::KeepInTray));
        let shown = self.flag("ShowSystemTrayIcon");
        self.set(Group::Start, shown.map(Set::TrayIcon));
    }

    /// Names what someone changed that has no counterpart.
    fn finish(mut self) -> Mapped {
        for (key, value) in self.files {
            if !self.used.contains(key.as_str()) && !defaults::is_internal(key) && !defaults::is_default(key, value) {
                self.without(key);
            }
        }
        self.mapped.without.sort_by(|a, b| a.key.cmp(&b.key));
        self.mapped
    }
}

/// A page of Files' as GFiles has it: the home page is no folder. None for one that only Files has.
fn page(path: &str) -> Option<String> {
    let is = |name: &str| path.eq_ignore_ascii_case(name);
    if is("Settings") || is("ReleaseNotes") || path.trim().is_empty() {
        None
    } else if is("Home") {
        Some(String::new())
    } else {
        Some(path.to_string())
    }
}

/// The tile size nearest to `px` pixels, the bigger of two that are as near.
fn nearest_tile(px: u64) -> TileSize {
    let off = |rem: f32| (rem * 16. - nearest_f32(px)).abs();
    TILE_SIZES
        .iter()
        .rev()
        .min_by(|a, b| off(a.rem).total_cmp(&off(b.rem)))
        .map_or(TileSize::Medium, |tile| tile.size)
}
