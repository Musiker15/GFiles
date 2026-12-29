use super::ALL;
use crate::colors::{Area, Colored, Coloring, Colors, Material, Theme as OwnTheme};
use crate::settings::{Change, Choices, Group, Mapped, Set, WindowLook, map};
use glint_model::columns::ColumnId;
use glint_model::entries::{Folders, Sort, SortKey, Then};
use glint_model::grid::TileSize;
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::habits::{Dates, FirstLayout, SWITCHES, Sizes};
use glint_model::store::{Backdrop, Settings, Theme};
use glint_model::wallpaper::Placing;
use serde_json::{Map, Value, json};
use std::path::Path;

/// Files' settings with what `changed` says, the rest as Files begins.
fn files(changed: &Value) -> Map<String, Value> {
    changed.as_object().unwrap().clone()
}

/// GFiles set as Files begins, so that only what a test changes makes a difference.
fn like_files() -> (Settings, WindowLook) {
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    for change in map(&Map::new(), &settings, &look, ALL).changes {
        change.apply(&mut settings, &mut look);
    }
    (settings, look)
}

/// Every part of the home page and section of the sidebar can be switched off in both.
#[test]
fn widgets_and_sections_come_over_from_files() {
    let part = |key, shown| Set::Part { key, shown };
    let section = |key, shown| Set::ShownSection { key, shown };
    let rows = [
        ("ShowQuickAccessWidget", false, part("quick-access", false)),
        ("ShowDrivesWidget", false, part("drives", false)),
        ("ShowNetworkLocationsWidget", false, part("network", false)),
        ("ShowFileTagsWidget", true, part("tags", true)),
        ("ShowRecentFilesWidget", false, part("recent", false)),
        ("ShowPinnedSection", false, section("pinned", false)),
        ("ShowLibrarySection", true, section("library", true)),
        ("ShowDrivesSection", false, section("drives", false)),
        ("ShowCloudDrivesSection", false, section("cloud", false)),
        ("ShowNetworkSection", false, section("network", false)),
        ("ShowWslSection", false, section("wsl", false)),
        ("ShowFileTagsSection", false, section("tags", false)),
        ("ShowStatusBar", false, Set::StatusBar(false)),
    ];
    for (key, value, set) in rows {
        let got = mapped(&json!({ key: value }));
        let sets: Vec<_> = got.changes.into_iter().map(|change| change.set).collect();
        assert_eq!((sets, got.without), (vec![set], vec![]), "{key}");
    }
}

#[test]
fn the_pages_of_a_start_come_over_where_files_opens_them() {
    let pages = json!(["Home", "C:\\x", "Settings", "Shell:RecycleBinFolder", "ReleaseNotes"]);
    let list = Set::StartPages(vec![String::new(), "C:\\x".into(), "Shell:RecycleBinFolder".into()]);
    let got = mapped(&json!({"OpenSpecificPageOnStartup": true, "TabsOnStartupList": pages.clone()}));
    assert_eq!(
        got.changes,
        [Change {
            group: Group::Start,
            set: list
        }]
    );
    assert_eq!(got.without, []);
    // Files keeps the list, but opens something else.
    assert_eq!(mapped(&json!({ "TabsOnStartupList": pages })), Mapped::default());
    assert_eq!(mapped(&json!({ "OpenNewTabOnStartup": true })), Mapped::default());
}

#[test]
fn the_import_can_be_taken_back() {
    let files = files(&json!({
        "ShowDrivesWidget": false, "ShowLibrarySection": true, "ShowWslSection": false, "ShowStatusBar": false,
        "OpenSpecificPageOnStartup": true, "TabsOnStartupList": ["C:\\x"],
    }));
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    look.choices.hidden_parts.insert("recent".into());
    look.choices.start_pages = vec!["D:\\".into()];
    let before = (settings.clone(), look.clone());
    let taken: Vec<_> = map(&files, &settings, &look, ALL)
        .changes
        .into_iter()
        .map(|change| (change.set.now(&settings, &look), change))
        .collect();
    for (_, change) in &taken {
        change.apply(&mut settings, &mut look);
    }
    let expected = Choices {
        hidden_parts: ["drives".to_string(), "tags".to_string()].into(),
        hidden_sections: ["wsl".to_string()].into(),
        toolbar: true,
        status_bar: false,
        start_pages: vec!["C:\\x".into()],
        ..Choices::default()
    };
    assert_eq!(look.choices, expected);
    // Shown again since: that stays.
    look.choices.hidden_sections.remove("wsl");
    for (was, change) in &taken {
        change.take_back(was.as_ref(), &mut settings, &mut look);
    }
    assert_eq!((settings, look), before);
}

/// What `changed` in Files changes in a GFiles that is set as Files begins.
fn mapped(changed: &Value) -> Mapped {
    let (settings, look) = like_files();
    map(&files(changed), &settings, &look, ALL)
}

fn sort(key: SortKey, desc: bool) -> Set {
    Set::Sort(Sort { key, desc }, Then::default())
}

