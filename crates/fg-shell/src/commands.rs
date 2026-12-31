//! Every command there is a key or a button for, under the name Files gives it (`CommandCodes`), or one of our own where
//! Files has none. The keys someone chose, the toolbar and what comes over from Files go by these names. A command that
//! Glint or the window answers as an action is that action. The others are done here.

use crate::actions::explorer;
use crate::compact;
use crate::file_actions::rules::{self, Shown};
use crate::file_actions::{self, FileAction};
use crate::{connections, drives, extensions, keys, locked, profiles};
use fg_import::Takes;
use fg_views::commands::{self, Command};
use fg_views::keys::Chosen;
use fg_views::layout_menu::{LayoutAdaptive, LayoutChoice};
use fg_views::sort_menu::Pick;
use fg_views::tab_bar;
use glint_core::shell::QuarterTurn;
use glint_explorer::explorer::{self, NavOptions};
use glint_explorer::{core_bridge, state};
use glint_kit::actions as glint;
use glint_kit::i18n::is_rtl;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::archives::CompressFormat;
use glint_model::columns::ColumnId;
use glint_model::english;
use glint_model::entries::{FileEntry, Folders, SortKey, is_archived, is_recycled};
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use glint_model::store::ViewMode;
use glint_views::components::arrange::{Arrange, Arranged};
use glint_views::components::command_bar::Facts;
use glint_views::components::menus::{self, MenuEvent, can_backdrop, can_rotate, can_wallpaper, in_shell, on_disk};
use glint_views::components::palette;
use glint_views::components::sidebar::pins;
use glint_views::notices;
use std::path::PathBuf;
use std::sync::LazyLock;

/// Does the command of this name, one that has no action of its own.
#[derive(Clone, PartialEq, Eq, Debug, Action)]
#[action(namespace = gfiles, no_json)]
pub(crate) struct RunCommand {
    pub(crate) code: &'static str,
}

/// How a command is done, and when.
#[derive(Clone, Copy)]
enum Does {
    /// As its action, which what has the keyboard answers, when this says so.
    Action(fn(&Now, &App) -> bool),
    /// As this one of the actions on files and folders, by their rules.
    File(FileAction),
    /// With the list: sorted, grouped or selected another way.
    List(Pick),
    /// Groups it by this date, each group as long as this.
    Dates(GroupBy, DateUnit),
    /// As this event of a menu. None where it doesn't fit.
    Menu(fn(&Now) -> Option<MenuEvent>),
    /// This, whenever something of [`Now`] says so.
    Do(fn(&Now) -> bool, fn(&mut Window, &mut App)),
}

/// What is shown and selected.
struct Now<'a> {
    facts: Facts,
    /// The folder on a disk, where there is one to make something in.
    folder: Option<PathBuf>,
    chosen: Vec<&'a FileEntry>,
    /// For the actions on files.
    shown: Shown,
    /// It is only asked what fits, so nothing has the paths written down for it: there can be a hundred thousand.
    only_asked: bool,
    /// The folder isn't empty.
    some_entries: bool,
    /// Something is on the Shelf.
    on_shelf: bool,
}

impl<'a> Now<'a> {
    fn read(only_asked: bool, cx: &'a App) -> Self {
        let mapped = LayoutChoice::of(cx) == LayoutChoice::DiskMap;
        let explorer = explorer::explorer(cx).read(cx);
        let facts = Facts::read(explorer, mapped, state::settings(cx));
        let tab = explorer.active_tab();
        Self {
            folder: tab
                .filter(|_| facts.can_make() && !facts.access.read_only && !facts.on_device())
                .map(|tab| tab.location.to_path_buf()),
            chosen: tab.map(|tab| tab.rows.chosen(&tab.selection)).unwrap_or_default(),
            shown: file_actions::shown(cx),
            only_asked,
            some_entries: tab.is_some_and(|tab| !tab.entries().is_empty()),
            on_shelf: !explorer.basket().is_empty(),
            facts,
        }
    }

    fn one(&self) -> Option<&'a FileEntry> {
        match *self.chosen.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// The paths of what is selected, where something is and `fits` says so of all of it. None are in it where it is only
    /// asked.
    fn all(&self, fits: impl Fn(&FileEntry) -> bool) -> Option<Vec<PathBuf>> {
        let fit = !self.chosen.is_empty() && self.chosen.iter().all(|entry| fits(entry));
        let taken = if self.only_asked { 0 } else { self.chosen.len() };
        fit.then(|| self.chosen.iter().take(taken).map(|entry| entry.path.clone()).collect())
    }

    /// The folder selected, or the one shown where nothing is.
    fn a_folder(&self) -> Option<Location> {
        match self.chosen.as_slice() {
            [] if self.facts.on_device() => Some(self.facts.location.clone()),
            [] => self.folder.as_deref().map(Location::from_path),
            [one] if one.dir && in_shell(one) => Some(Location::from_path(&one.path)),
            _ => None,
        }
    }
}

fn texts(paths: Vec<PathBuf>) -> Vec<String> {
    paths.into_iter().map(into_text).collect()
}

fn always(_: &Now, _: &App) -> bool {
    true
}

fn some(now: &Now, _: &App) -> bool {
    !now.chosen.is_empty()
}

/// Something is selected and can be changed.
fn some_to_change(now: &Now, _: &App) -> bool {
    !now.chosen.is_empty() && !now.facts.access.read_only
}

/// Something is selected that can have a label, tags or a comment: nothing on a phone keeps them.
fn some_to_mark(now: &Now, cx: &App) -> bool {
    some_to_change(now, cx) && !now.facts.on_device()
}

/// Something is selected and can be cut: what can be changed, and what is in the Recycle Bin.
fn some_to_cut(now: &Now, cx: &App) -> bool {
    some_to_change(now, cx) || !now.chosen.is_empty() && now.facts.access.bin
}

