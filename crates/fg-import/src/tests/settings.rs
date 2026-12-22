use crate::settings::{Change, Group, Mapped, Set, WindowLook, map};
use glint_model::columns::ColumnId;
use glint_model::entries::{Sort, SortKey};
use glint_model::grid::TileSize;
use glint_model::groups::GroupBy;
use glint_model::store::{Backdrop, Settings, Theme};
use serde_json::{Map, Value, json};

/// Files' settings with what `changed` says, the rest as Files begins.
fn files(changed: &Value) -> Map<String, Value> {
    changed.as_object().unwrap().clone()
}

/// GFiles set as Files begins, so that only what a test changes makes a difference.
fn like_files() -> (Settings, WindowLook) {
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    for change in map(&Map::new(), &settings, &look).changes {
        change.apply(&mut settings, &mut look);
    }
    (settings, look)
}

/// What `changed` in Files changes in a GFiles that is set as Files begins.
fn mapped(changed: &Value) -> Mapped {
    let (settings, look) = like_files();
    map(&files(changed), &settings, &look)
}

fn sort(key: SortKey, desc: bool) -> Set {
    Set::Sort(Sort { key, desc })
}

#[test]
#[expect(clippy::too_many_lines, reason = "a row for each setting")]
fn each_setting_goes_where_the_table_says() {
    use Group::{Files, Layout, Look, Sidebar, Start};
    let fold = |word, open| Set::Section { word, open };
    let columns = |ids: &[ColumnId]| Set::Columns(ids.to_vec());
    let rows = [
        ("AppThemeMode", json!("Dark"), Look, Set::Theme(Theme::Dark)),
        ("AppThemeMode", json!("Light"), Look, Set::Theme(Theme::Light)),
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
            Set::FoldersFirst(false),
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
    let got = map(&Map::new(), &settings, &like_files().1);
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
    // One the order doesn't name comes last.
    let expected = vec![ColumnId::Size, ColumnId::Label, ColumnId::Type];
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
    let got = map(&Map::new(), &settings, &look);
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
        "ShowDateCreatedColumn": true,
        "ThumbnailCacheSizeLimit": 512,
        "CustomToolbarItems": null,
        "TabsOnStartupList": [],
        "NameColumnWidth": 400,
        "FromALaterFiles": 1,
        // These have a counterpart for other values.
        "DefaultSortOption": 2,
        "DefaultGroupOption": 3,
        "AppThemeBackdropMaterial": 3,
        "DeleteConfirmationPolicy": 2,
        "DefaultSortFilesFirst": true,
    }));
    assert_eq!(
        missing(&got),
        [
            "AppThemeBackdropMaterial",
            "DefaultGroupOption",
            "DefaultSortFilesFirst",
            "DefaultSortOption",
            "DeleteConfirmationPolicy",
            "FromALaterFiles",
            "ShowDateCreatedColumn",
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
                set: Set::FoldersFirst(false)
            },
        ]
    );
    let alias = |name: &str| json!({ "Name": name, "Path": "C:\\x" });
    let six: Vec<Value> = ["a", "b", "c", "d", "e", "f"].map(alias).into();
    assert_eq!(missing(&mapped(&json!({ "FolderAliases": six }))), [""; 0]);
    let seven: Vec<Value> = six.into_iter().chain([alias("mine")]).collect();
    assert_eq!(missing(&mapped(&json!({ "FolderAliases": seven }))), ["FolderAliases"]);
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
        "CloseToBackground": false, "ShowSystemTrayIcon": false,
    });
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    for change in map(&files(&changed), &settings, &look).changes {
        change.apply(&mut settings, &mut look);
    }
    assert_ne!((&settings, look), (&Settings::default(), WindowLook::default()));
    assert_eq!(map(&files(&changed), &settings, &look), Mapped::default());
}

#[test]
fn taking_back_puts_back_only_what_nobody_changed_since() {
    let files = files(&json!({"ShowHiddenItems": true, "AppThemeMode": "Dark", "SizeColumnWidth": 222}));
    let (mut settings, mut look) = (Settings::default(), WindowLook::default());
    let taken: Vec<_> = map(&files, &settings, &look)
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