#[test]
#[expect(clippy::too_many_lines, reason = "a row for each setting")]
fn each_setting_goes_where_the_table_says() {
    use Group::{Files, Layout, Look, Sidebar, Start};
    let fold = |word, open| Set::Section { word, open };
    let columns = |ids: &[ColumnId]| Set::Columns(ids.to_vec());
    let created = Set::GroupBy(GroupBy::Column(ColumnId::Created));
    let rows = vec![
        ("AppThemeMode", json!("Dark"), Look, Set::Theme(Theme::Dark)),
        ("AppThemeMode", json!("Light"), Look, Set::Theme(Theme::Light)),
        (
            "AppThemeBackdropMaterial",
            json!(3),
            Look,
            Set::Material(Material::Acrylic),
        ),
        (
            "AppThemeBackdropMaterial",
            json!(0),
            Look,
            Set::Backdrop(Backdrop::Solid),
        ),
        (
            "AppThemeFontFamily",
            json!("Verdana"),
            Look,
            Set::Font("Verdana".into()),
        ),
        ("ShowToolbar", json!(false), Look, Set::Toolbar(false)),
        ("ShowFilterHeader", json!(true), Look, Set::FilterBar(true)),
        ("ShowTabActions", json!(false), Look, Set::TabActions(false)),
        ("ShowShelfPane", json!(true), Look, Set::Shelf(true)),
        ("ShowShelfPaneToggleButton", json!(true), Look, Set::ShelfButton(true)),
        ("StatusCenterVisibility", json!(1), Look, Set::StatusCenter(false)),
        ("AlwaysOpenDualPaneInNewTab", json!(true), Start, Set::TwoPanes(true)),
        ("ShellPaneArrangementOption", json!(1), Start, Set::PanesOver(true)),
        (
            "ActionsV2",
            json!([{ "CommandCode": "CutItem", "CommandParameter": null, "KeyBinding": "Ctrl+F8" }]),
            Look,
            Set::Keys([("CutItem".to_string(), vec!["ctrl-f8".to_string()])].into()),
        ),
        (
            "CustomToolbarItems",
            json!({ "AlwaysVisible": [{ "CommandCode": "CutItem", "CommandGroup": null, "ShowIcon": true, "ShowLabel": false }] }),
            Look,
            Set::ToolbarItems(Some(
                [(
                    "AlwaysVisible".to_string(),
                    vec![crate::ToolItem::new(crate::Stands::Command("CutItem".into()))],
                )]
                .into(),
            )),
        ),
        ("DetailsViewSize", json!(4), Look, Set::RowSize(4)),
        ("IsInfoPaneEnabled", json!(true), Look, Set::InfoPane(true)),
        ("ShowHiddenItems", json!(true), Files, Set::Hidden(true)),
        ("DeleteConfirmationPolicy", json!(1), Files, Set::ConfirmDelete(false)),
        ("ShowThumbnails", json!(false), Files, Set::Thumbnails(false)),
        ("DefaultSortOption", json!(1), Layout, sort(SortKey::Modified, false)),
        ("DefaultSortOption", json!(3), Layout, sort(SortKey::Size, false)),
        ("DefaultSortOption", json!(4), Layout, sort(SortKey::Type, false)),
        ("DefaultSortOption", json!(6), Layout, sort(SortKey::Label, false)),
        (
            "DefaultDirectorySortDirection",
            json!(1),
            Layout,
            sort(SortKey::Name, true),
        ),
        (
            "DefaultSortDirectoriesAlongsideFiles",
            json!(true),
            Layout,
            Set::Place(Folders::Mixed),
        ),
        ("DefaultSortFilesFirst", json!(true), Layout, Set::Place(Folders::Last)),
        ("DefaultSortOption", json!(2), Layout, sort(SortKey::Created, false)),
        ("DefaultSortOption", json!(9), Layout, sort(SortKey::Path, false)),
        ("DefaultGroupOption", json!(1), Layout, Set::GroupBy(GroupBy::Name)),
        ("DefaultGroupOption", json!(3), Layout, created),
        (
            "DefaultGroupByDateUnit",
            json!(2),
            Layout,
            Set::GroupUnit(DateUnit::Day),
        ),
        (
            "DefaultDirectoryGroupDirection",
            json!(1),
            Layout,
            Set::GroupDescending(Some(true)),
        ),
        (
            "AutoSizeColumnsInDetailsLayout",
            json!(true),
            Layout,
            Set::FitColumns(true),
        ),
        (
            "ShowDateCreatedColumn",
            json!(true),
            Layout,
            columns(&[
                ColumnId::Label,
                ColumnId::Modified,
                ColumnId::Created,
                ColumnId::Type,
                ColumnId::Size,
            ]),
        ),
        (
            "DateCreatedColumnWidth",
            json!(130),
            Layout,
            Set::Width(ColumnId::Created, 130.),
        ),
        ("DefaultGroupOption", json!(2), Layout, Set::GroupBy(GroupBy::Date)),
        ("DefaultGroupOption", json!(4), Layout, Set::GroupBy(GroupBy::Size)),
        ("DefaultGroupOption", json!(5), Layout, Set::GroupBy(GroupBy::Type)),
        ("DefaultGroupOption", json!(7), Layout, Set::GroupBy(GroupBy::Label)),
        (
            "SyncFolderPreferencesAcrossDirectories",
            json!(true),
            Layout,
            Set::PerFolder(false),
        ),
        (
            "ShowTypeColumn",
            json!(false),
            Layout,
            columns(&[ColumnId::Label, ColumnId::Modified, ColumnId::Size]),
        ),
        (
            "DateModifiedColumnWidth",
            json!(180.5),
            Layout,
            Set::Width(ColumnId::Modified, 180.5),
        ),
        ("TypeColumnWidth", json!(90), Layout, Set::Width(ColumnId::Type, 90.)),
        ("SizeColumnWidth", json!(120), Layout, Set::Width(ColumnId::Size, 120.)),
        ("TagColumnWidth", json!(210), Layout, Set::Width(ColumnId::Label, 210.)),
        // `FolderLayoutModes.cs`
        (
            "DefaultLayoutMode",
            json!(0),
            Layout,
            Set::FirstLayout(FirstLayout::Details),
        ),
        (
            "DefaultLayoutMode",
            json!(1),
            Layout,
            Set::FirstLayout(FirstLayout::Names),
        ),
        (
            "DefaultLayoutMode",
            json!(2),
            Layout,
            Set::FirstLayout(FirstLayout::Cards),
        ),
        (
            "DefaultLayoutMode",
            json!(3),
            Layout,
            Set::FirstLayout(FirstLayout::Columns),
        ),
        (
            "DefaultLayoutMode",
            json!(4),
            Layout,
            Set::FirstLayout(FirstLayout::Grid),
        ),
        // `ListViewSizeKind.cs`: compact to extra large. `CardsViewSizeKind.cs` begins with small.
        ("ListViewSize", json!(1), Layout, Set::NamesSize(1)),
        ("ListViewSize", json!(5), Layout, Set::NamesSize(5)),
        ("CardsViewSize", json!(2), Layout, Set::CardsSize(2)),
        ("CardsViewSize", json!(4), Layout, Set::CardsSize(4)),
        ("GridViewSize", json!(1), Layout, Set::TileSize(TileSize::Medium)),
        ("GridViewSize", json!(12), Layout, Set::TileSize(TileSize::Huge)),
        ("SidebarWidth", json!(300), Sidebar, Set::SidebarWidth(300.)),
        ("SidebarWidth", json!(9000), Sidebar, Set::SidebarWidth(500.)),
        ("IsSidebarOpen", json!(false), Sidebar, Set::SidebarOpen(false)),
        (
            "IsPinnedSectionExpanded",
            json!(false),
            Sidebar,
            fold("files:pinned", false),
        ),
        (
            "IsDriveSectionExpanded",
            json!(false),
            Sidebar,
            fold("files:drives", false),
        ),
        (
            "IsCloudDriveSectionExpanded",
            json!(false),
            Sidebar,
            fold("files:cloud", false),
        ),
        (
            "IsNetworkSectionExpanded",
            json!(true),
            Sidebar,
            fold("files:network", true),
        ),
        (
            "IsLibrarySectionExpanded",
            json!(true),
            Sidebar,
            fold("files:library", true),
        ),
        ("IsWslSectionExpanded", json!(true), Sidebar, fold("files:wsl", true)),
        (
            "IsFileTagsSectionExpanded",
            json!(true),
            Sidebar,
            fold("files:tags", true),
        ),
        (
            "FoldersWidgetExpanded",
            json!(false),
            Sidebar,
            fold("files:home-quick-access", false),
        ),
        (
            "DrivesWidgetExpanded",
            json!(false),
            Sidebar,
            fold("files:home-drives", false),
        ),
        (
            "NetworkLocationsWidgetExpanded",
            json!(true),
            Sidebar,
            fold("files:home-network", true),
        ),
        (
            "FileTagsWidgetExpanded",
            json!(false),
            Sidebar,
            fold("files:home-tags", false),
        ),
        (
            "RecentFilesWidgetExpanded",
            json!(false),
            Sidebar,
            fold("files:home-recent", false),
        ),
        (
            "ContinueLastSessionOnStartUp",
            json!(false),
            Start,
            Set::RestoreTabs(false),
        ),
        ("CloseToBackground", json!(false), Start, Set::KeepInTray(false)),
        ("ShowSystemTrayIcon", json!(false), Start, Set::TrayIcon(false)),
    ];
    for (key, value, group, set) in rows {
        let got = mapped(&json!({ key: value }));
        assert_eq!(got.changes, [Change { group, set }], "{key}: {value}");
        assert_eq!(got.without, [], "{key}: {value}");
    }
}