/// Something is selected and can be deleted, in an archive too. In the Recycle Bin, read-only otherwise, that is for good,
/// and allowed.
fn some_to_delete(now: &Now, _: &App) -> bool {
    !now.chosen.is_empty() && (!now.facts.is_fixed() || now.facts.access.bin)
}

/// Something is selected and can get another name.
fn some_to_rename(now: &Now, _: &App) -> bool {
    !now.chosen.is_empty() && !now.facts.keeps_names()
}

/// The folder shown takes files and folders, in an archive too.
fn takes_files(now: &Now, _: &App) -> bool {
    now.facts.can_make() && !now.facts.is_fixed()
}

/// The folder selected takes files, or the one shown where nothing is.
fn selection_takes_files(now: &Now, cx: &App) -> bool {
    match now.chosen.as_slice() {
        [] => takes_files(now, cx),
        [one] => one.dir && (in_shell(one) || (is_archived(one) && now.facts.changeable)),
        _ => false,
    }
}

fn in_a_folder(now: &Now, _: &App) -> bool {
    now.folder.is_some()
}

fn a_list(now: &Now, _: &App) -> bool {
    now.facts.can_view()
}

fn two_panes(_: &Now, cx: &App) -> bool {
    explorer::explorer(cx).read(cx).is_split()
}

/// Two panes that can be compared: neither shows a phone.
fn two_to_compare(now: &Now, cx: &App) -> bool {
    let explorer = explorer::explorer(cx).read(cx);
    let mut shown = explorer.visible_tabs().into_iter().filter_map(|tab| explorer.tab(tab));
    two_panes(now, cx) && !shown.any(|tab| tab.location.is_on_device())
}

/// Whether tabs are to the left of the one shown, or to its right.
fn tabs_beside(left: bool, cx: &App) -> bool {
    let explorer = explorer::explorer(cx).read(cx);
    tab_bar::in_bar(explorer).is_some_and(|(tabs, front)| {
        let edge = if left == is_rtl() { tabs.last() } else { tabs.first() };
        edge.is_some_and(|edge| *edge != front)
    })
}

fn formats_drive(_: &Now, cx: &App) -> bool {
    drives::can(keys::FormatDrive.name(), cx).unwrap_or(false)
}

/// Whether this window makes connections to servers.
fn connects(_: &Now, cx: &App) -> bool {
    connections::has_any_way(cx)
}

/// Whether a folder with a password is open.
fn locks(_: &Now, cx: &App) -> bool {
    locked::is_any_open(cx)
}

/// Whether this window can be of another profile.
fn has_profiles(_: &Now, cx: &App) -> bool {
    profiles::can_here(cx)
}

/// Whether this window has extensions.
fn has_extensions(_: &Now, cx: &App) -> bool {
    extensions::can_here(cx)
}

fn cleans_drive(_: &Now, cx: &App) -> bool {
    drives::can(keys::CleanUpDrive.name(), cx).unwrap_or(false)
}

fn compress(now: &Now, format: CompressFormat) -> Option<MenuEvent> {
    let paths = texts(now.all(on_disk).filter(|_| now.folder.is_some())?);
    Some(MenuEvent::Compress { paths, format })
}

fn rotate(now: &Now, turn: QuarterTurn) -> Option<MenuEvent> {
    let paths = now.all(can_rotate)?;
    Some(MenuEvent::Rotate { paths, turn })
}

/// Everything of the Recycle Bin, what a filter hides as well.
fn all_of_the_bin(cx: &App) -> Vec<PathBuf> {
    let tab = explorer::explorer(cx).read(cx).active_tab();
    let entries = tab.map(explorer::Tab::entries).unwrap_or_default();
    entries
        .iter()
        .filter(|entry| is_recycled(entry))
        .map(|entry| entry.path.clone())
        .collect()
}

/// The Recycle Bin is shown, and something is in it.
fn full_bin(now: &Now) -> bool {
    now.facts.access.bin && now.some_entries
}

/// What the Shelf holds can come to the folder shown.
fn from_shelf(now: &Now, _: &App) -> bool {
    now.on_shelf && now.facts.can_make() && !now.facts.access.read_only
}

fn restore_all(_: &mut Window, cx: &mut App) {
    let paths = all_of_the_bin(cx);
    if !paths.is_empty() {
        menus::run(MenuEvent::Restore { paths }, cx);
    }
}

fn run_as_admin(window: &mut Window, cx: &mut App) {
    let one = Now::read(false, cx).one().map(|one| one.path.clone());
    let (Some(one), Some(main)) = (one, core_bridge::main_window(cx)) else {
        return;
    };
    let work = glint_core::shell::run_as_admin(main, one);
    notices::report(t!("Couldn't run it as administrator"), work, window, cx);
}

fn is_program(now: &Now) -> bool {
    const PROGRAMS: &[&str] = &["exe", "bat", "cmd", "msi", "com"];
    now.one()
        .is_some_and(|one| !one.dir && on_disk(one) && PROGRAMS.contains(&one.ext()))
}

fn in_the_other_pane(_: &mut Window, cx: &mut App) {
    if let Some(folder) = Now::read(false, cx).a_folder() {
        explorer(cx, |e, cx| e.open_in_other_pane(folder, None, cx).detach());
    }
}

fn this_in_the_other_pane(_: &mut Window, cx: &mut App) {
    explorer(cx, |e, cx| {
        let here = e.current_location().clone();
        e.open_in_other_pane(here, None, cx).detach();
    });
}

/// The folder to pin: none on a phone, which Quick access doesn't take.
fn pinnable(now: &Now) -> Option<Location> {
    now.a_folder().filter(|folder| !folder.is_on_device())
}

fn toggle_pin(window: &mut Window, cx: &mut App) {
    if let Some(folder) = pinnable(&Now::read(false, cx)) {
        pins::toggle(&folder, window, cx);
    }
}

fn go_home(_: &mut Window, cx: &mut App) {
    let home = Location::Place(Place::ThisPc);
    explorer(cx, |e, cx| e.navigate(home, NavOptions::default(), cx));
}

