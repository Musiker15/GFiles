//! The words for the settings: GFiles' own, and Files' that have no counterpart here.

use crate::NAME;
use fg_import::{Group, Set, Stands, Toolbar, Without};
use fg_views::choices::Coloring;
use fg_views::layout_menu::first_layouts;
use fg_views::settings;
use fg_views::themes::{material_name, preset_name};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::columns::{ColumnId, offered};
use glint_model::entries::{Folders, Sort, SortKey};
use glint_model::format::plural_sentence;
use glint_model::grid::TILE_SIZES;
use glint_model::groups::{DateUnit, GROUP_BYS, GroupBy};
use glint_model::store::{Backdrop, Theme};
use serde_json::Value;

/// The groups, in the order they are listed.
pub(super) const GROUPS: [Group; 5] = [Group::Look, Group::Files, Group::Layout, Group::Sidebar, Group::Start];

/// A group's name in element ids, never shown.
pub(super) fn key(group: Group) -> &'static str {
    match group {
        Group::Look => "look",
        Group::Files => "files",
        Group::Layout => "layout",
        Group::Sidebar => "sidebar",
        Group::Start => "start",
    }
}

pub(super) fn title(group: Group) -> SharedString {
    match group {
        Group::Look => t!("Appearance"),
        Group::Files => t!("Files and folders"),
        Group::Layout => t!("Layout"),
        Group::Sidebar => t!("Sidebar and home page"),
        Group::Start => t!("Starting and closing"),
    }
}

fn on(on: bool) -> SharedString {
    if on { t!("On") } else { t!("Off") }
}

fn px_of(width: f64) -> SharedString {
    t!("{n} px", n = format!("{width:.0}"))
}

fn column(id: ColumnId) -> SharedString {
    match id {
        // The name programs use, as `System.Author`, without what comes before.
        ColumnId::Property(prop) => prop.name().rsplit('.').next().unwrap_or_default().to_string().into(),
        _ => i18n::translate(id.def().label),
    }
}

/// The sections of the sidebar and the parts of the home page fold by such a `word`.
fn section(word: &str) -> SharedString {
    let titled = |folds: Vec<(String, SharedString)>| {
        let fold = folds.into_iter().find(|(own, _)| own == word);
        fold.map(|(_, title)| title)
    };
    if let Some(title) = titled(fg_views::sidebar::folds()) {
        return t!("{section} in the sidebar", section = title);
    }
    let title = titled(fg_views::home::folds()).unwrap_or_default();
    t!("{section} on the home page", section = title)
}

/// The switch that is kept as `key`, as Settings has it.
fn habit(key: &str) -> SharedString {
    match key {
        "dot_files" => t!("Show files starting with a dot"),
        "system_files" => t!("Show protected system files"),
        "extensions" => t!("Show extensions for known file types"),
        "warn_extension" => t!("Show warning when changing file extensions"),
        "click_opens_files" => t!("Open files with a single click"),
        "click_opens_folders" => t!("Open folders with a single click"),
        "hover_selects" => t!("Select files and folders when hovering over them"),
        "blank_goes_up" => t!("Double-click a blank space to go up one folder"),
        "check_boxes" => t!("Show check boxes when selecting items"),
        "folders_in_new_tab" => t!("Open folders in a new tab"),
        "follow_new_tab" => t!("Always switch to a newly opened tab"),
        "select_left_folder" => t!("Select the previous folder when going up"),
        "mark_names" => t!("Show the names of labels and tags after the item's name"),
        "adaptive_photos" => t!("Show pictures and videos as photos in the adaptive layout"),
        "slow_click_renames" => t!("Rename with a second click on the name"),
        "tabs_by_use" => t!("Ctrl+Tab goes to the tab used last"),
        "recycle_extracted" => t!("Move an archive to the Recycle Bin after extracting it"),
        _ => key.to_string().into(),
    }
}