#[test]
fn what_files_did_not_save_is_its_default() {
    // GFiles as someone set it, and a Files that saved nothing.
    let settings = Settings {
        show_hidden: true,
        ..like_files().0
    };
    let got = map(&Map::new(), &settings, &like_files().1, ALL);
    assert_eq!(
        got.changes,
        [Change {
            group: Group::Files,
            set: Set::Hidden(false)
        }]
    );
}

#[test]
fn nothing_changes_where_both_agree() {
    assert_eq!(mapped(&json!({})), Mapped::default());
    assert_eq!(
        mapped(
            &json!({ "AppThemeMode": "Default", "ShowHiddenItems": false, "GridViewSize": 8, "SidebarWidth": 255.0 })
        ),
        Mapped::default()
    );
}

#[test]
fn sizes_nobody_changed_say_nothing() {
    let same = json!({ "DefaultLayoutMode": 5, "ListViewSize": 2, "CardsViewSize": 1, "DetailsViewSize": 2 });
    assert_eq!(mapped(&same), Mapped::default());
    let no_step = json!({ "DefaultLayoutMode": 9, "ListViewSize": 6, "CardsViewSize": 5 });
    assert_eq!(mapped(&no_step), Mapped::default());
}

#[test]
fn the_size_in_columns_stays_behind() {
    let got = mapped(&json!({ "ColumnsViewSize": 4 }));
    assert_eq!(got.changes, []);
    let keys: Vec<&str> = got.without.iter().map(|one| one.key.as_str()).collect();
    assert_eq!(keys, ["ColumnsViewSize"]);
}