struct Row {
    command: Command,
    does: Does,
}

/// A command that is an action of its own.
macro_rules! action {
    ($code:literal, $what:expr, $sign:ident, $action:expr, $when:expr) => {
        Row {
            command: Command {
                code: $code,
                what: $what,
                sign: IconName::$sign,
                action: || Box::new($action),
            },
            does: Does::Action($when),
        }
    };
}

/// One of [`FileAction`].
macro_rules! file {
    ($code:literal, $which:ident) => {
        Row {
            command: Command {
                code: $code,
                what: FileAction::$which.words(),
                sign: FileAction::$which.icon(),
                action: || FileAction::$which.command(),
            },
            does: Does::File(FileAction::$which),
        }
    };
}

/// A command done here.
macro_rules! own {
    ($code:literal, $what:expr, $sign:ident, $does:expr) => {
        Row {
            command: Command {
                code: $code,
                what: $what,
                sign: IconName::$sign,
                action: || Box::new(RunCommand { code: $code }),
            },
            does: $does,
        }
    };
}

/// The list sorted or grouped.
macro_rules! arranged {
    ($code:literal, $what:expr, $sign:ident, $how:expr) => {
        own!($code, $what, $sign, Does::List(Pick::Arrange($how)))
    };
}

const DELETED: GroupBy = GroupBy::Column(ColumnId::Deleted);

