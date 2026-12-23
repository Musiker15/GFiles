//! The words for the settings: GFiles' own, and Files' that have no counterpart here.

use crate::NAME;
use fg_import::{Group, Set, Without};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::columns::{COLUMN_ORDER, ColumnId};
use glint_model::entries::SortKey;
use glint_model::grid::TILE_SIZES;
use glint_model::groups::GROUP_BYS;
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
    i18n::translate(id.def().label)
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

/// The setting's name, as Settings and the menus have it.
pub(super) fn name(set: &Set) -> SharedString {
    match set {
        Set::Theme(_) => t!("Theme"),
        Set::Backdrop(_) => t!("Backdrop"),
        Set::Font(_) => t!("Font"),
        Set::Toolbar(_) => t!("Toolbar"),
        Set::RowSize(_) => t!("Size of the rows"),
        Set::InfoPane(_) => t!("Info pane"),
        Set::Hidden(_) => t!("Show hidden items"),
        Set::ConfirmDelete(_) => t!("Ask before moving to the Recycle Bin"),
        Set::Thumbnails(_) => t!("Thumbnails in the list"),
        Set::Sort(_) => t!("Sort by"),
        Set::FoldersFirst(_) => t!("Folders first"),
        Set::GroupBy(_) => t!("Group by"),
        Set::PerFolder(_) => t!("Each folder keeps its own view"),
        Set::Columns(_) => t!("Columns"),
        Set::Width(id, _) => t!("Width of the column {column}", column = column(*id)),
        Set::TileSize(_) => t!("Tile size"),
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

/// The setting's value.
pub(super) fn value(set: &Set) -> SharedString {
    match set {
        Set::Theme(Theme::System) => t!("System"),
        Set::Theme(Theme::Light) => t!("Light"),
        Set::Theme(Theme::Dark) => t!("Dark"),
        Set::Backdrop(Backdrop::Mica) => t!("Mica"),
        Set::Backdrop(Backdrop::Solid) => t!("Solid"),
        Set::Font(font) if font.is_empty() => t!("{app}'s own", app = NAME),
        Set::Font(font) => font.clone().into(),
        Set::RowSize(step) => t!("{step} of 5", step = step),
        Set::Sort(sort) => {
            let by = COLUMN_ORDER.iter().find(|id| id.def().sort == sort.key);
            let by = match by {
                Some(id) if sort.key != SortKey::Name => column(*id),
                _ => t!("Name"),
            };
            if sort.desc {
                t!("{column}, descending", column = by)
            } else {
                t!("{column}, ascending", column = by)
            }
        }
        Set::GroupBy(by) => {
            let option = GROUP_BYS.iter().find(|option| option.by == *by);
            option.map(|option| i18n::translate(option.label)).unwrap_or_default()
        }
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
        Set::Part { shown, .. } | Set::ShownSection { shown, .. } => {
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
        Set::Toolbar(is)
        | Set::StatusBar(is)
        | Set::InfoPane(is)
        | Set::Hidden(is)
        | Set::ConfirmDelete(is)
        | Set::Thumbnails(is)
        | Set::FoldersFirst(is)
        | Set::PerFolder(is)
        | Set::SidebarOpen(is)
        | Set::RestoreTabs(is)
        | Set::KeepInTray(is)
        | Set::TrayIcon(is) => on(*is),
    }
}

/// What a setting of Files' that GFiles hasn't is about: its name in Files, or for many that belong together what they
/// are. None for one this doesn't know.
fn theirs(key: &str) -> Option<SharedString> {
    Some(match key {
        "AppThemeBackdropMaterial" => t!("Backdrop"),
        "ShowProtectedSystemFiles" => t!("Show protected system files"),
        "AreAlternateStreamsVisible" => t!("Show alternate data streams"),
        "ShowDotFiles" => t!("Show dot files"),
        "OpenFilesWithSingleClick" | "OpenFoldersWithSingleClick" | "OpenFoldersInColumnsViewWithSingleClick" => {
            t!("Open items with a single click")
        }
        "OpenFoldersInNewTab" => t!("Open folders in a new tab"),
        "ScrollToPreviousFolderWhenNavigatingUp" => t!("Scroll to the previous folder when going up"),
        "CalculateFolderSizes" => t!("Calculate folder sizes"),
        "ShowFileExtensions" => t!("Show file extensions"),
        "DeleteConfirmationPolicy" => t!("Ask before deleting"),
        "SelectFilesOnHover" => t!("Select items the pointer rests on"),
        "DoubleClickToGoUp" => t!("Double-click an empty spot to go up"),
        "ShowFileExtensionWarning" => t!("Warn when a file extension changes"),
        "ShowCheckboxesWhenSelectingItems" => t!("Check boxes on selected items"),
        "SizeUnitFormat" => t!("Size format"),
        "FolderAliases" => t!("Folder aliases"),
        "OpenSpecificPageOnStartup" | "OpenSpecificPageOnStartupPath" | "OpenNewTabOnStartup" | "TabsOnStartupList" => {
            t!("What opens at the start")
        }
        "OpenTabInExistingInstance" => t!("Open folders from other apps in a tab"),
        "DateTimeFormat" => t!("Date format"),
        "AlwaysOpenDualPaneInNewTab" | "ShellPaneArrangementOption" => t!("Dual pane"),
        "AlwaysSwitchToNewlyOpenedTab" => t!("Switch to new tabs"),
        "ReverseTabScrollDirection" => t!("Scroll direction over the tabs"),
        "EnableNaturalLanguageSearch" => t!("Search in natural language"),
        "ConflictsResolveOption" => t!("What happens when a name is taken"),
        "ShowHashesDictionary" => t!("Hashes in the properties"),
        "ShowShelfPane" | "ShowShelfPaneToggleButton" => t!("Shelf"),
        "ShowFilterHeader" => t!("Filter above the list"),
        "EnableThumbnailCache" | "ThumbnailCacheSizeLimit" => t!("Thumbnail cache"),
        "EnableSmoothScrolling" => t!("Smooth scrolling"),
        "DefaultLayoutMode" => t!("Layout"),
        "DefaultSortOption" | "DefaultSortFilesFirst" | "DefaultSortColumnId" => t!("Sort by"),
        "ListViewSize" | "CardsViewSize" | "ColumnsViewSize" => t!("Size of the items"),
        "ShowBackgroundRunningNotification" => t!("Notice that the app keeps running"),
        "OpenInIDEOption" | "IDEPath" => t!("Open in an IDE"),
        "ActionsV2" => t!("Keyboard shortcuts"),
        "ShowStatusBar" | "StatusBarItemCountFormat" => t!("Status bar"),
        "ShowTabActions" | "StatusCenterVisibility" => t!("Buttons in the title bar"),
        "CustomToolbarItems" => t!("Buttons in the toolbar"),
        "ShowPinToSideBar"
        | "ShowPinToStart"
        | "ShowEditTagsMenu"
        | "ShowCompressionOptions"
        | "ShowFlattenOptions"
        | "ShowSendToMenu"
        | "ShowOpenInNewTab"
        | "ShowOpenInNewWindow"
        | "ShowOpenInNewPane"
        | "ShowOpenTerminal"
        | "ShowCopyPath"
        | "ShowCreateFolderWithSelection"
        | "ShowCreateAlternateDataStream"
        | "ShowCreateShortcut" => t!("Entries of the context menu"),
        "DefaultPropertyColumns" | "AutoSizeColumnsInDetailsLayout" => t!("Columns"),
        _ if key.starts_with("AppThemeBackgroundImage") => t!("Background image"),
        _ if key.starts_with("AppTheme") => t!("Colors of the window"),
        _ if key.starts_with("Archive") => t!("How archives are created"),
        _ if key.starts_with("DefaultGroup") || key == "DefaultDirectoryGroupDirection" => t!("Group by"),
        _ if key.ends_with("Section") || key.ends_with("SectionExpanded") => t!("Sections of the sidebar"),
        _ if key.starts_with("Show") && key.ends_with("Column") => t!("Columns"),
        _ => return None,
    })
}

/// The value of such a setting, where it says something: most choices are only numbers in Files' file.
fn their_value(without: &Without) -> Option<SharedString> {
    match (without.key.as_str(), &without.value) {
        ("AppThemeBackdropMaterial", _) => Some(t!("Acrylic")),
        ("DeleteConfirmationPolicy", _) => Some(t!("Never")),
        ("DefaultSortFilesFirst", _) => Some(t!("Files first")),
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
