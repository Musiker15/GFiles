use super::Dir;
use super::registry::{HEAD, texts};
use crate::follow::{follow_layouts, number_of};
use crate::layouts::{FolderLayout, group_by, in_order, parse_export, sort_key};
use crate::registry::parse_reg;
use glint_model::columns::ColumnId;
use glint_model::entries::{Folders, Sort, SortKey};
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::location::Location;
use glint_model::store::{FolderView, ViewMode};
use serde_json::{Value, json};
use std::path::Path;

/// `reg.exe`'s text of a folder's layout under `key`, with these lines.
fn key(key: &str, path: &str, lines: &[String]) -> String {
    let path = path.replace('\\', "\\\\");
    let lines = lines.join("\r\n");
    format!(
        "[HKEY_CURRENT_USER\\Software\\Files Community\\Files\\v1\\LayoutPreferences\\{key}]\r\n\
         \"Frn\"=hex(b):4d,00,00,00,00,00,01,00\r\n\"FilePath\"=\"{path}\"\r\n{lines}\r\n\r\n"
    )
}

fn says(name: &str, value: &str) -> String {
    format!("\"LayoutPreferencesManager.{name}\"={value}")
}

/// The lines of a folder with everything set.
fn whole() -> Vec<String> {
    let columns = [
        "System.ItemNameDisplay|240|1",
        "Files.Git.Status|80|1",
        "Files.Tags|140|0",
        "System.ItemPathDisplay|200|1",
        "System.DateModified|200|1",
        "System.DateCreated|180.5|1",
        "System.ItemTypeText|140|0",
        "System.Size|100|1",
        "System.StorageProviderUIStatus|50|1",
        "System.Author|150|1",
        "System.Title|150|0",
    ];
    let order = [
        "System.Size",
        "System.Author",
        "System.ItemNameDisplay",
        "System.DateCreated",
    ];
    vec![
        says("ColumnsViewModel.Columns", &texts(&columns)),
        says("ColumnsViewModel.ColumnOrder", &texts(&order)),
        says("SortDirectoriesAlongsideFiles", "dword:00000000"),
        says("SortFilesFirst", "dword:00000001"),
        says("IsAdaptiveLayoutOverridden", "dword:00000001"),
        says("LayoutMode", "\"CardsView\""),
        says("DirectorySortOption", "\"DateCreated\""),
        says("DirectorySortPropertyId", "\"\""),
        says("DirectorySortDirection", "\"Descending\""),
        says("DirectoryGroupDirection", "\"Descending\""),
        says("DirectoryGroupOption", "\"Property\""),
        says("DirectoryGroupPropertyId", "\"System.Author\""),
        says("DirectoryGroupByDateUnit", "\"Month\""),
    ]
}

/// What [`whole`] is here.
fn wanted() -> FolderView {
    let [author, status] = ["System.Author", "Files.Git.Status"].map(|name| ColumnId::of_windows(name).unwrap());
    FolderView {
        // Those that aren't in the order go to their usual places.
        columns: Some(vec![
            ColumnId::Size,
            status,
            ColumnId::Modified,
            author,
            ColumnId::Created,
        ]),
        sort: Some(Sort {
            key: SortKey::Created,
            desc: true,
        }),
        group_by: Some(GroupBy::Column(author)),
        group_unit: Some(DateUnit::Month),
        group_desc: Some(true),
        folders: Some(Folders::Last),
        view: Some(ViewMode::Cards),
        ..FolderView::default()
    }
}

/// The view that Files' export gives a folder with these `says`.
fn exported(says: &Value) -> Option<FolderView> {
    exported_at("D:\\Plans", says)
}

fn exported_at(path: &str, says: &Value) -> Option<FolderView> {
    let list = json!([{ "Frn": null, "FilePath": path, "LayoutPreferencesManager": says }]);
    let read = parse_export(list.to_string().as_bytes()).expect("a list");
    read.into_iter().next().map(|layout| layout.view)
}

#[test]
fn a_folders_layout_is_read_from_the_registry() {
    let path = r"D:\Pläne [neu]";
    let text = [HEAD, &key(path, path, &whole())].concat();
    let read = parse_reg(&text);
    assert_eq!(
        read.layouts,
        [FolderLayout {
            path: path.into(),
            id: Some(0x0001_0000_0000_004d),
            view: wanted(),
        }]
    );
    assert_eq!(read.tagged, []);
}

