//! Files' keys over Glint's (Files v4.4, `src/Files.App/Actions/**`, one action per file). Where both bind a key,
//! Files' meaning holds, once GFiles can do what Files does there; until then Glint's stays.
//!
//! The first key of an action is the one menus and tooltips show, so an action Files adds a second key to has its
//! usual one here too, in front.

use crate::file_actions::OFFERED;
use fg_views::layout_menu::LayoutAdaptive;
use glint_kit::actions::{self as glint, Binding};
use glint_model::english;
use std::sync::LazyLock;

/// Commands Files has and Glint doesn't.
mod commands {
    use gpui_kit::actions;

    actions!(
        gfiles,
        [
            ToggleSidebar,
            ToggleToolbar,
            CopyPathQuoted,
            PasteIntoSelection,
            ExtractFiles,
            ExtractHere,
            ExtractSmart,
            ExtractToFolder,
            GitClone,
            GitFetch,
            GitInit,
            GitNewBranch,
            GitPull,
            GitPush,
            GitSync,
            DuplicateTab,
            TogglePinTab,
            RenameTab,
            SearchTabs,
            CloseAllTabs,
            CloseOtherTabs,
            OpenTerminal,
            ToggleFullScreen,
            SplitVertically,
            SplitHorizontally,
            ClosePane,
            WindowsProperties,
            ConnectToServer,
            MapNetworkDrive,
            NewLockedFolder,
            NewFolders,
            NewDatabase,
            DuplicateItems,
            ProtectFolder,
            FolderRules,
            LockFolders,
            NewProfile,
            ManageProfiles,
            ManageExtensions,
            FormatDrive,
            CleanUpDrive,
            Redo,
            NewItem,
            OpenInEditor,
            OpenRepoInEditor,
            NewShortcut,
            CreateShortcut,
            FolderWithSelection,
            CreateStream,
            ConvertFiles,
            CombinePdfs,
            EditPdfPages,
            ShrinkPdfs,
            LockPdf,
            UnlockPdf,
            EditDatabase,
            FlattenFolder,
            WhoHolds,
            PinToStart,
            InstallCertificate,
            InstallFont,
            InstallDriver,
            InstallPackage,
            RepairPackage,
            UninstallPackage,
            RunAsAnotherUser,
            RunWithPowerShell,
            TerminalAsAdmin,
            PlayAll,
            SetLockScreen,
            SetSlideshow,
            EditInNotepad,
            OpenLog,
            OpenLogFolder,
            OpenSettingsFile,
            ToggleFilterBar,
            ToggleSideTabs,
            ToggleDotFiles,
            ToggleExtensions,
            SetLightTheme,
            SetDarkTheme,
            SetWindowsTheme,
            SwitchTheme,
            CustomizeToolbar,
            OpenHelp,
            CloseTabsLeft,
            CloseTabsRight,
            ToggleCompact,
            EnterCompact,
            ExitCompact,
            TypeAlias,
            CopyShelfHere,
            MoveShelfHere,
        ]
    );
}
pub(crate) use commands::*;

macro_rules! bind {
    ($keys:literal, $context:literal, $action:expr, $what:literal) => {
        Binding {
            keys: $keys,
            context: $context,
            action: || Box::new($action),
            what: english!($what),
        }
    };
}

/// What Glint can do and GFiles can't, so that nothing offers it.
pub(crate) const LEFT_OUT: &[&str] = &[
    // Which sections the sidebar shows is on the page General of the settings.
    "glint::EditSidebar",
    // The info pane has one place here, at the end of the window.
    "glint::MovePreview",
    // By their ids: these read the tabs of the pane with the keyboard, and a tab here has its own two panes. Files'
    // commands for the first two are offered instead.
    "close-other-tabs",
    "duplicate-tab",
    "move-tab",
    // It speaks of Glint's other view with two panes, each with tabs of its own; "Two panes" is offered instead.
    "dual",
    // What the Shelf does here.
    "basket-drawer",
    "add-to-basket",
    "basket-move",
    "basket-copy",
    "basket-zip",
    "basket-rename",
    "basket-empty",
];

