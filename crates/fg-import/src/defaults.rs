//! What Files' settings are until someone changes them, as of Files 4.4: `src/Files.App/Services/Settings/` in its
//! source. Only what was changed is in its file.

use Own::{Entries, Flag, Nothing, Number, Text};
use serde_json::Value;

/// A setting's value as Files begins.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Own {
    /// Nothing, or a list or a text that is empty.
    Nothing,
    /// On or off.
    Flag(bool),
    /// A size, a share, or a choice by its number.
    Number(u32),
    /// One of these: it depends on the PC.
    Text(&'static [&'static str]),
    /// A list this long, whose words depend on the language.
    Entries(usize),
}

impl Own {
    pub(crate) fn value(self) -> Value {
        match self {
            Nothing | Entries(_) => Value::Null,
            Flag(on) => on.into(),
            Number(n) => n.into(),
            Text(texts) => texts.first().copied().into(),
        }
    }

    fn is(self, value: &Value) -> bool {
        match self {
            Nothing => match value {
                Value::Null => true,
                Value::String(text) => text.is_empty(),
                Value::Array(list) => list.is_empty(),
                Value::Object(map) => map.is_empty(),
                _ => false,
            },
            Flag(on) => value.as_bool() == Some(on),
            Number(n) => value.as_f64() == Some(f64::from(n)),
            Text(texts) => value.as_str().is_some_and(|text| texts.contains(&text)),
            Entries(count) => value.is_null() || value.as_array().is_some_and(|list| list.len() == count),
        }
    }
}

/// What `key` is until someone changes it.
pub(crate) fn of(key: &str) -> Option<Own> {
    DEFAULTS.iter().find(|(name, _)| *name == key).map(|(_, own)| *own)
}

/// Whether `value` is what `key` is until someone changes it. Never for a setting that isn't known here.
pub(crate) fn is_default(key: &str, value: &Value) -> bool {
    of(key).is_some_and(|own| own.is(value))
}

/// Whether `key` is something Files remembers for itself, or says about the person, not a choice someone made.
pub(crate) fn is_internal(key: &str) -> bool {
    const KEYS: [&str; 7] = [
        "UserId",
        "PathHistoryList",
        "LastKnownToolbarDefaults",
        "MediaVolume",
        "SelectedTab",
        // Set for one start, after an update.
        "RestoreTabsOnStartup",
        // It goes with `IDEPath`.
        "IDEName",
    ];
    KEYS.contains(&key)
        || ["LastSession", "Previous", "HasClicked"].iter().any(|start| key.starts_with(start))
        // The widths of columns GFiles hasn't.
        || ["TabList", "SizePx", "ColumnWidth"].iter().any(|end| key.ends_with(end))
        || (key.starts_with("Show") && ["Prompt", "TeachingTip"].iter().any(|end| key.ends_with(end)))
}