#[test]
fn and_from_an_export_where_a_choice_is_a_number() {
    let says = json!({
        "ColumnsViewModel": {
            "Columns": ["Files.Git.Status|80|1", "System.DateModified|200|1", "System.DateCreated|180.5|1", "System.Author|150|1", "Files.Tags|140|0",
                "System.ItemTypeText|140|0", "System.ItemPathDisplay|200|1"],
            "ColumnOrder": ["System.Size", "System.Author", "System.ItemNameDisplay", "System.DateCreated"],
        },
        "SortDirectoriesAlongsideFiles": false, "SortFilesFirst": true, "IsAdaptiveLayoutOverridden": true, "LayoutMode": 2,
        "DirectorySortOption": 2, "DirectorySortPropertyId": "", "DirectorySortDirection": 1, "DirectoryGroupDirection": 1,
        "DirectoryGroupOption": 11, "DirectoryGroupPropertyId": "System.Author", "DirectoryGroupByDateUnit": 1,
    });
    assert_eq!(exported(&says), Some(wanted()));
}

#[test]
fn old_exports_name_each_column() {
    let column = |folded: bool| json!({ "UserLengthPixels": 100.0, "UserCollapsed": folded, "IsHidden": false });
    let says = json!({ "ColumnsViewModel": {
        "NameColumn": column(false), "TagColumn": column(true), "DateCreatedColumn": column(false),
        "ItemTypeColumn": column(true),
    }});
    let columns = exported(&says).and_then(|view| view.columns);
    // One that isn't named is as Files begins with it.
    assert_eq!(
        columns,
        Some(vec![ColumnId::Modified, ColumnId::Created, ColumnId::Size])
    );
    assert_eq!(
        exported(&json!({ "LayoutMode": 1, "ColumnsViewModel": {} })).and_then(|view| view.columns),
        None,
        "nothing is said of them"
    );
}

#[test]
fn a_folder_without_a_layout_someone_chose_is_adaptive() {
    let view = exported(&json!({ "IsAdaptiveLayoutOverridden": false, "LayoutMode": 4 })).unwrap();
    assert_eq!((view.view, view.adaptive), (None, true));
    let view = exported(&json!({ "IsAdaptiveLayoutOverridden": true, "LayoutMode": 4 })).unwrap();
    assert_eq!((view.view, view.adaptive), (Some(ViewMode::Grid), false));
}

#[test]
fn every_choice_of_files_has_its_place() {
    let column = |id: ColumnId| GroupBy::Column(id);
    let sorts = [
        SortKey::Name,
        SortKey::Modified,
        SortKey::Created,
        SortKey::Size,
        SortKey::Type,
        SortKey::Sync,
        SortKey::Label,
        SortKey::Origin,
        // Where an item in the Recycle Bin has the time it was deleted.
        SortKey::Modified,
        SortKey::Path,
    ];
    for (option, key) in (0..).zip(sorts) {
        assert_eq!(sort_key(option, ""), Some(key), "{option}");
    }
    let groups = [
        GroupBy::None,
        GroupBy::Name,
        GroupBy::Date,
        column(ColumnId::Created),
        GroupBy::Size,
        GroupBy::Type,
        column(ColumnId::Sync),
        GroupBy::Label,
        column(ColumnId::Origin),
        GroupBy::Date,
        column(ColumnId::Path),
    ];
    for (option, by) in (0..).zip(groups) {
        assert_eq!(group_by(option, ""), Some(by), "{option}");
    }
    let title = ColumnId::of_windows("System.Title").unwrap();
    assert_eq!(sort_key(10, "System.Title"), Some(title.def().sort));
    assert_eq!(group_by(11, "System.Title"), Some(column(title)));
    assert_eq!((sort_key(10, ""), group_by(11, "")), (None, None));
    let author = ColumnId::of_windows("Files.Git.CommitAuthor").unwrap();
    assert_eq!(sort_key(10, "Files.Git.CommitAuthor"), Some(author.def().sort));
}

#[test]
fn a_new_column_of_files_stands_where_files_puts_it() {
    // `DetailsLayoutColumnOrder`: what the order doesn't name goes to its usual place.
    let order = in_order(&["System.Size", "System.ItemNameDisplay"], &["System.Title"]);
    let at = |id: &str| order.iter().position(|one| *one == id).unwrap();
    assert_eq!(at("Files.Git.Status"), 1);
    assert!(at("System.DateModified") < at("System.DateCreated"));
    assert_eq!(at("System.Title"), order.len() - 1);
    assert_eq!(order.len(), 16);
}