#[test]
fn an_import_can_be_taken_back_with_its_sizes() {
    let files = files(&json!({ "DefaultLayoutMode": 4, "ListViewSize": 5, "CardsViewSize": 3 }));
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    let taken: Vec<_> = map(&files, &settings, &look, ALL)
        .changes
        .into_iter()
        .map(|change| (change.set.now(&settings, &look), change))
        .collect();
    for (_, change) in &taken {
        change.apply(&mut settings, &mut look);
    }
    assert_eq!((look.names_size, look.cards_size), (5, 3));
    assert_eq!(look.choices.habits.first_layout, FirstLayout::Grid);
    for (was, change) in &taken {
        change.take_back(was.as_ref(), &mut settings, &mut look);
    }
    assert_eq!((settings, look), (Settings::default(), WindowLook::default()));
}

#[test]
fn a_value_of_the_wrong_kind_leaves_out_only_itself() {
    let got = mapped(&json!({
        "ShowThumbnails": "no",
        "DetailsViewSize": 77,
        "DeleteConfirmationPolicy": -1,
        "GridViewSize": 3.5,
        "SidebarWidth": null,
        "AppThemeMode": { "a": 1 },
        "ColumnOrder": 5,
        "ShowHiddenItems": true,
    }));
    assert_eq!(
        got.changes,
        [Change {
            group: Group::Files,
            set: Set::Hidden(true)
        }]
    );
}

#[test]
fn columns_come_in_the_order_files_has_them() {
    let order = json!([
        "System.ItemNameDisplay",
        "System.Size",
        "System.DateModified",
        "Files.Tags",
        "System.Other"
    ]);
    let got = mapped(&json!({ "ColumnOrder": order, "ShowDateColumn": false }));
    // One the order doesn't name goes to its usual place, as in Files.
    let expected = vec![ColumnId::Size, ColumnId::Type, ColumnId::Label];
    assert_eq!(
        got.changes,
        [Change {
            group: Group::Layout,
            set: Set::Columns(expected)
        }]
    );

    // What only GFiles has stays, after them.
    let (mut settings, look) = like_files();
    settings.list_columns = vec![ColumnId::Comment, ColumnId::Size];
    let got = map(&Map::new(), &settings, &look, ALL);
    let expected = vec![
        ColumnId::Label,
        ColumnId::Modified,
        ColumnId::Type,
        ColumnId::Size,
        ColumnId::Comment,
    ];
    assert_eq!(
        got.changes,
        [Change {
            group: Group::Layout,
            set: Set::Columns(expected)
        }]
    );
}

fn missing(mapped: &Mapped) -> Vec<&str> {
    mapped.without.iter().map(|without| without.key.as_str()).collect()
}

#[test]
fn only_what_differs_from_the_default_is_named_as_missing() {
    let got = mapped(&json!({
        "ShowDotFiles": true,
        "ShowPathColumn": false,
        "ThumbnailCacheSizeLimit": 512,
        "CustomToolbarItems": null,
        "TabsOnStartupList": [],
        "NameColumnWidth": 400,
        "FromALaterFiles": 1,
        // These have a counterpart for other values.
        "DefaultSortOption": 7,
        "DefaultGroupOption": 9,
        "DeleteConfirmationPolicy": 2,
        "DefaultSortFilesFirst": true,
    }));
    assert_eq!(
        missing(&got),
        [
            "DefaultGroupOption",
            "DefaultSortOption",
            "DeleteConfirmationPolicy",
            "FromALaterFiles",
            "ShowPathColumn",
        ]
    );
    assert_eq!(
        got.changes,
        [
            Change {
                group: Group::Files,
                set: Set::ConfirmDelete(false)
            },
            Change {
                group: Group::Layout,
                set: Set::Place(Folders::Last)
            },
        ]
    );
    let alias = |name: &str| json!({ "Name": name, "Path": "C:\\x" });
    // Names that would hide each other or can't be typed, and what is no alias at all, stay behind.
    let all = json!([alias("a"), alias("A"), alias("b/c"), 7, { "Name": "x" }, alias(" mine ")]);
    let mapped = mapped(&json!({ "FolderAliases": all }));
    assert_eq!(missing(&mapped), [""; 0]);
    let Set::Aliases(Some(aliases)) = &mapped.changes[0].set else {
        panic!("{:?}", mapped.changes);
    };
    let names: Vec<&str> = aliases.iter().map(|alias| alias.name.as_str()).collect();
    assert_eq!(names, ["a", "mine"]);
}