/// Every setting that isn't internal, by the file that has it.
const DEFAULTS: &[(&str, Own)] = &[
    // AppearanceSettingsService.cs
    ("SidebarWidth", Number(255)),
    ("IsSidebarOpen", Flag(true)),
    ("AppThemeMode", Text(&["Default"])),
    ("AppThemeBackgroundColor", Text(&["#00000000"])),
    ("AppThemeAddressBarBackgroundColor", Nothing),
    ("AppThemeToolbarBackgroundColor", Nothing),
    ("AppThemeSidebarBackgroundColor", Nothing),
    ("AppThemeFileAreaBackgroundColor", Nothing),
    ("AppThemeFileAreaSecondaryBackgroundColor", Nothing),
    ("AppThemeInfoPaneBackgroundColor", Nothing),
    // Constants.cs, `StandardFont`: Windows 11's, and Windows 10's.
    ("AppThemeFontFamily", Text(&["Segoe UI Variable", "Segoe UI"])),
    ("AppThemeBackdropMaterial", Number(2)),
    ("AppThemeBackgroundImageSource", Nothing),
    ("AppThemeBackgroundImageFit", Number(3)),
    ("AppThemeBackgroundImageOpacity", Number(1)),
    ("AppThemeBackgroundImageVerticalAlignment", Number(1)),
    ("AppThemeBackgroundImageHorizontalAlignment", Number(1)),
    ("ShowToolbar", Flag(true)),
    ("ShowStatusBar", Flag(true)),
    ("StatusBarItemCountFormat", Number(0)),
    ("ShowTabActions", Flag(true)),
    ("ShowShelfPaneToggleButton", Flag(false)),
    ("StatusCenterVisibility", Number(0)),
    ("CustomToolbarItems", Nothing),
    // FoldersSettingsService.cs
    ("ShowHiddenItems", Flag(false)),
    ("ShowProtectedSystemFiles", Flag(false)),
    ("AreAlternateStreamsVisible", Flag(false)),
    ("ShowDotFiles", Flag(true)),
    ("OpenFilesWithSingleClick", Number(1)),
    ("OpenFoldersWithSingleClick", Number(1)),
    ("OpenFoldersInColumnsViewWithSingleClick", Number(3)),
    ("OpenFoldersInNewTab", Flag(false)),
    ("ScrollToPreviousFolderWhenNavigatingUp", Flag(true)),
    ("CalculateFolderSizes", Flag(false)),
    ("ShowFileExtensions", Flag(true)),
    ("ShowThumbnails", Flag(true)),
    ("DeleteConfirmationPolicy", Number(0)),
    ("SelectFilesOnHover", Flag(false)),
    ("DoubleClickToGoUp", Flag(true)),
    ("ShowFileExtensionWarning", Flag(true)),
    ("ShowCheckboxesWhenSelectingItems", Flag(true)),
    ("SizeUnitFormat", Number(0)),
    // `CreateDefaultFolderAliases`: the desktop, documents, downloads, pictures, music and videos.
    ("FolderAliases", Entries(6)),
    // GeneralSettingsService.cs
    ("OpenSpecificPageOnStartup", Flag(false)),
    ("OpenSpecificPageOnStartupPath", Nothing),
    ("ContinueLastSessionOnStartUp", Flag(true)),
    ("OpenNewTabOnStartup", Flag(false)),
    ("OpenTabInExistingInstance", Flag(true)),
    ("TabsOnStartupList", Nothing),
    ("DateTimeFormat", Number(0)),
    ("AlwaysOpenDualPaneInNewTab", Flag(false)),
    ("AlwaysSwitchToNewlyOpenedTab", Flag(false)),
    ("ReverseTabScrollDirection", Flag(false)),
    ("ShowQuickAccessWidget", Flag(true)),
    ("ShowRecentFilesWidget", Flag(true)),
    ("ShowDrivesWidget", Flag(true)),
    ("ShowNetworkLocationsWidget", Flag(true)),
    ("ShowFileTagsWidget", Flag(false)),
    ("FoldersWidgetExpanded", Flag(true)),
    ("RecentFilesWidgetExpanded", Flag(true)),
    ("DrivesWidgetExpanded", Flag(true)),
    ("NetworkLocationsWidgetExpanded", Flag(false)),
    ("FileTagsWidgetExpanded", Flag(true)),
    ("ShowPinnedSection", Flag(true)),
    ("ShowLibrarySection", Flag(false)),
    ("ShowDrivesSection", Flag(true)),
    ("ShowCloudDrivesSection", Flag(true)),
    ("ShowNetworkSection", Flag(true)),
    ("ShowWslSection", Flag(true)),
    ("ShowFileTagsSection", Flag(true)),
    ("IsPinnedSectionExpanded", Flag(true)),
    ("IsLibrarySectionExpanded", Flag(false)),
    ("IsDriveSectionExpanded", Flag(true)),
    ("IsCloudDriveSectionExpanded", Flag(true)),
    ("IsNetworkSectionExpanded", Flag(false)),
    ("IsWslSectionExpanded", Flag(false)),
    ("IsFileTagsSectionExpanded", Flag(false)),
    ("ShowPinToSideBar", Flag(true)),
    ("ShowPinToStart", Flag(true)),
    ("ShowEditTagsMenu", Flag(true)),
    ("ShowCompressionOptions", Flag(true)),
    ("ShowFlattenOptions", Flag(false)),
    ("ShowSendToMenu", Flag(true)),
    ("ShowOpenInNewTab", Flag(true)),
    ("ShowOpenInNewWindow", Flag(true)),
    ("ShowOpenInNewPane", Flag(true)),
    ("ShowOpenTerminal", Flag(true)),
    ("ShowCopyPath", Flag(true)),
    ("ShowCreateFolderWithSelection", Flag(true)),
    ("ShowCreateAlternateDataStream", Flag(false)),
    ("ShowCreateShortcut", Flag(true)),
    // BackgroundSettings.cs, as it is in a release
    ("CloseToBackground", Flag(true)),
    ("ShowSystemTrayIcon", Flag(true)),
    ("EnableNaturalLanguageSearch", Flag(true)),
    ("ConflictsResolveOption", Number(0)),
    ("ArchiveFormatsOption", Number(0)),
    ("ArchiveCompressionLevelsOption", Number(2)),
    ("ArchiveSplittingSizesOption", Number(0)),
    ("ArchiveDictionarySizesOption", Number(0)),
    ("ArchiveWordSizesOption", Number(0)),
    ("ShowHashesDictionary", Nothing),
    ("ShellPaneArrangementOption", Number(2)),
    ("ShowShelfPane", Flag(false)),
    ("ShowFilterHeader", Flag(false)),
    ("EnableThumbnailCache", Flag(true)),
    ("EnableSmoothScrolling", Flag(true)),
    ("ThumbnailCacheSizeLimit", Number(512)),
    // InfoPaneSettingsService.cs
    ("IsInfoPaneEnabled", Flag(false)),
    // LayoutSettingsService.cs
    ("SyncFolderPreferencesAcrossDirectories", Flag(false)),
    ("DefaultLayoutMode", Number(5)),
    ("DefaultSortOption", Number(0)),
    ("DefaultSortColumnId", Nothing),
    ("DefaultDirectorySortDirection", Number(0)),
    ("DefaultSortDirectoriesAlongsideFiles", Flag(false)),
    ("DefaultSortFilesFirst", Flag(false)),
    ("DefaultGroupOption", Number(0)),
    ("DefaultGroupColumnId", Nothing),
    ("DefaultDirectoryGroupDirection", Number(0)),
    ("DefaultGroupByDateUnit", Number(0)),
    ("ColumnOrder", Nothing),
    ("DefaultPropertyColumns", Nothing),
    ("DateModifiedColumnWidth", Number(200)),
    ("DateCreatedColumnWidth", Number(200)),
    ("TypeColumnWidth", Number(140)),
    ("SizeColumnWidth", Number(100)),
    ("TagColumnWidth", Number(140)),
    ("ShowDateColumn", Flag(true)),
    ("ShowDateCreatedColumn", Flag(false)),
    ("ShowTypeColumn", Flag(true)),
    ("ShowSizeColumn", Flag(true)),
    ("ShowGitStatusColumn", Flag(false)),
    ("ShowGitLastCommitDateColumn", Flag(false)),
    ("ShowGitLastCommitMessageColumn", Flag(false)),
    ("ShowGitCommitAuthorColumn", Flag(false)),
    ("ShowGitLastCommitShaColumn", Flag(false)),
    ("ShowFileTagColumn", Flag(true)),
    ("ShowDateDeletedColumn", Flag(true)),
    ("ShowPathColumn", Flag(true)),
    ("ShowOriginalPathColumn", Flag(true)),
    ("ShowSyncStatusColumn", Flag(true)),
    ("AutoSizeColumnsInDetailsLayout", Flag(false)),
    ("DetailsViewSize", Number(2)),
    ("ListViewSize", Number(2)),
    ("CardsViewSize", Number(1)),
    ("GridViewSize", Number(8)),
    ("ColumnsViewSize", Number(2)),
    // AppSettingsService.cs
    ("ShowBackgroundRunningNotification", Flag(true)),
    // DevToolsSettingsService.cs: Visual Studio Code's, if it is there.
    ("OpenInIDEOption", Number(0)),
    ("IDEPath", Text(&["", "code"])),
    // ActionsSettingsService.cs
    ("ActionsV2", Nothing),
];