/// Files cuts the last backslash off every path, also that of a drive.
#[test]
fn a_drives_layout_is_that_of_its_root() {
    let list = json!([
        { "FilePath": "D:", "LayoutPreferencesManager": { "LayoutMode": 1 } },
        { "FilePath": "d:\\", "LayoutPreferencesManager": { "LayoutMode": 4 } },
    ]);
    let read = parse_export(list.to_string().as_bytes()).unwrap();
    assert_eq!(read.len(), 1, "both are one drive");
    assert_eq!(read[0].path, Path::new(r"D:\"));
}

#[test]
fn a_folder_listed_twice_counts_once() {
    let path = r"C:\Plans";
    let grid = [says("LayoutMode", "\"GridView\"")];
    let text = [
        HEAD,
        &key("FRN\\77", r"c:\PLANS", &grid),
        &key(path, path, &whole()),
        // Only under its number.
        &key("FRN\\78", r"C:\Other", &grid),
    ]
    .concat();
    let read: Vec<_> = parse_reg(&text)
        .layouts
        .into_iter()
        .map(|layout| (layout.path, layout.view.view))
        .collect();
    assert_eq!(
        read,
        [
            (path.into(), Some(ViewMode::Cards)),
            (r"C:\Other".into(), Some(ViewMode::Grid))
        ]
    );
}

#[test]
fn columns_of_git_come_along_and_those_files_hides_there_dont() {
    let says = json!({ "ColumnsViewModel": { "Columns": [
        "Files.Git.Status|80|1", "Files.Git.CommitAuthor|80|1", "System.ItemPathDisplay|200|1",
        "System.StorageProviderUIStatus|50|1", "System.Recycle.DateDeleted|200|1", "System.Recycle.DeletedFrom|200|1",
    ]}});
    let [status, author] = ["Files.Git.Status", "Files.Git.CommitAuthor"].map(|id| ColumnId::of_windows(id).unwrap());
    let usual = vec![
        status,
        author,
        ColumnId::Label,
        ColumnId::Modified,
        ColumnId::Type,
        ColumnId::Size,
    ];
    assert_eq!(exported(&says).and_then(|view| view.columns), Some(usual));
    let bin = exported_at("Shell:RecycleBinFolder", &says).and_then(|view| view.columns);
    let wanted = vec![
        ColumnId::Label,
        ColumnId::Origin,
        ColumnId::Deleted,
        ColumnId::Type,
        ColumnId::Size,
    ];
    assert_eq!(bin, Some(wanted));
}

#[test]
fn a_broken_entry_leaves_the_others() {
    let list = json!([
        5,
        { "FilePath": "", "LayoutPreferencesManager": { "LayoutMode": 1 } },
        { "FilePath": "C:\\none" },
        { "FilePath": "C:\\odd", "LayoutPreferencesManager": {
            "LayoutMode": 99, "DirectorySortOption": "Later", "DirectoryGroupOption": -1, "SortFilesFirst": "yes",
            "ColumnsViewModel": 7, "DirectorySortDirection": 1,
        }},
        { "FilePath": "C:\\half", "LayoutPreferencesManager": { "LayoutMode": 1, "DirectorySortOption": [] } },
    ]);
    let read = parse_export(list.to_string().as_bytes()).unwrap();
    let read: Vec<_> = read.into_iter().map(|layout| (layout.path, layout.view)).collect();
    let half = FolderView {
        view: Some(ViewMode::Names),
        ..FolderView::default()
    };
    assert_eq!(read, [("C:\\half".into(), half)]);
    assert_eq!(parse_export(b"{}"), None);
    assert_eq!(parse_export(b"SQLite format 3"), None);
}

#[test]
fn a_moved_folder_is_found_by_its_number_and_one_that_is_gone_is_counted() {
    let dir = Dir::new("follow-layouts");
    let make = |name: &str| {
        let path = dir.join(name);
        std::fs::create_dir(&path).unwrap();
        path
    };
    let (here, before) = (make("here"), make("before"));
    let layout = |path: &Path, id: Option<u64>, view: ViewMode| FolderLayout {
        path: path.to_path_buf(),
        id,
        view: FolderView {
            view: Some(view),
            ..FolderView::default()
        },
    };
    let listed = vec![
        layout(&before, number_of(&before), ViewMode::Grid),
        layout(&here, None, ViewMode::Names),
        layout(&dir.join("gone"), None, ViewMode::Grid),
        // A file by now.
        layout(&dir.file("file.txt", "x"), None, ViewMode::Grid),
        layout(Path::new("Shell:RecycleBinFolder"), None, ViewMode::Cards),
        layout(Path::new("Home"), None, ViewMode::Cards),
    ];
    let after = dir.join("after");
    std::fs::rename(&before, &after).unwrap();
    let followed = follow_layouts(listed);
    let read: Vec<_> = followed
        .views
        .iter()
        .map(|(place, view)| (place.clone(), view.view))
        .collect();
    assert_eq!(
        read,
        [
            (Location::from_path(&here), Some(ViewMode::Names)),
            (Location::parse("shell:RecycleBinFolder"), Some(ViewMode::Cards)),
            (Location::from_path(&after), Some(ViewMode::Grid)),
        ]
    );
    assert_eq!((followed.moved, followed.not_found), (1, 3));
}