#[test]
fn private_keys_are_never_named() {
    let got = mapped(&json!({
        "UserId": "x", "LastSessionTabList": ["C:\\a"], "LastCrashedTabList": ["C:\\a"], "PathHistoryList": ["C:\\a"],
        "LastSessionSelectedTabIndex": 3, "PreviousSearchQueriesList": ["b"], "PreviousArchiveExtractionLocations": ["c"],
        "LastKnownToolbarDefaults": { "a": ["b"] }, "HasClickedReviewPrompt": true, "ShowRunningAsAdminPrompt": false,
        "ShowStatusCenterTeachingTip": false, "MediaVolume": 0.5, "HorizontalSizePx": 400, "SelectedTab": 1,
        "RestoreTabsOnStartup": true, "GitStatusColumnWidth": 10,
    }));
    assert_eq!(got, Mapped::default());
}

#[test]
fn every_change_does_what_it_says() {
    let changed = json!({
        "AppThemeMode": "Dark", "AppThemeBackdropMaterial": 0, "AppThemeFontFamily": "Verdana", "ShowToolbar": false,
        "DetailsViewSize": 5, "IsInfoPaneEnabled": true, "ShowHiddenItems": true, "DeleteConfirmationPolicy": 1,
        "ShowThumbnails": false, "DefaultSortOption": 3, "DefaultDirectorySortDirection": 1,
        "DefaultSortDirectoriesAlongsideFiles": true, "DefaultGroupOption": 5,
        "SyncFolderPreferencesAcrossDirectories": true, "ShowSizeColumn": false, "DateModifiedColumnWidth": 150,
        "TypeColumnWidth": 151, "SizeColumnWidth": 152, "TagColumnWidth": 153, "GridViewSize": 1, "SidebarWidth": 200,
        "IsSidebarOpen": false, "IsPinnedSectionExpanded": false, "IsWslSectionExpanded": true,
        "FileTagsWidgetExpanded": false, "RecentFilesWidgetExpanded": false, "ContinueLastSessionOnStartUp": false,
        "CloseToBackground": false, "ShowSystemTrayIcon": false, "ShowStatusBar": false, "ShowDrivesWidget": false,
        "ShowLibrarySection": true, "OpenSpecificPageOnStartup": true, "TabsOnStartupList": ["Home", "C:\\x"],
        "DefaultLayoutMode": 2, "ListViewSize": 4, "CardsViewSize": 3,
    });
    let layout = json!({
        "DefaultGroupByDateUnit": 1, "DefaultDirectoryGroupDirection": 1, "AutoSizeColumnsInDetailsLayout": true,
        "ShowDateCreatedColumn": true, "DateCreatedColumnWidth": 155,
        "DefaultPropertyColumns": ["System.Title|166", "System.Author"],
    });
    let mut files = files(&changed);
    files.extend(self::files(&layout));
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    for change in map(&files, &settings, &look, ALL).changes {
        change.apply(&mut settings, &mut look);
    }
    assert_ne!((&settings, &look), (&Settings::default(), &WindowLook::default()));
    assert_eq!(map(&files, &settings, &look, ALL), Mapped::default());
}

#[test]
fn taking_back_puts_back_only_what_nobody_changed_since() {
    let files = files(&json!({"ShowHiddenItems": true, "AppThemeMode": "Dark", "SizeColumnWidth": 222}));
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    let taken: Vec<_> = map(&files, &settings, &look, ALL)
        .changes
        .into_iter()
        .map(|change| (change.set.now(&settings, &look), change))
        .collect();
    let before = settings.clone();
    for (_, change) in &taken {
        change.apply(&mut settings, &mut look);
    }
    assert_eq!(settings.columns.size, Some(222.));
    settings.theme = Theme::Light;
    for (was, change) in &taken {
        change.take_back(was.as_ref(), &mut settings, &mut look);
    }
    let theme = Theme::Light;
    assert_eq!(settings, Settings { theme, ..before });
    assert_eq!(look, WindowLook::default());
}