/// In the order the dialog for the toolbar lists them.
static TABLE: &[Row] = &[
    // FileSystem
    file!("AddItem", NewItem),
    action!(
        "CreateFolder",
        english!("New folder"),
        FolderPlus,
        glint::NewFolder,
        takes_files
    ),
    own!(
        "CreateFile",
        english!("New text document"),
        FilePlus,
        Does::Menu(|now| { now.folder.as_ref().map(|_| MenuEvent::NewTextDocument) })
    ),
    file!("CreateFoldersFromList", NewFolders),
    file!("NewDatabase", NewDatabase),
    file!("CreateFolderWithSelection", FolderWithSelection),
    file!("DuplicateItem", Duplicate),
    file!("CreateShortcut", Shortcut),
    file!("CreateShortcutFromDialog", NewShortcut),
    file!("CreateAlternateDataStream", Stream),
    action!("CutItem", english!("Cut"), Scissors, glint::Cut, some_to_cut),
    action!("CopyItem", english!("Copy"), Copy, glint::Copy, some),
    action!(
        "CopyItemPath",
        english!("Copy path"),
        ClipboardCopy,
        glint::CopyPath,
        a_list
    ),
    action!(
        "CopyItemPathWithQuotes",
        english!("Copy the path with quotes"),
        ClipboardCopy,
        keys::CopyPathQuoted,
        a_list
    ),
    action!(
        "PasteItem",
        english!("Paste"),
        ClipboardPaste,
        glint::Paste,
        takes_files
    ),
    action!(
        "PasteItemToSelection",
        english!("Paste into the folder selected"),
        ClipboardPaste,
        keys::PasteIntoSelection,
        selection_takes_files
    ),
    own!(
        "PasteItemAsShortcut",
        english!("Paste as link"),
        Link,
        Does::Menu(|now| {
            let folder = now.folder.clone()?;
            Some(MenuEvent::PasteAsLink { folder })
        })
    ),
    action!("Rename", english!("Rename"), PenLine, glint::Rename, some_to_rename),
    own!(
        "ShareItem",
        english!("Share…"),
        Share2,
        Does::Menu(|now| {
            let paths = texts(now.all(|entry| !entry.dir && on_disk(entry))?);
            Some(MenuEvent::Share { paths })
        })
    ),
    action!("DeleteItem", english!("Delete"), Trash, glint::Delete, some_to_delete),
    action!(
        "DeleteItemPermanently",
        english!("Delete permanently"),
        Trash,
        glint::DeletePermanently,
        some_to_delete
    ),
    file!("FlattenFolder", Flatten),
    own!(
        "EmptyRecycleBin",
        english!("Empty the Recycle Bin"),
        Trash,
        Does::Menu(|now| { full_bin(now).then_some(MenuEvent::EmptyRecycleBin) })
    ),
    own!(
        "RestoreAllRecycleBin",
        english!("Restore all items"),
        Undo2,
        Does::Do(full_bin, restore_all)
    ),
    own!(
        "RestoreRecycleBin",
        english!("Restore"),
        Undo2,
        Does::Menu(|now| {
            let paths = now.all(is_recycled)?;
            Some(MenuEvent::Restore { paths })
        })
    ),
    action!(
        "ConnectToServer",
        english!("Connect to a server or cloud…"),
        PlugZap,
        keys::ConnectToServer,
        connects
    ),
    action!(
        "MapNetworkDrive",
        english!("Map network drive…"),
        HardDrive,
        keys::MapNetworkDrive,
        always
    ),
    action!(
        "LockFolders",
        english!("Lock all folders with a password"),
        Lock,
        keys::LockFolders,
        locks
    ),
    file!("NewLockedFolder", NewLocked),
    file!("ProtectFolder", Protect),
    file!("FolderRules", Rules),
    file!("WhoHoldsFile", WhoHolds),
    action!(
        "NewProfile",
        english!("New profile…"),
        User,
        keys::NewProfile,
        has_profiles
    ),
    action!(
        "ManageProfiles",
        english!("Manage profiles…"),
        User,
        keys::ManageProfiles,
        has_profiles
    ),
    action!(
        "ManageExtensions",
        english!("Extensions…"),
        Blocks,
        keys::ManageExtensions,
        has_extensions
    ),
    action!(
        "FormatDrive",
        english!("Format the drive…"),
        HardDrive,
        keys::FormatDrive,
        formats_drive
    ),
    action!(
        "OpenStorageSense",
        english!("Clean up the drive"),
        BrushCleaning,
        keys::CleanUpDrive,
        cleans_drive
    ),
    // Open
    action!("OpenItem", english!("Open"), FolderOpen, glint::OpenItem, some),
    own!(
        "OpenItemWithApplicationPicker",
        english!("Open with…"),
        AppWindow,
        Does::Menu(|now| {
            let path = now.one().filter(|one| !one.dir)?.path.clone();
            Some(MenuEvent::OpenWithPicker { path })
        })
    ),
    own!(
        "OpenFileLocation",
        english!("Open file location"),
        FolderOpen,
        Does::Menu(|now| {
            let path = now
                .one()
                .filter(|_| now.facts.shows.find || now.facts.shows.flat)?
                .path
                .clone();
            Some(MenuEvent::OpenFileLocation { path })
        })
    ),
    action!(
        "OpenInNewTab",
        english!("Open in new tab"),
        SquarePlus,
        glint::OpenInNewTab,
        |now, _| { now.chosen.iter().any(|entry| entry.dir) }
    ),
    own!(
        "OpenInNewWindow",
        english!("Open in new window"),
        AppWindow,
        Does::Menu(|now| {
            Some(MenuEvent::OpenInNewWindow {
                folder: now.a_folder()?,
            })
        })
    ),
    own!(
        "OpenInOtherPane",
        english!("Open in the other pane"),
        PanelRight,
        Does::Do(|now| now.a_folder().is_some(), in_the_other_pane)
    ),
    own!(
        "OpenCurrentFolderInOtherPane",
        english!("Open this folder in the other pane"),
        PanelRight,
        Does::Do(|now| now.facts.folder.in_folder, this_in_the_other_pane)
    ),
    action!(
        "OpenProperties",
        english!("Properties"),
        Info,
        glint::Properties,
        a_list
    ),
    action!(
        "OpenClassicProperties",
        english!("Windows' properties"),
        Info,
        keys::WindowsProperties,
        a_list
    ),
    action!(
        "OpenTerminal",
        english!("Open in Terminal"),
        SquareTerminal,
        keys::OpenTerminal,
        in_a_folder
    ),
    file!("OpenTerminalAsAdmin", TerminalAsAdmin),
    file!("OpenInIDE", OpenInEditor),
    file!("OpenRepoInIDE", OpenRepoInEditor),
    file!("EditInNotepad", Notepad),
    action!(
        "LaunchPreviewPopup",
        english!("Quick Look"),
        Eye,
        glint::QuickLook,
        some
    ),
    // Content
    action!("RefreshItems", english!("Refresh"), RefreshCw, glint::Refresh, always),
    own!(
        "CompressIntoArchive",
        english!("Compress with options…"),
        SlidersHorizontal,
        Does::Menu(|now| {
            let paths = texts(now.all(on_disk).filter(|_| now.folder.is_some())?);
            Some(MenuEvent::CompressWithOptions { paths })
        })
    ),
    own!(
        "CompressIntoZip",
        english!("Compress to a zip file"),
        FileArchive,
        Does::Menu(|now| compress(now, CompressFormat::Zip))
    ),
    own!(
        "CompressIntoSevenZip",
        english!("Compress to a 7z file"),
        FileArchive,
        Does::Menu(|now| { compress(now, CompressFormat::SevenZ) })
    ),
    file!("DecompressArchive", ExtractFiles),
    file!("DecompressArchiveHere", ExtractHere),
    file!("DecompressArchiveHereSmart", ExtractSmart),
    file!("DecompressArchiveToChildFolder", ExtractToFolder),
    file!("ConvertFiles", Convert),
    file!("CombinePdfs", PdfCombine),
    file!("EditPdfPages", PdfPages),
    file!("ShrinkPdfs", PdfSmaller),
    file!("LockPdf", PdfLock),
    file!("UnlockPdf", PdfUnlock),
    file!("EditDatabase", Database),
    file!("PlayAll", PlayAll),
    own!(
        "RotateLeft",
        english!("Rotate left"),
        RotateCcwSquare,
        Does::Menu(|now| rotate(now, QuarterTurn::Counterclockwise))
    ),
    own!(
        "RotateRight",
        english!("Rotate right"),
        RotateCwSquare,
        Does::Menu(|now| rotate(now, QuarterTurn::Clockwise))
    ),
    own!(
        "SetAsWallpaperBackground",
        english!("Set as desktop background"),
        Wallpaper,
        Does::Menu(|now| {
            let path = now.one().filter(|one| can_wallpaper(one))?.path.clone();
            Some(MenuEvent::SetWallpaper { path })
        })
    ),
    file!("SetAsSlideshowBackground", Slideshow),
    file!("SetAsLockscreenBackground", LockScreen),
    own!(
        "SetAsAppBackground",
        english!("Set as GFiles' wallpaper"),
        Images,
        Does::Menu(|now| {
            Some(MenuEvent::SetOwnWallpaper {
                paths: now.all(can_backdrop)?,
            })
        })
    ),
    file!("InstallFont", InstallFont),
    file!("InstallInfDriver", InstallDriver),
    file!("InstallPackage", InstallPackage),
    file!("RepairPackage", RepairPackage),
    file!("UninstallPackage", UninstallPackage),
    file!("InstallCertificate", InstallCertificate),
    own!(
        "RunAsAdmin",
        english!("Run as administrator"),
        ShieldCheck,
        Does::Do(is_program, run_as_admin)
    ),
    file!("RunAsAnotherUser", RunAsAnotherUser),
    file!("RunWithPowershell", RunWithPowerShell),
    // Selection
    action!(
        "SelectAll",
        english!("Select all"),
        ListChecks,
        glint::SelectAll,
        a_list
    ),
    own!(
        "InvertSelection",
        english!("Invert selection"),
        SquareDashedMousePointer,
        Does::List(Pick::Invert)
    ),
    own!(
        "ClearSelection",
        english!("Clear selection"),
        X,
        Does::List(Pick::Clear)
    ),
    // Display
    action!("LayoutDetails", english!("Details"), List, glint::ListView, a_list),
    action!("LayoutList", english!("List"), Columns2, glint::NamesView, a_list),
    action!("LayoutCards", english!("Cards"), LayoutList, glint::CardsView, a_list),
    action!("LayoutGrid", english!("Grid"), LayoutGrid, glint::GridView, a_list),
    action!("LayoutPhotos", english!("Photos"), Images, glint::PhotosView, a_list),
    action!(
        "LayoutColumns",
        english!("Columns"),
        Columns3,
        glint::ColumnsView,
        a_list
    ),
    action!("LayoutTree", english!("Tree"), ListTree, glint::TreeView, a_list),
    action!("LayoutAdaptive", english!("Adaptive"), Sparkles, LayoutAdaptive, a_list),
    action!(
        "LayoutIncreaseSize",
        english!("Larger items"),
        ZoomIn,
        glint::GridLarger,
        a_list
    ),
    action!(
        "LayoutDecreaseSize",
        english!("Smaller items"),
        ZoomOut,
        glint::GridSmaller,
        a_list
    ),
    action!(
        "CustomizeColumns",
        english!("Choose columns…"),
        Columns3,
        glint::ChooseColumns,
        a_list
    ),
    action!(
        "AutoFitColumns",
        english!("Fit all columns"),
        Columns3,
        glint::FitColumns,
        |now, _| {
            now.facts.can_view() && matches!(now.facts.view, ViewMode::List | ViewMode::Tree) && !now.facts.shows.mapped
        }
    ),
    arranged!(
        "SortByName",
        english!("Sort by name"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Name)
    ),
    arranged!(
        "SortByDateModified",
        english!("Sort by date modified"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Modified)
    ),
    arranged!(
        "SortByDateCreated",
        english!("Sort by date created"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Created)
    ),
    arranged!(
        "SortBySize",
        english!("Sort by size"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Size)
    ),
    arranged!(
        "SortByType",
        english!("Sort by type"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Type)
    ),
    arranged!(
        "SortBySyncStatus",
        english!("Sort by sync status"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Sync)
    ),
    arranged!(
        "SortByTag",
        english!("Sort by label"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Label)
    ),
    arranged!(
        "SortByPath",
        english!("Sort by path"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Path)
    ),
    arranged!(
        "SortByOriginalFolder",
        english!("Sort by original folder"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Origin)
    ),
    // What the Recycle Bin has of an item as its date is that.
    arranged!(
        "SortByDateDeleted",
        english!("Sort by date deleted"),
        ArrowUpDown,
        Arrange::Sort(SortKey::Modified)
    ),
    arranged!(
        "SortAscending",
        english!("Sort ascending"),
        ArrowUp,
        Arrange::SortDescending(false)
    ),
    arranged!(
        "SortDescending",
        english!("Sort descending"),
        ArrowDown,
        Arrange::SortDescending(true)
    ),
    arranged!(
        "ToggleSortDirection",
        english!("Sort the other way round"),
        ArrowUpDown,
        Arrange::TurnSort
    ),
    arranged!(
        "SortFoldersFirst",
        english!("Folders first"),
        Folder,
        Arrange::Folders(Folders::First)
    ),
    arranged!(
        "SortFilesFirst",
        english!("Files first"),
        File,
        Arrange::Folders(Folders::Last)
    ),
    arranged!(
        "SortFilesAndFoldersTogether",
        english!("Files and folders together"),
        Folders,
        Arrange::Folders(Folders::Mixed)
    ),
    arranged!(
        "GroupByNone",
        english!("Without groups"),
        Layers,
        Arrange::Group(GroupBy::None)
    ),
    arranged!(
        "GroupByName",
        english!("Group by name"),
        Layers,
        Arrange::Group(GroupBy::Name)
    ),
    arranged!(
        "GroupByDateModified",
        english!("Group by date modified"),
        Layers,
        Arrange::Group(GroupBy::Date)
    ),
    arranged!(
        "GroupByDateCreated",
        english!("Group by date created"),
        Layers,
        Arrange::Group(GroupBy::Column(ColumnId::Created))
    ),
    arranged!(
        "GroupBySize",
        english!("Group by size"),
        Layers,
        Arrange::Group(GroupBy::Size)
    ),
    arranged!(
        "GroupByType",
        english!("Group by type"),
        Layers,
        Arrange::Group(GroupBy::Type)
    ),
    arranged!(
        "GroupBySyncStatus",
        english!("Group by sync status"),
        Layers,
        Arrange::Group(GroupBy::Column(ColumnId::Sync))
    ),
    arranged!(
        "GroupByTag",
        english!("Group by label"),
        Layers,
        Arrange::Group(GroupBy::Label)
    ),
    arranged!(
        "GroupByFolderPath",
        english!("Group by folder path"),
        Layers,
        Arrange::Group(GroupBy::Column(ColumnId::Path))
    ),
    arranged!(
        "GroupByOriginalFolder",
        english!("Group by original folder"),
        Layers,
        Arrange::Group(GroupBy::Column(ColumnId::Origin))
    ),
    arranged!(
        "GroupByDateDeleted",
        english!("Group by date deleted"),
        Layers,
        Arrange::Group(DELETED)
    ),
    arranged!(
        "GroupAscending",
        english!("Groups in ascending order"),
        ArrowUp,
        Arrange::GroupsDescending(false)
    ),
    arranged!(
        "GroupDescending",
        english!("Groups in descending order"),
        ArrowDown,
        Arrange::GroupsDescending(true)
    ),
    arranged!(
        "CollapseAllGroups",
        english!("Collapse all groups"),
        ChevronsDownUp,
        Arrange::CloseGroups(true)
    ),
    arranged!(
        "ExpandAllGroups",
        english!("Expand all groups"),
        ChevronsUpDown,
        Arrange::CloseGroups(false)
    ),
    own!(
        "ToggleGroupDirection",
        english!("Groups the other way round"),
        ArrowUpDown,
        Does::Do(
            |now| now.facts.can_view(),
            |_, cx| explorer(cx, |e, cx| {
                if let Some(desc) = e
                    .active_tab()
                    .and_then(|tab| Arranged::of(tab, cx))
                    .map(|all| all.groups_descending())
                {
                    e.set_group_desc(!desc, cx);
                }
            })
        )
    ),
    arranged!(
        "GroupByYear",
        english!("Group dates by year"),
        Calendar,
        Arrange::Unit(DateUnit::Year)
    ),
    arranged!(
        "GroupByMonth",
        english!("Group dates by month"),
        Calendar,
        Arrange::Unit(DateUnit::Month)
    ),
    arranged!(
        "GroupByDay",
        english!("Group dates by day"),
        Calendar,
        Arrange::Unit(DateUnit::Day)
    ),
    own!(
        "GroupByDateDeletedYear",
        english!("Group by date deleted, by year"),
        Calendar,
        Does::Dates(DELETED, DateUnit::Year)
    ),
    own!(
        "GroupByDateDeletedMonth",
        english!("Group by date deleted, by month"),
        Calendar,
        Does::Dates(DELETED, DateUnit::Month)
    ),
    own!(
        "GroupByDateDeletedDay",
        english!("Group by date deleted, by day"),
        Calendar,
        Does::Dates(DELETED, DateUnit::Day)
    ),
    own!(
        "GroupByDateModifiedYear",
        english!("Group by date modified, by year"),
        Calendar,
        Does::Dates(GroupBy::Date, DateUnit::Year)
    ),
    own!(
        "GroupByDateModifiedMonth",
        english!("Group by date modified, by month"),
        Calendar,
        Does::Dates(GroupBy::Date, DateUnit::Month)
    ),
    own!(
        "GroupByDateModifiedDay",
        english!("Group by date modified, by day"),
        Calendar,
        Does::Dates(GroupBy::Date, DateUnit::Day)
    ),
    arranged!(
        "ToggleGroupByDateUnit",
        english!("Switch between groups by year, month and day"),
        Calendar,
        Arrange::NextUnit
    ),
    // Navigation
    action!("NavigateBack", english!("Back"), ArrowLeft, glint::Back, always),
    action!(
        "NavigateForward",
        english!("Forward"),
        ArrowRight,
        glint::Forward,
        always
    ),
    action!("NavigateUp", english!("Up"), ArrowUp, glint::Up, always),
    own!("NavigateHome", english!("Home"), House, Does::Do(|_| true, go_home)),
    action!("NewTab", english!("New tab"), SquarePlus, glint::NewTab, always),
    action!("NewWindow", english!("New window"), AppWindow, glint::NewWindow, always),
    action!(
        "DuplicateSelectedTab",
        english!("Duplicate the tab"),
        CopyPlus,
        keys::DuplicateTab,
        always
    ),
    action!(
        "TogglePinTab",
        english!("Pin or unpin the tab"),
        Pin,
        keys::TogglePinTab,
        always
    ),
    action!(
        "RenameTab",
        english!("Rename the tab…"),
        PenLine,
        keys::RenameTab,
        always
    ),
    action!("SearchTabs", english!("Search tabs…"), Search, keys::SearchTabs, always),
    action!(
        "CloseSelectedTab",
        english!("Close the tab"),
        X,
        glint::CloseTab,
        always
    ),
    action!(
        "CloseOtherTabsSelected",
        english!("Close the other tabs"),
        X,
        keys::CloseOtherTabs,
        always
    ),
    action!(
        "CloseTabsToTheLeftSelected",
        english!("Close the tabs to the left"),
        ArrowLeftToLine,
        keys::CloseTabsLeft,
        |_, cx| tabs_beside(true, cx)
    ),
    action!(
        "CloseTabsToTheRightSelected",
        english!("Close the tabs to the right"),
        ArrowRightToLine,
        keys::CloseTabsRight,
        |_, cx| tabs_beside(false, cx)
    ),
    action!(
        "CloseAllTabs",
        english!("Close all tabs, and the window"),
        X,
        keys::CloseAllTabs,
        always
    ),
    action!(
        "ReopenClosedTab",
        english!("Reopen the last closed tab"),
        RotateCcw,
        glint::ReopenClosedTab,
        always
    ),
    action!("NextTab", english!("Next tab"), ArrowRight, glint::NextTab, always),
    action!(
        "PreviousTab",
        english!("Previous tab"),
        ArrowLeft,
        glint::PreviousTab,
        always
    ),
    action!(
        "ToggleDualPane",
        english!("Two panes"),
        Columns2,
        glint::DualPane,
        always
    ),
    action!(
        "SplitPaneVertically",
        english!("Split the tab side by side"),
        Columns2,
        keys::SplitVertically,
        always
    ),
    action!(
        "SplitPaneHorizontally",
        english!("Split the tab one over the other"),
        Rows2,
        keys::SplitHorizontally,
        always
    ),
    action!(
        "CloseActivePane",
        english!("Close the pane"),
        X,
        keys::ClosePane,
        two_panes
    ),
    action!(
        "FocusOtherPane",
        english!("The other pane"),
        PanelRight,
        glint::OtherPane,
        two_panes
    ),
    // Global and Show
    action!("Undo", english!("Undo"), Undo2, glint::Undo, |_, cx| {
        explorer::explorer(cx).read(cx).next_undo().is_some()
    }),
    action!("Redo", english!("Redo"), Redo2, keys::Redo, |_, cx| explorer::explorer(
        cx
    )
    .read(cx)
    .next_redo()
    .is_some()),
    action!("Search", english!("Search"), Search, glint::SearchHere, always),
    action!(
        "EditPath",
        english!("Type a path"),
        PenLine,
        glint::FocusAddress,
        always
    ),
    action!(
        "OpenCommandPalette",
        english!("Command palette"),
        Command,
        glint::CommandPalette,
        always
    ),
    action!(
        "OpenSettings",
        english!("Settings"),
        Settings,
        glint::OpenSettings,
        always
    ),
    file!("OpenSettingsFile", OpenSettingsFile),
    action!(
        "CustomizeToolbar",
        english!("Customize toolbar…"),
        SlidersHorizontal,
        keys::CustomizeToolbar,
        always
    ),
    action!("OpenHelp", english!("Help"), CircleQuestionMark, keys::OpenHelp, always),
    file!("OpenLogFile", OpenLog),
    file!("OpenLogFileLocation", OpenLogFolder),
    action!(
        "ToggleFullScreen",
        english!("Full screen"),
        Maximize2,
        keys::ToggleFullScreen,
        always
    ),
    action!(
        "ToggleCompactOverlay",
        english!("Small window in front, or back to the big one"),
        PictureInPicture2,
        keys::ToggleCompact,
        always
    ),
    action!(
        "EnterCompactOverlay",
        english!("Small window in front"),
        PictureInPicture2,
        keys::EnterCompact,
        |_, _| !compact::is_on()
    ),
    action!(
        "ExitCompactOverlay",
        english!("Back to the big window"),
        Maximize2,
        keys::ExitCompact,
        |_, _| compact::is_on()
    ),
    action!(
        "ToggleSidebar",
        english!("Show or hide the sidebar"),
        PanelLeft,
        keys::ToggleSidebar,
        always
    ),
    action!(
        "ToggleSideTabs",
        english!("Tabs at the side, or at the top"),
        Rows3,
        keys::ToggleSideTabs,
        always
    ),
    action!(
        "ToggleToolbar",
        english!("Show or hide the toolbar"),
        PanelTop,
        keys::ToggleToolbar,
        always
    ),
    action!(
        "ToggleInfoPane",
        english!("Info pane"),
        PanelRight,
        glint::TogglePreview,
        always
    ),
    action!("ToggleShelfPane", english!("Shelf"), Inbox, glint::ToggleBasket, always),
    action!(
        "ToggleShowHiddenItems",
        english!("Hidden items"),
        EyeOff,
        glint::ToggleHidden,
        always
    ),
    action!(
        "ToggleDotFilesSetting",
        english!("Show or hide files that start with a dot"),
        EyeOff,
        keys::ToggleDotFiles,
        always
    ),
    action!(
        "ToggleShowFileExtensions",
        english!("Show or hide file extensions"),
        FileType,
        keys::ToggleExtensions,
        always
    ),
    action!(
        "ToggleFilterHeader",
        english!("Show or hide the filter bar"),
        ListFilter,
        keys::ToggleFilterBar,
        always
    ),
    action!(
        "SetLightTheme",
        english!("Light theme"),
        Sun,
        keys::SetLightTheme,
        always
    ),
    action!("SetDarkTheme", english!("Dark theme"), Moon, keys::SetDarkTheme, always),
    action!(
        "SetDefaultTheme",
        english!("Windows' theme"),
        Monitor,
        keys::SetWindowsTheme,
        always
    ),
    action!(
        "ToggleAppTheme",
        english!("Switch between light and dark"),
        SunMoon,
        keys::SwitchTheme,
        always
    ),
    // Sidebar, Start and Tags
    own!(
        "PinFolderToSidebar",
        english!("Pin the folder to the sidebar, or unpin it"),
        Pin,
        Does::Do(|now| pinnable(now).is_some(), toggle_pin)
    ),
    file!("PinToStart", PinToStart),
    action!(
        "RemoveTags",
        english!("Take the label off"),
        Tag,
        glint::ClearLabel,
        some_to_mark
    ),
    // Git
    file!("GitClone", GitClone),
    file!("GitInit", GitInit),
    file!("GitFetch", GitFetch),
    file!("GitPull", GitPull),
    file!("GitPush", GitPush),
    file!("GitSync", GitSync),
    // Glint's, for which Files has no name.
    action!(
        "GitNewBranch",
        english!("Git: Create branch…"),
        GitBranch,
        keys::GitNewBranch,
        |_, cx| { file_actions::can(keys::GitNewBranch.name(), cx).unwrap_or(false) }
    ),
    action!("EditTags", english!("Edit tags…"), Tags, glint::EditTags, some_to_mark),
    action!(
        "EditComment",
        english!("Edit comment…"),
        MessageSquare,
        glint::EditComment,
        some_to_mark
    ),
    action!(
        "AddToBasket",
        english!("Add to the Shelf"),
        Inbox,
        glint::AddToBasket,
        some
    ),
    action!(
        "GoToFolderAlias",
        english!("Go to a folder alias"),
        Link,
        keys::TypeAlias,
        always
    ),
    action!(
        "CopyShelfHere",
        english!("Shelf: copy everything here"),
        ClipboardPaste,
        keys::CopyShelfHere,
        from_shelf
    ),
    action!(
        "MoveShelfHere",
        english!("Shelf: move everything here"),
        FolderInput,
        keys::MoveShelfHere,
        from_shelf
    ),
    action!("FlatView", english!("Flat view"), Layers, glint::FlatView, |now, _| {
        now.facts.shows.flat || now.facts.folder.can_flat
    }),
    action!(
        "DiskUsage",
        english!("Disk usage"),
        ChartPie,
        glint::DiskUsage,
        |now, _| now.facts.can_map()
    ),
    action!(
        "TimeMachine",
        english!("Time Machine"),
        RotateCcwClock,
        glint::ToggleTimeMachine,
        in_a_folder
    ),
    action!(
        "CompareFiles",
        english!("Compare files"),
        GitCompare,
        glint::CompareFiles,
        |now, _| now.facts.pair.is_some()
    ),
    action!(
        "ComparePanes",
        english!("Compare the panes"),
        GitCompare,
        glint::ComparePanes,
        two_to_compare
    ),
    action!(
        "SwapPanes",
        english!("Swap the panes"),
        ArrowLeftRight,
        glint::SwapPanes,
        two_panes
    ),
    action!(
        "CleanUp",
        english!("Clean up"),
        BrushCleaning,
        glint::CleanUp,
        in_a_folder
    ),
    action!(
        "HopMode",
        english!("Hop to something by its letters"),
        Keyboard,
        glint::HopMode,
        always
    ),
    action!(
        "ShowShortcuts",
        english!("Keyboard shortcuts"),
        Keyboard,
        glint::ShowShortcuts,
        always
    ),
];