/// Commands without a key, in Files too, and one that Glint's own words don't fit.
static WITHOUT_KEYS: LazyLock<Vec<glint::Offered>> = LazyLock::new(|| {
    let bound = |command: &glint::Offered| {
        let name = (command.0)().name();
        FILES.iter().any(|binding| (binding.action)().name() == name)
    };
    let actions = OFFERED.iter().filter(|command| !bound(command));
    SOME.iter().chain(actions).copied().collect()
});

static SOME: &[glint::Offered] = &[
    (|| Box::new(TogglePinTab), english!("Pin or unpin the tab")),
    (|| Box::new(RenameTab), english!("Rename the tab…")),
    (|| Box::new(CloseOtherTabs), english!("Close the other tabs")),
    // Global/GoToFolderAliasAction.cs. Files has the key that types an @, which many keyboards need two hands for.
    (|| Box::new(TypeAlias), english!("Go to a folder alias")),
    (|| Box::new(CopyShelfHere), english!("Shelf: copy everything here")),
    (|| Box::new(MoveShelfHere), english!("Shelf: move everything here")),
    (|| Box::new(glint::DualPane), english!("Two panes")),
    // FileSystem/FormatDriveAction.cs, Open/OpenStorageSenseAction.cs
    (|| Box::new(ConnectToServer), english!("Connect to a server or cloud…")),
    (|| Box::new(MapNetworkDrive), english!("Map network drive…")),
    (|| Box::new(NewLockedFolder), english!("New folder with a password…")),
    (|| Box::new(ProtectFolder), english!("Protect with a password…")),
    (|| Box::new(FolderRules), english!("Rules…")),
    (|| Box::new(WhoHolds), english!("Who has it open?")),
    (|| Box::new(ToggleSideTabs), english!("Tabs at the side, or at the top")),
    (|| Box::new(LockFolders), english!("Lock all folders with a password")),
    (|| Box::new(NewProfile), english!("New profile…")),
    (|| Box::new(ManageProfiles), english!("Manage profiles…")),
    (|| Box::new(ManageExtensions), english!("Extensions…")),
    (|| Box::new(FormatDrive), english!("Format the drive…")),
    (|| Box::new(CleanUpDrive), english!("Clean up the drive")),
    // Show/ToggleDotFilesSettingAction.cs, ToggleShowFileExtensionsAction.cs, Global/SetThemeActions
    (
        || Box::new(ToggleDotFiles),
        english!("Show or hide files that start with a dot"),
    ),
    (|| Box::new(ToggleExtensions), english!("Show or hide file extensions")),
    (|| Box::new(SetLightTheme), english!("Light theme")),
    (|| Box::new(SetDarkTheme), english!("Dark theme")),
    (|| Box::new(SetWindowsTheme), english!("Windows' theme")),
    (|| Box::new(CustomizeToolbar), english!("Customize toolbar…")),
    // Navigation/CloseTabsToTheLeftSelectedAction.cs, CloseTabsToTheRightSelectedAction.cs
    (|| Box::new(CloseTabsLeft), english!("Close the tabs to the left")),
    (|| Box::new(CloseTabsRight), english!("Close the tabs to the right")),
];