/// Files' switches that are GFiles' too, with what Files begins with.
const HABITS: [(&str, &str, bool); 10] = [
    ("ShowDotFiles", "dot_files", true),
    ("ShowProtectedSystemFiles", "system_files", false),
    ("ShowFileExtensions", "extensions", true),
    ("ShowFileExtensionWarning", "warn_extension", true),
    ("ShowCheckboxesWhenSelectingItems", "check_boxes", true),
    ("SelectFilesOnHover", "hover_selects", false),
    ("DoubleClickToGoUp", "blank_goes_up", true),
    ("OpenFoldersInNewTab", "folders_in_new_tab", false),
    ("ScrollToPreviousFolderWhenNavigatingUp", "select_left_folder", true),
    ("AlwaysSwitchToNewlyOpenedTab", "follow_new_tab", false),
];

const MENU: [(&str, &str); 9] = [
    ("ShowOpenInNewTab", "new-tab"),
    ("ShowOpenInNewWindow", "new-window"),
    ("ShowOpenInNewPane", "other-pane"),
    ("ShowCopyPath", "copy-path"),
    ("ShowPinToSideBar", "pin"),
    ("ShowCompressionOptions", "compress"),
    ("ShowSendToMenu", "copy-to"),
    ("ShowOpenTerminal", "terminal"),
    ("ShowEditTagsMenu", "marks"),
];

/// The one thing that `changed` in Files changes in GFiles, and nothing is left behind.
fn only(changed: &Value) -> Set {
    let mut got = mapped(changed);
    assert_eq!(got.without, [], "{changed}");
    assert_eq!(got.changes.len(), 1, "{changed}: {:?}", got.changes);
    got.changes.remove(0).set
}

#[test]
fn habits_come_over_from_files() {
    for (name, key, own) in HABITS {
        assert_eq!(only(&json!({ name: !own })), Set::Habit { key, on: !own }, "{name}");
        assert_eq!(mapped(&json!({ name: own })), Mapped::default(), "{name}");
    }
    for (name, key) in [
        ("OpenFilesWithSingleClick", "click_opens_files"),
        ("OpenFoldersWithSingleClick", "click_opens_folders"),
    ] {
        for always in [2, 3] {
            assert_eq!(only(&json!({ name: always })), Set::Habit { key, on: true }, "{name}");
        }
    }
    assert_eq!(only(&json!({ "StatusBarItemCountFormat": 1 })), Set::CountParts(true));
    // Each is a switch there is.
    let known = |key: &str| SWITCHES.iter().any(|(own, _)| *own == key);
    assert!(HABITS.iter().all(|(_, key, _)| known(key)));
}

#[test]
fn single_click_for_touch_alone_stays_off() {
    let (settings, mut look) = like_files();
    for mode in [0, 1] {
        let files = files(&json!({ "OpenFilesWithSingleClick": mode, "OpenFoldersWithSingleClick": mode }));
        assert_eq!(map(&files, &settings, &look, ALL), Mapped::default());
        // One click opened things here, and in Files it doesn't with a mouse.
        look.choices.habits.click_opens_files = true;
        let off = Set::Habit {
            key: "click_opens_files",
            on: false,
        };
        let got = map(&files, &settings, &look, ALL);
        assert_eq!(got.changes.iter().map(|change| &change.set).collect::<Vec<_>>(), [&off]);
        look.choices.habits.click_opens_files = false;
    }
}

#[test]
fn formats_come_over_only_when_they_were_chosen() {
    assert_eq!(mapped(&json!({})), Mapped::default());
    assert_eq!(
        mapped(&json!({ "DateTimeFormat": null, "SizeUnitFormat": null })),
        Mapped::default()
    );
    for (number, dates) in [(0, Dates::Relative), (1, Dates::System), (2, Dates::Universal)] {
        assert_eq!(only(&json!({ "DateTimeFormat": number })), Set::Dates(dates));
    }
    for (number, sizes) in [(0, Sizes::Binary), (1, Sizes::Decimal)] {
        assert_eq!(only(&json!({ "SizeUnitFormat": number })), Set::Sizes(sizes));
    }
    assert_eq!(
        mapped(&json!({ "DateTimeFormat": 9, "SizeUnitFormat": "big" })),
        Mapped::default()
    );
}

#[test]
fn menu_entries_come_over() {
    for (name, key) in MENU {
        assert_eq!(only(&json!({ name: false })), Set::MenuEntry { key, shown: false });
        assert_eq!(mapped(&json!({ name: true })), Mapped::default());
    }
}

/// Everything of these set otherwise than Files begins.
fn all_of_these() -> Value {
    let mut all = json!({
        "OpenFilesWithSingleClick": 3, "OpenFoldersWithSingleClick": 2, "DateTimeFormat": 2, "SizeUnitFormat": 1,
        "StatusBarItemCountFormat": 1,
    });
    for (name, _, own) in HABITS {
        all[name] = json!(!own);
    }
    for (name, _) in MENU {
        all[name] = json!(false);
    }
    all
}