/// The setting's name, as Settings and the menus have it.
pub(crate) fn name(set: &Set) -> SharedString {
    match set {
        Set::Theme(_) => t!("Theme"),
        Set::Backdrop(_) => t!("Backdrop"),
        Set::Material(_) => t!("Backdrop material"),
        Set::Colors(_) => t!("Colors of the window"),
        Set::Picture(_) => t!("Background image"),
        Set::Font(_) => t!("Font"),
        Set::Toolbar(_) => t!("Toolbar"),
        Set::ToolbarItems(_) => t!("Buttons in the toolbar"),
        Set::Keys(_) => t!("Keyboard shortcuts"),
        Set::FilterBar(_) => t!("Filter bar"),
        Set::TabActions(_) => t!("Tab actions button"),
        Set::Aliases(_) => t!("Folder aliases"),
        Set::Shelf(_) => t!("Shelf"),
        Set::ShelfButton(_) => t!("Button for the Shelf"),
        Set::StatusCenter(_) => t!("Button for running operations"),
        Set::TwoPanes(_) => t!("Two panes in new tabs"),
        Set::PanesOver(_) => t!("Second pane"),
        Set::RowSize(_) => t!("Size of the rows"),
        Set::InfoPane(_) => t!("Info pane"),
        Set::Hidden(_) => t!("Show hidden items"),
        Set::ConfirmDelete(_) => t!("Ask before moving to the Recycle Bin"),
        Set::Thumbnails(_) => t!("Thumbnails in the list"),
        Set::Sort(..) => t!("Sort by"),
        Set::Place(_) => t!("Order of files and folders"),
        Set::GroupBy(_) => t!("Group by"),
        Set::GroupUnit(_) => t!("Group dates by"),
        Set::GroupDescending(_) => t!("Order of the groups"),
        Set::FitColumns(_) => t!("Fit the columns to what is in them"),
        Set::PerFolder(_) => t!("Each folder keeps its own view"),
        Set::Columns(_) => t!("Columns"),
        Set::Width(id, _) => t!("Width of the column {column}", column = column(*id)),
        Set::FirstLayout(_) => t!("Default layout"),
        Set::TileSize(_) => t!("Tile size"),
        Set::NamesSize(_) => t!("Size of the list"),
        Set::CardsSize(_) => t!("Size of the cards"),
        Set::SidebarWidth(_) => t!("Width of the sidebar"),
        Set::SidebarOpen(_) => t!("Sidebar"),
        Set::Section { word, .. } => section(word),
        Set::Part { key, .. } => {
            let part = fg_views::home::parts().into_iter().find(|(own, _)| own == key);
            t!(
                "{section} on the home page",
                section = part.map(|(_, title)| title).unwrap_or_default()
            )
        }
        Set::ShownSection { key, .. } => {
            let section = fg_views::sidebar::sections().into_iter().find(|(own, _)| own == key);
            t!(
                "{section} in the sidebar",
                section = section.map(|(_, title)| title).unwrap_or_default()
            )
        }
        Set::StatusBar(_) => t!("Status bar"),
        Set::CountParts(_) => t!("Item count format"),
        Set::Editor(_) => t!("Code editor for folders"),
        Set::EditorEverywhere(_) => t!("Show the button for the code editor"),
        Set::Habit { key, .. } => habit(key),
        Set::Dates(_) => t!("Date format"),
        Set::Sizes(_) => t!("Size format"),
        Set::MenuEntry { key, .. } => {
            let entry = settings::menu_entries().into_iter().find(|(own, _)| own == key);
            t!(
                "{entry} in the context menu",
                entry = entry.map(|(_, title)| title).unwrap_or_default()
            )
        }
        Set::StartPages(_) => t!("What opens at the start"),
        Set::RestoreTabs(_) => t!("Reopen my tabs"),
        Set::KeepInTray(_) => t!("Keep running in the tray"),
        Set::TrayIcon(_) => t!("Icon in the tray"),
    }
}

fn page_name(page: &str) -> SharedString {
    if page.is_empty() {
        t!("Home page")
    } else {
        page.to_string().into()
    }
}

/// How many commands have other keys than at first.
fn changed_keys(count: usize) -> SharedString {
    plural_sentence(count, "{n} command changed", "{n} commands changed", &[]).into()
}

/// The column a list is sorted by, and which way.
fn sorted_by(sort: Sort) -> SharedString {
    let by = match sort.key {
        SortKey::Name => t!("Name"),
        SortKey::Property(prop) => column(ColumnId::Property(prop)),
        key => {
            let id = offered(false).into_iter().find(|id| id.def().sort == key);
            id.map(column).unwrap_or_default()
        }
    };
    if sort.desc {
        t!("{column}, descending", column = by)
    } else {
        t!("{column}, ascending", column = by)
    }
}

/// When the button for running operations is there, and where the second pane.
fn place_of(set: &Set) -> SharedString {
    match set {
        Set::StatusCenter(true) => t!("Always"),
        Set::StatusCenter(_) => t!("While something runs"),
        Set::PanesOver(true) => t!("Under the first one"),
        _ => t!("Beside the first one"),
    }
}