static COMMANDS: LazyLock<Vec<Command>> = LazyLock::new(|| TABLE.iter().map(|row| row.command).collect());

/// Names them all, for the keys and the toolbar.
pub(crate) fn offer() {
    commands::offer(&COMMANDS);
}

/// What of Files' keys and buttons can come along.
pub(crate) const TAKES: Takes<'_> = Takes {
    command: &|code| commands::of(code).is_some(),
    key: &|keys| {
        let stays = fg_views::keys::holder(keys, &Chosen::new()).is_some_and(|holder| holder.stays);
        !stays && fg_views::keys::check(keys).is_ok()
    },
    first: &fg_views::keys::first_keys,
};

/// Has the toolbar and the palette ask here when each can be used.
pub(crate) fn init(cx: &mut App) {
    commands::set_rule(cx, |commands, cx| {
        let now = Now::read(true, cx);
        commands.iter().map(|command| can(command.code, &now, cx)).collect()
    });
    palette::only_when(cx, |name, cx| {
        if let Some(can) = drives::can(name, cx).or_else(|| file_actions::can(name, cx)) {
            can
        } else if name == keys::CopyShelfHere.name() || name == keys::MoveShelfHere.name() {
            from_shelf(&Now::read(true, cx), cx)
        } else if name == keys::Redo.name() {
            explorer::explorer(cx).read(cx).next_redo().is_some()
        } else {
            // What someone put a key on is in the palette under a name of its own.
            name != RunCommand { code: "" }.name()
        }
    });
}