/// Files' keys, each with the file of its action.
pub(crate) static FILES: &[Binding] = &[
    // Display/LayoutAction.cs:22, 41, 60, 79, 100, 143
    bind!("ctrl-shift-1", "Workspace", glint::ListView, "Details"),
    bind!("ctrl-shift-2", "Workspace", glint::NamesView, "List"),
    bind!("ctrl-shift-3", "Workspace", glint::CardsView, "Cards"),
    bind!("ctrl-shift-4", "Workspace", glint::GridView, "Grid"),
    bind!("ctrl-shift-5", "Workspace", glint::ColumnsView, "Columns"),
    bind!(
        "ctrl-shift-6",
        "Workspace",
        LayoutAdaptive,
        "The layout that suits what is in the folder"
    ),
    // Files has no tree. Shift+7 types a slash on a German keyboard, and Ctrl+/ shows the sheet of all keys.
    bind!("ctrl-shift-8", "Workspace", glint::TreeView, "Tree"),
    // Nor has it photos. Windows can keep Ctrl+Shift+0 for changing the keyboard's language.
    bind!("ctrl-shift-o", "Workspace", glint::PhotosView, "Photos"),
    // Display/LayoutAction.cs, LayoutIncreaseSizeAction and LayoutDecreaseSizeAction. In every layout, not only the grid.
    bind!("ctrl-+", "Workspace", glint::GridLarger, "Larger items"),
    bind!("ctrl-=", "Workspace", glint::GridLarger, "Larger items"),
    bind!("ctrl-shift-=", "Workspace", glint::GridLarger, "Larger items"),
    bind!("ctrl--", "Workspace", glint::GridSmaller, "Smaller items"),
    bind!("ctrl-shift--", "Workspace", glint::GridSmaller, "Smaller items"),
    bind!("ctrl-0", "Workspace", glint::GridReset, "Items in the usual size"),
    // Show/ToggleSidebarAction.cs:39, ToggleToolbarAction.cs:21, ToggleInfoPaneAction.cs:24, ToggleDualPaneAction.cs:22
    bind!("ctrl-b", "Workspace", ToggleSidebar, "Show or hide the sidebar"),
    bind!("ctrl-shift-b", "Workspace", ToggleToolbar, "Show or hide the toolbar"),
    bind!("ctrl-alt-i", "Workspace", glint::TogglePreview, "Preview pane"),
    bind!("ctrl-shift-s", "Workspace", glint::DualPane, "Two panes"),
    // Navigation/SplitPane/SplitPaneVerticallyAction.cs, SplitPaneHorizontallyAction.cs, CloseActivePaneAction.cs
    bind!(
        "alt-shift-v",
        "Workspace",
        SplitVertically,
        "Split the tab side by side"
    ),
    bind!(
        "alt-shift-h",
        "Workspace",
        SplitHorizontally,
        "Split the tab one over the other"
    ),
    bind!("ctrl-alt-w", "Workspace", ClosePane, "Close the pane"),
    // Navigation/FocusOtherPane.cs:21
    bind!("ctrl-shift-right", "Workspace", glint::OtherPane, "The other pane"),
    // Open/OpenCommandPaletteAction.cs:21
    bind!(
        "ctrl-shift-p",
        "Workspace",
        glint::CommandPalette,
        "Command palette: folders and commands"
    ),
    // FileSystem/DeleteItemAction.cs:28, 31
    bind!(
        "delete",
        "FileList",
        glint::Delete,
        "To the Recycle Bin (Shift: for good)"
    ),
    bind!(
        "ctrl-d",
        "FileList",
        glint::Delete,
        "To the Recycle Bin (Shift: for good)"
    ),
    // Global/RedoAction.cs:26
    bind!("ctrl-y", "FileList", Redo, "Redo"),
    // FileSystem/AddItemAction.cs:30, Open/OpenTerminalAsAdminAction.cs, OpenLogFileAction.cs, OpenLogFileLocationAction.cs,
    // OpenSettingsFileAction.cs
    bind!("ctrl-shift-i", "Workspace", NewItem, "New item…"),
    bind!(
        "ctrl-shift-`",
        "Workspace",
        TerminalAsAdmin,
        "Open in Terminal as administrator"
    ),
    bind!("ctrl-.", "Workspace", OpenLog, "Open the log"),
    bind!("ctrl-shift-.", "Workspace", OpenLogFolder, "Open the log's folder"),
    bind!("ctrl-shift-,", "Workspace", OpenSettingsFile, "Edit the settings file"),
    // Navigation/NavigateBackAction.cs:21, 24
    bind!("alt-left", "Workspace", glint::Back, "Back"),
    bind!("backspace", "FileList", glint::Back, "Back"),
    // FileSystem/PasteItemToSelectionAction.cs:27, CopyItemPathWithQuotesAction.cs:26
    bind!(
        "ctrl-shift-v",
        "FileList",
        PasteIntoSelection,
        "Paste into the folder selected"
    ),
    bind!("ctrl-alt-c", "FileList", CopyPathQuoted, "Copy the path with quotes"),
    // Not one of Files'.
    bind!("ctrl-alt-d", "FileList", DuplicateItems, "Duplicate"),
    // Content/Archives/Decompress/DecompressArchive.cs:29, DecompressArchiveHereSmart.cs:19
    bind!("ctrl-e", "Workspace", ExtractFiles, "Extract files…"),
    bind!("ctrl-shift-e", "Workspace", ExtractSmart, "Extract here (smart)"),
    // Open/OpenClassicPropertiesAction.cs
    bind!("alt-shift-enter", "FileList", WindowsProperties, "Windows' properties"),
    // Navigation/DuplicateSelectedTabAction.cs:21, CloseSelectedTabAction.cs:16, 19, CloseAllTabsAction.cs:16
    bind!("ctrl-shift-k", "Workspace", DuplicateTab, "Duplicate the tab"),
    // Not one of Files'; the key is the one that browsers have for it.
    bind!("ctrl-shift-a", "Workspace", SearchTabs, "Search tabs…"),
    bind!("ctrl-w", "Workspace", glint::CloseTab, "Close the tab"),
    bind!("ctrl-f4", "Workspace", glint::CloseTab, "Close the tab"),
    bind!(
        "ctrl-shift-w",
        "Workspace",
        CloseAllTabs,
        "Close all tabs, and the window"
    ),
    // Navigation/NewWindowAction.cs:19, OpenInNewWindow/BaseOpenInNewWindowAction.cs:25
    bind!(
        "ctrl-n",
        "Workspace",
        glint::NewWindow,
        "New window on the folder shown"
    ),
    bind!(
        "ctrl-alt-enter",
        "FileList",
        glint::NewWindow,
        "New window on the folder shown"
    ),
    // Open/OpenTerminalAction.cs:35
    bind!("ctrl-`", "Workspace", OpenTerminal, "Open the folder in Terminal"),
    // Files' Shelf is Glint's basket, whose Ctrl+Shift+B shows the toolbar here.
    bind!("alt-b", "Workspace", glint::ToggleBasket, "Shelf"),
    bind!("alt-shift-b", "Workspace", glint::AddToBasket, "Add to the Shelf"),
    // Global/ToggleFullScreenAction.cs:23
    bind!("f11", "Workspace", ToggleFullScreen, "Full screen"),
    // Global/ToggleAppThemeAction.cs, OpenHelpAction.cs. Glint's list of keys stays under Ctrl+/.
    // Global/ToggleCompactOverlayAction.cs, EnterCompactOverlayAction.cs, ExitCompactOverlayAction.cs. Files has
    // Ctrl+Alt+Up and Down for the last two, which go to the pane there.
    bind!(
        "f12",
        "Workspace",
        ToggleCompact,
        "Small window in front, or back to the big one"
    ),
    bind!("ctrl-alt-t", "Workspace", SwitchTheme, "Switch between light and dark"),
    bind!("f1", "Workspace", OpenHelp, "Help"),
    // Show/ToggleFilterHeaderAction.cs. The search has Ctrl+F.
    bind!(
        "ctrl-shift-f",
        "Workspace",
        ToggleFilterBar,
        "Show or hide the filter bar"
    ),
];

/// Puts them over Glint's, and names the commands they are for; before `glint_kit::actions::init`, which binds what the
/// table holds.
pub(crate) fn set() {
    crate::commands::offer();
    fg_views::keys::init(FILES);
    glint::leave_out(LEFT_OUT);
    glint::offer(&WITHOUT_KEYS);
}