/// How many buttons the toolbar has.
fn buttons(items: Option<&Toolbar>) -> SharedString {
    let Some(items) = items else { return t!("Default") };
    let buttons = items.values().flatten().filter(|item| item.stands != Stands::Line);
    plural_sentence(buttons.count(), "{n} button", "{n} buttons", &[]).into()
}

/// The value of a setting about the window's colors and what shows through them.
fn behind(set: &Set) -> SharedString {
    match set {
        Set::Material(material) => material_name(*material),
        Set::Colors(colored) => match &colored.coloring {
            Coloring::Usual => t!("Usual"),
            Coloring::Preset(word) => preset_name(word).unwrap_or_else(|| t!("Usual")),
            Coloring::Own(name) => name.clone().into(),
        },
        Set::Picture(picture) => match picture.pictures.first().filter(|_| picture.on) {
            Some(path) => path.display().to_string().into(),
            None => t!("No picture"),
        },
        _ => SharedString::default(),
    }
}

/// The setting's value.
pub(crate) fn value(set: &Set) -> SharedString {
    match set {
        Set::Theme(Theme::System) => t!("System"),
        Set::Theme(Theme::Light) => t!("Light"),
        Set::Theme(Theme::Dark) => t!("Dark"),
        Set::Backdrop(Backdrop::Mica) => t!("Mica"),
        Set::Backdrop(Backdrop::Solid) => t!("Solid"),
        Set::Material(_) | Set::Colors(_) | Set::Picture(_) => behind(set),
        Set::Font(font) if font.is_empty() => t!("{app}'s own", app = NAME),
        Set::Font(font) => font.clone().into(),
        Set::RowSize(step) | Set::NamesSize(step) => t!("{step} of 5", step = step),
        Set::CardsSize(step) => t!("{step} of 4", step = step),
        Set::FirstLayout(layout) => {
            let name = first_layouts().into_iter().find(|(own, _)| own == layout);
            name.map(|(_, name)| name).unwrap_or_default()
        }
        Set::Sort(sort, _) => sorted_by(*sort),
        Set::GroupBy(by) => {
            let option = GROUP_BYS.iter().find(|option| option.by == *by);
            match by {
                GroupBy::Name => t!("Name"),
                GroupBy::Column(id) => column(*id),
                _ => option.map(|option| i18n::translate(option.label)).unwrap_or_default(),
            }
        }
        Set::Place(Folders::First) => t!("Folders first"),
        Set::Place(Folders::Last) => t!("Files first"),
        Set::Place(Folders::Mixed) => t!("Files and folders together"),
        Set::GroupDescending(desc) => settings::group_order_name(*desc),
        Set::GroupUnit(DateUnit::Year) => t!("Year"),
        Set::GroupUnit(DateUnit::Month) => t!("Month"),
        Set::GroupUnit(DateUnit::Day) => t!("Day"),
        Set::Columns(ids) if ids.is_empty() => t!("None"),
        Set::Columns(ids) => {
            let names: Vec<SharedString> = ids.iter().map(|id| column(*id)).collect();
            i18n::list(&names).into()
        }
        Set::Width(_, width) => px_of(*width),
        Set::SidebarWidth(width) => px_of(f64::from(*width)),
        Set::TileSize(size) => {
            let tile = TILE_SIZES.iter().find(|tile| tile.size == *size);
            tile.map(|tile| i18n::translate(tile.label)).unwrap_or_default()
        }
        Set::Section { open, .. } => {
            if *open {
                t!("Unfolded")
            } else {
                t!("Folded")
            }
        }
        Set::Dates(dates) => settings::date_name(*dates),
        Set::Sizes(sizes) => settings::size_name(*sizes),
        Set::CountParts(false) => t!("Total item count"),
        Set::CountParts(true) => t!("Separate file and folder counts"),
        Set::Editor(None) => t!("The first one found"),
        Set::Editor(Some(id)) if id.is_empty() => t!("None"),
        Set::Editor(Some(id)) => id.clone().into(),
        Set::EditorEverywhere(true) => t!("In every folder"),
        Set::EditorEverywhere(false) => t!("In Git repositories"),
        Set::Part { shown, .. } | Set::ShownSection { shown, .. } | Set::MenuEntry { shown, .. } => {
            if *shown {
                t!("Shown")
            } else {
                t!("Hidden")
            }
        }
        Set::StartPages(pages) if pages.is_empty() => t!("Home page"),
        Set::StartPages(pages) => {
            let names: Vec<SharedString> = pages.iter().map(|page| page_name(page)).collect();
            i18n::list(&names).into()
        }
        Set::Keys(keys) => changed_keys(keys.len()),
        Set::Aliases(None) => t!("Usual"),
        Set::Aliases(Some(aliases)) if aliases.is_empty() => t!("None"),
        Set::Aliases(Some(aliases)) => {
            let names = aliases.iter().map(|alias| alias.name.clone().into());
            i18n::list(&names.collect::<Vec<SharedString>>()).into()
        }
        Set::ToolbarItems(items) => buttons(items.as_ref()),
        Set::StatusCenter(_) | Set::PanesOver(_) => place_of(set),
        Set::FilterBar(is)
        | Set::TabActions(is)
        | Set::Shelf(is)
        | Set::ShelfButton(is)
        | Set::TwoPanes(is)
        | Set::Toolbar(is)
        | Set::StatusBar(is)
        | Set::InfoPane(is)
        | Set::Hidden(is)
        | Set::ConfirmDelete(is)
        | Set::Thumbnails(is)
        | Set::FitColumns(is)
        | Set::PerFolder(is)
        | Set::SidebarOpen(is)
        | Set::RestoreTabs(is)
        | Set::KeepInTray(is)
        | Set::TrayIcon(is)
        | Set::Habit { on: is, .. } => on(*is),
    }
}