fn row(code: &str) -> Option<&'static Row> {
    TABLE.iter().find(|row| row.command.code == code)
}

/// Whether the command kept under `code` can do something `now`.
fn can(code: &str, now: &Now, cx: &App) -> bool {
    let Some(row) = row(code) else { return false };
    match row.does {
        Does::Action(when) => when(now, cx),
        Does::File(action) => rules::fits(action, now.shown, &now.chosen),
        Does::List(Pick::Clear) => !now.chosen.is_empty(),
        Does::List(_) | Does::Dates(..) => now.facts.can_view(),
        Does::Menu(event) => event(now).is_some(),
        Does::Do(when, _) => when(now),
    }
}

/// The commands that can do something now.
#[cfg(test)]
pub(crate) fn fitting(cx: &App) -> Vec<&'static str> {
    let now = Now::read(true, cx);
    let codes = TABLE.iter().map(|row| row.command.code);
    codes.filter(|code| can(code, &now, cx)).collect()
}

/// Does the command kept under `code`, one that has no action of its own, if it can.
pub(crate) fn run(code: &str, window: &mut Window, cx: &mut App) {
    let Some(row) = row(code) else { return };
    let now = Now::read(false, cx);
    if !can(code, &now, cx) {
        return;
    }
    match row.does {
        Does::List(pick) => pick.run(cx),
        Does::Dates(by, unit) => explorer(cx, |e, cx| {
            e.set_group(by, cx);
            e.set_group_unit(unit, cx);
        }),
        Does::Menu(event) => {
            if let Some(event) = event(&now) {
                menus::run(event, cx);
            }
        }
        Does::Do(_, act) => act(window, cx),
        Does::Action(_) | Does::File(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fg_import::ALSO;
    use std::collections::HashSet;

    /// Files' commands that aren't here, and why.
    const LEFT_OUT: &[&str] = &[
        // Later stages.
        "OpenReleaseNotes",
        // Windows lets no program do it.
        "UnpinFromStart",
        // They are about what a menu was opened on, and need that.
        "OpenAllTagged",
        "CopyItemFromSidebar",
        "CopyItemFromShelf",
        "CutItemFromShelf",
        "DeleteItemFromShelf",
        // The list's own key, for the row the keys are at.
        "ToggleSelect",
    ];

    #[test]
    fn every_command_of_files_is_here_or_left_out_for_a_reason() {
        let list = include_str!("../../../docs/feature-parity.md");
        let mut missing = Vec::new();
        for line in list.lines() {
            let name = line.strip_prefix("| ").and_then(|line| line.split(' ').next());
            let Some(code) = name.and_then(|name| name.strip_suffix("Action")) else {
                continue;
            };
            let of_a_menu = code.ends_with("FromHome") || code.ends_with("FromSidebar");
            if code.is_empty() {
                continue;
            }
            let known = row(code).is_some() || ALSO.iter().any(|(other, own)| *other == code && row(own).is_some());
            assert!(!(known && LEFT_OUT.contains(&code)), "{code} is here after all");
            if !known && !LEFT_OUT.contains(&code) && (!of_a_menu || code == "PinFolderToSidebar") {
                missing.push(code);
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn no_two_commands_are_the_same() {
        let (mut codes, mut names, mut actions) = (HashSet::new(), HashSet::new(), Vec::<Box<dyn Action>>::new());
        for Row { command, .. } in TABLE {
            assert!(codes.insert(command.code), "{} twice", command.code);
            assert!(names.insert(command.what), "two are called {}", command.what);
            let action = (command.action)();
            let same = actions.iter().any(|other| other.partial_eq(&*action));
            assert!(!same, "{} does what another one does", command.code);
            actions.push(action);
        }
        for (other, own) in ALSO {
            assert!(row(other).is_none() && row(own).is_some(), "{other}");
        }
    }
}