#[test]
fn what_came_over_can_be_taken_back() {
    let (mut settings, mut look) = like_files();
    // A word of a later version stays through all of it.
    look.choices.menu_left_out.insert("later".into());
    let before = (settings.clone(), look.clone());
    let files = files(&all_of_these());
    let taken: Vec<_> = map(&files, &settings, &look, ALL)
        .changes
        .into_iter()
        .map(|change| (change.set.now(&settings, &look), change))
        .collect();
    assert_eq!(taken.len(), HABITS.len() + MENU.len() + 5);
    for (_, change) in &taken {
        change.apply(&mut settings, &mut look);
    }
    assert_eq!(map(&files, &settings, &look, ALL), Mapped::default(), "it is all there");
    // The word above, and the two that are hidden to begin with.
    assert_eq!(look.choices.menu_left_out.len(), MENU.len() + 3);
    // Chosen since.
    look.choices.habits.dates = Dates::System;
    for (was, change) in &taken {
        change.take_back(was.as_ref(), &mut settings, &mut look);
    }
    let mut expected = before;
    expected.1.choices.habits.dates = Dates::System;
    assert_eq!((settings, look), expected);
}

#[test]
fn nothing_of_these_is_listed_as_left_behind() {
    assert_eq!(mapped(&all_of_these()).without, []);
    // These begin as in Files, too, two of them hidden.
    let other = json!({ "ShowPinToStart": false, "ShowFlattenOptions": true, "ShowCreateShortcut": true });
    let got = mapped(&other);
    assert_eq!(got.without, []);
    let sets: Vec<Set> = got.changes.into_iter().map(|change| change.set).collect();
    let entry = |key, shown| Set::MenuEntry { key, shown };
    assert_eq!(sets, [entry("pin-to-start", false), entry("flatten", true)]);
}

#[test]
fn the_columns_of_properties_come_along_with_the_width_someone_gave_them() {
    let [title, author] = ["System.Title", "System.Author"].map(|name| ColumnId::of_windows(name).unwrap());
    let got = mapped(&json!({
        "DefaultPropertyColumns": ["System.Title|166", "System.Author", "Files.Git.Other|5"],
        "ColumnOrder": ["System.Author", "System.ItemNameDisplay"],
        "DefaultSortOption": 10, "DefaultSortColumnId": "System.Title",
        "DefaultGroupOption": 11, "DefaultGroupColumnId": "System.Author",
    }));
    let columns = vec![
        author,
        ColumnId::Label,
        ColumnId::Modified,
        ColumnId::Type,
        ColumnId::Size,
        title,
    ];
    let wanted = [
        sort(title.def().sort, false),
        Set::GroupBy(GroupBy::Column(author)),
        Set::Columns(columns),
        Set::Width(title, 166.),
    ];
    assert_eq!(
        got.changes.into_iter().map(|change| change.set).collect::<Vec<_>>(),
        wanted
    );
    assert_eq!(got.without, []);
}

#[test]
fn the_width_of_any_column_can_be_taken_back() {
    let title = ColumnId::of_windows("System.Title").unwrap();
    let (mut settings, mut look) = like_files();
    let before = settings.clone();
    for column in [ColumnId::Created, title] {
        let change = Change {
            group: Group::Layout,
            set: Set::Width(column, 99.),
        };
        let was = change.set.now(&settings, &look);
        change.apply(&mut settings, &mut look);
        assert_ne!(settings, before);
        change.take_back(was.as_ref(), &mut settings, &mut look);
        assert_eq!(settings, before);
    }
}

#[test]
fn the_code_editor_comes_over_when_gfiles_knows_it() {
    assert_eq!(only(&json!({ "OpenInIDEOption": 1 })), Set::EditorEverywhere(true));
    for (path, id) in [
        ("C:\\Program Files\\Microsoft VS Code\\Code.exe", "vscode"),
        ("\"C:\\Apps\\Zed\\zed.exe\"", "zed"),
        ("cursor", "cursor"),
    ] {
        assert_eq!(
            only(&json!({ "IDEPath": path })),
            Set::Editor(Some(id.into())),
            "{path}"
        );
    }
    for path in ["", "code"] {
        assert_eq!(mapped(&json!({ "IDEPath": path })), Mapped::default());
    }
    assert_eq!(missing(&mapped(&json!({ "IDEPath": "C:\\x\\other.exe" }))), ["IDEPath"]);
}

#[test]
fn files_own_toolbar_changes_nothing() {
    let own = crate::write_toolbar(&crate::first_toolbar());
    assert_eq!(mapped(&json!({ "CustomToolbarItems": own })), Mapped::default());
}

/// What the import makes of these settings of Files', and what is left once it was taken back.
fn colored(files: &Value, before: &Colored) -> (Colored, Colored) {
    let (mut settings, mut look) = like_files();
    look.choices.coloring = before.coloring.clone();
    look.choices.themes = before.themes.clone();
    let now = |look: &WindowLook| Colored {
        coloring: look.choices.coloring.clone(),
        themes: look.choices.themes.clone(),
    };
    let change = map(files.as_object().unwrap(), &settings, &look, ALL)
        .changes
        .into_iter()
        .find(|change| matches!(change.set, Set::Colors(_)))
        .expect("the colors change");
    let was = change.set.now(&settings, &look);
    change.apply(&mut settings, &mut look);
    let after = now(&look);
    change.take_back(was.as_ref(), &mut settings, &mut look);
    (after, now(&look))
}