/// What a setting of Files' that GFiles hasn't is about: its name in Files, or for many that belong together what they
/// are. None for one this doesn't know.
fn theirs(key: &str) -> Option<SharedString> {
    Some(match key {
        "AreAlternateStreamsVisible" => t!("Show alternate data streams"),
        "OpenFoldersInColumnsViewWithSingleClick" => t!("Open items with a single click"),
        "CalculateFolderSizes" => t!("Calculate folder sizes"),
        "DeleteConfirmationPolicy" => t!("Ask before deleting"),
        "OpenSpecificPageOnStartup" | "OpenSpecificPageOnStartupPath" | "OpenNewTabOnStartup" | "TabsOnStartupList" => {
            t!("What opens at the start")
        }
        "OpenTabInExistingInstance" => t!("Open folders from other apps in a tab"),
        "ReverseTabScrollDirection" => t!("Scroll direction over the tabs"),
        "EnableNaturalLanguageSearch" => t!("Search in natural language"),
        "ConflictsResolveOption" => t!("What happens when a name is taken"),
        "ShowHashesDictionary" => t!("Hashes in the properties"),
        "EnableThumbnailCache" | "ThumbnailCacheSizeLimit" => t!("Thumbnail cache"),
        "EnableSmoothScrolling" => t!("Smooth scrolling"),
        "DefaultSortOption" => t!("Sort by"),
        "ColumnsViewSize" => t!("Size of the items in columns"),
        "ShowBackgroundRunningNotification" => t!("Notice that the app keeps running"),
        "IDEPath" => t!("Code editor for folders"),
        "ActionsV2" => t!("Keyboard shortcuts"),
        "CustomToolbarItems" => t!("Buttons in the toolbar"),
        _ if key.starts_with("AppThemeBackgroundImage") => t!("Background image"),
        _ if key.starts_with("AppTheme") => t!("Colors of the window"),
        _ if key.starts_with("Archive") => t!("How archives are created"),
        "DefaultGroupOption" => t!("Group by"),
        _ if key.ends_with("Section") || key.ends_with("SectionExpanded") => t!("Sections of the sidebar"),
        _ if key.starts_with("Show") && key.ends_with("Column") => t!("Columns"),
        _ => return None,
    })
}

/// The value of such a setting, where it says something: most choices are only numbers in Files' file.
fn their_value(without: &Without) -> Option<SharedString> {
    match (without.key.as_str(), &without.value) {
        ("DeleteConfirmationPolicy", _) => Some(t!("Never")),
        (_, Value::Bool(is)) => Some(on(*is)),
        (_, Value::String(text)) if !text.trim().is_empty() => Some(text.clone().into()),
        _ => None,
    }
}

/// A line for each setting that stays behind. Several that go by one name share a line, without their values.
pub(super) fn left_behind(without: &[Without]) -> Vec<(SharedString, Option<SharedString>)> {
    let mut lines: Vec<(SharedString, Option<SharedString>)> = Vec::new();
    for one in without {
        let name = theirs(&one.key).unwrap_or_else(|| one.key.clone().into());
        if let Some((_, value)) = lines.iter_mut().find(|(line, _)| *line == name) {
            *value = None;
        } else {
            lines.push((name, their_value(one)));
        }
    }
    lines
}