#[test]
fn colors_come_along_as_a_theme_and_go_again_without_a_trace() {
    let preset = json!({ "AppThemeBackgroundColor": "#3200B7C3" });
    let several = json!({
        "AppThemeBackgroundColor": "#3200B7C3", "AppThemeSidebarBackgroundColor": "#112233",
        "AppThemeToolbarBackgroundColor": "nonsense",
    });
    let mut colors = Colors::default();
    colors.set(Area::Files, Some(0xFF01_0203));
    let own = |name: &str| OwnTheme::of_both(name, colors);
    for before in [
        Colored::default(),
        Colored {
            coloring: Coloring::Preset("blue".into()),
            themes: Vec::new(),
        },
        // The person's own is called like the one that comes, and stays as it is.
        Colored {
            coloring: Coloring::Own("Files".into()),
            themes: vec![own("Files"), own("Night")],
        },
    ] {
        let (after, back) = colored(&preset, &before);
        assert_eq!(after.coloring, Coloring::Preset("seafoam".into()));
        assert_eq!((&after.themes, &back), (&before.themes, &before));

        let (after, back) = colored(&several, &before);
        assert_eq!(back, before);
        assert!(after.themes.starts_with(&before.themes));
        let theme = after.coloring.theme(&after.themes);
        assert_eq!(theme.light, theme.dark, "Files has one set");
        assert_eq!(theme.dark.get(Area::Window), Some(0x3200_B7C3));
        assert_eq!(theme.dark.get(Area::Sidebar), Some(0xFF11_2233));
        assert_eq!(theme.dark.get(Area::Toolbar), None);
    }
}

#[test]
fn the_picture_behind_the_window_comes_along_if_it_is_there() {
    // Any file will do: whether it is a picture is found out when it is drawn.
    let there = std::env::current_exe().unwrap();
    let picture = |source: &Path| {
        json!({
            "AppThemeBackgroundImageSource": source, "AppThemeBackgroundImageFit": 2,
            "AppThemeBackgroundImageOpacity": 0.4, "AppThemeBackgroundImageVerticalAlignment": 0,
        })
    };
    let got = mapped(&picture(&there));
    let [
        Change {
            set: Set::Picture(shown),
            ..
        },
    ] = &got.changes[..]
    else {
        panic!("{:?}", got.changes);
    };
    assert!(shown.on && shown.placing == Placing::Fit && shown.look.opacity.get() == 40);
    assert!(
        !shown.look.frost && shown.look.cover.is_none(),
        "nothing over it, as in Files"
    );
    assert_eq!(shown.pictures, [there]);
    assert_eq!(missing(&got), ["AppThemeBackgroundImageVerticalAlignment"]);
    let gone = mapped(&picture(Path::new("C:\\no such\\sea.jpg")));
    assert_eq!(gone.changes, []);
    assert!(missing(&gone).contains(&"AppThemeBackgroundImageSource"));
}

#[test]
fn the_first_aliases_come_back_with_undo() {
    let (mut settings, mut look) = like_files();
    look.choices.aliases = None;
    let files = json!({ "FolderAliases": [{ "Name": "work", "Path": "C:\\x" }] });
    let mapped = map(files.as_object().unwrap(), &settings, &look, ALL);
    let change = mapped
        .changes
        .iter()
        .find(|change| matches!(change.set, Set::Aliases(_)))
        .unwrap();
    let was = change.set.now(&settings, &look);
    change.apply(&mut settings, &mut look);
    assert_eq!(look.choices.aliases.as_ref().map(Vec::len), Some(1));
    change.take_back(was.as_ref(), &mut settings, &mut look);
    assert_eq!(
        look.choices.aliases, None,
        "not an empty list, which would be somebody's choice"
    );
}

/// Files sorts by one column, and what else a list went by here comes back with an import that is undone.
#[test]
fn the_further_sorts_come_back_with_an_import_that_is_undone() {
    let (mut settings, mut look) = like_files();
    let by = |key| Sort { key, desc: true };
    settings.sort = by(SortKey::Type);
    settings.then = Then::new([by(SortKey::Modified)]);
    let before = settings.clone();
    let changes = map(&files(&json!({ "DefaultSortOption": 3 })), &settings, &look, ALL).changes;
    let change = changes
        .into_iter()
        .find(|change| matches!(change.set, Set::Sort(..)))
        .expect("the sort");
    let was = change.set.now(&settings, &look);
    change.apply(&mut settings, &mut look);
    assert_eq!(
        (settings.sort.key == SortKey::Type, settings.then),
        (false, Then::default())
    );
    let mut since = settings.clone();
    change.take_back(was.as_ref(), &mut settings, &mut look);
    assert_eq!((settings.sort, settings.then), (before.sort, before.then));
    // Chosen since: that stays.
    since.then = Then::new([by(SortKey::Size)]);
    change.take_back(was.as_ref(), &mut since, &mut look);
    assert_eq!(since.then, Then::new([by(SortKey::Size)]));
}
