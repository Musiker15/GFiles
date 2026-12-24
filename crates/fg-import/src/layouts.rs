//! The layouts Files keeps for single folders. `reg.exe`'s export of its key and the list in its own export have the same
//! fields: the first with the names of a choice, the second with its number.

use crate::found::unmarked;
use glint_model::columns::{ColumnId, belongs};
use glint_model::entries::{Folders, Sort, SortKey};
use glint_model::groups::{DateUnit, GroupBy};
use glint_model::location::Location;
use glint_model::store::{FolderView, ViewMode};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;

/// A folder with a layout of its own in Files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderLayout {
    /// Where Files last saw it, or its name for the Recycle Bin.
    pub path: PathBuf,
    /// Its number on its drive, which stays when it is moved there.
    pub id: Option<u64>,
    /// What it looks like, as GFiles keeps it.
    pub view: FolderView,
}

/// `FolderLayoutModes.cs`
const MODES: [&str; 6] = [
    "DetailsView",
    "ListView",
    "CardsView",
    "ColumnView",
    "GridView",
    "Adaptive",
];
/// `SortOption.cs`
const SORTS: [&str; 11] = [
    "Name",
    "DateModified",
    "DateCreated",
    "Size",
    "FileType",
    "SyncStatus",
    "FileTag",
    "OriginalFolder",
    "DateDeleted",
    "Path",
    "Property",
];
/// `GroupOption.cs`
const GROUPS: [&str; 12] = [
    "None",
    "Name",
    "DateModified",
    "DateCreated",
    "Size",
    "FileType",
    "SyncStatus",
    "FileTag",
    "OriginalFolder",
    "DateDeleted",
    "FolderPath",
    "Property",
];
/// `GroupByDateUnit.cs`
const UNITS: [&str; 3] = ["Year", "Month", "Day"];
/// `SortDirection.cs`
const DIRECTIONS: [&str; 2] = ["Ascending", "Descending"];

/// Files' own columns that can be put in another order, as it begins with them (`DetailsLayoutColumnDefinition.cs`):
/// the id, the field that older versions kept each in, and whether it is shown at first.
const OWN: [(&str, &str, bool); 15] = [
    ("System.ItemNameDisplay", "NameColumn", true),
    ("Files.Git.Status", "GitStatusColumn", false),
    ("Files.Git.LastCommitDate", "GitLastCommitDateColumn", false),
    ("Files.Git.LastCommitMessage", "GitLastCommitMessageColumn", false),
    ("Files.Git.CommitAuthor", "GitCommitAuthorColumn", false),
    ("Files.Git.LastCommitSha", "GitLastCommitShaColumn", false),
    ("Files.Tags", "TagColumn", true),
    ("System.ItemPathDisplay", "PathColumn", true),
    ("System.Recycle.DeletedFrom", "OriginalPathColumn", false),
    ("System.Recycle.DateDeleted", "DateDeletedColumn", false),
    ("System.DateModified", "DateModifiedColumn", true),
    ("System.DateCreated", "DateCreatedColumn", false),
    ("System.ItemTypeText", "ItemTypeColumn", true),
    ("System.Size", "SizeColumn", true),
    ("System.StorageProviderUIStatus", "StatusColumn", true),
];

/// What Files sorts by with the choice `option`, for [`SORTS`]' last one the property `named`.
pub(crate) fn sort_key(option: u64, named: &str) -> Option<SortKey> {
    let column = match option {
        0 => return Some(SortKey::Name),
        1 => ColumnId::Modified,
        2 => ColumnId::Created,
        3 => ColumnId::Size,
        4 => ColumnId::Type,
        5 => ColumnId::Sync,
        6 => ColumnId::Label,
        7 => ColumnId::Origin,
        8 => ColumnId::Deleted,
        9 => ColumnId::Path,
        10 => of_id(named)?,
        _ => return None,
    };
    Some(column.def().sort)
}

/// What Files groups by with the choice `option`, for [`GROUPS`]' last one the property `named`.
pub(crate) fn group_by(option: u64, named: &str) -> Option<GroupBy> {
    GroupBy::of(match option {
        0 => return Some(GroupBy::None),
        1 => return Some(GroupBy::Name),
        2 => ColumnId::Modified,
        3 => ColumnId::Created,
        4 => ColumnId::Size,
        5 => ColumnId::Type,
        6 => ColumnId::Sync,
        7 => ColumnId::Label,
        8 => ColumnId::Origin,
        9 => ColumnId::Deleted,
        10 => ColumnId::Path,
        11 => of_id(named)?,
        _ => return None,
    })
}

pub(crate) fn date_unit(option: u64) -> Option<DateUnit> {
    [DateUnit::Year, DateUnit::Month, DateUnit::Day]
        .get(usize::try_from(option).ok()?)
        .copied()
}

/// Where the folders stand, by Files' two switches: the first counts before the second.
pub(crate) fn folders(among: bool, files_first: bool) -> Folders {
    match (among, files_first) {
        (true, _) => Folders::Mixed,
        (false, true) => Folders::Last,
        (false, false) => Folders::First,
    }
}

/// The column Files calls `id`. None for the name, which is always there. Those of Git have Files' own names here.
pub(crate) fn of_id(id: &str) -> Option<ColumnId> {
    ColumnId::own_of_windows(id).or_else(|| {
        let git = id.starts_with("Files.Git.") && OWN.iter().any(|(own, ..)| *own == id);
        if git {
            return ColumnId::of_windows(id);
        }
        let others = id.starts_with("Files.") || OWN.iter().any(|(own, ..)| *own == id);
        (!others).then(|| ColumnId::of_windows(id)).flatten()
    })
}

/// Whether it is one of Git's, which say nothing in the Recycle Bin.
fn of_git(id: ColumnId) -> bool {
    matches!(id, ColumnId::Property(prop) if prop.name().starts_with("Files.Git."))
}

/// The order Files shows its columns and the `properties` in (`DetailsLayoutColumnOrder.cs`): the one that is `saved`,
/// with what it doesn't name at its usual place, and new properties last.
pub(crate) fn in_order<'a>(saved: &[&'a str], properties: &[&'a str]) -> Vec<&'a str> {
    let mut ids: Vec<&str> = Vec::new();
    for id in saved {
        let known = OWN.iter().any(|(own, ..)| own == id) || properties.contains(id);
        if known && !ids.contains(id) {
            ids.push(id);
        }
    }
    for (at, (own, ..)) in OWN.iter().enumerate() {
        if !ids.contains(own) {
            ids.insert(at.min(ids.len()), own);
        }
    }
    for id in properties {
        if !ids.contains(id) {
            ids.push(id);
        }
    }
    ids
}

/// The list in Files' export, or None when it isn't one.
pub(crate) fn parse_export(bytes: &[u8]) -> Option<Vec<FolderLayout>> {
    let list: Value = serde_json::from_slice(unmarked(bytes)).ok()?;
    Some(once(list.as_array()?.iter().filter_map(layout)))
}

/// Each folder's first of `layouts`.
pub(crate) fn once(layouts: impl IntoIterator<Item = FolderLayout>) -> Vec<FolderLayout> {
    let mut seen = HashSet::new();
    let first = |layout: &FolderLayout| seen.insert(Location::from_path(&layout.path).lower_key());
    layouts.into_iter().filter(first).collect()
}

/// The layout that `item` describes. A field that is missing or says nothing GFiles knows is left to the settings.
pub(crate) fn layout(item: &Value) -> Option<FolderLayout> {
    let path = item.get("FilePath")?.as_str().filter(|path| !path.is_empty())?;
    let says = item.get("LayoutPreferencesManager").filter(|says| says.is_object())?;
    let mut layout = FolderLayout {
        path: whole(path),
        id: item.get("Frn").and_then(Value::as_u64),
        view: FolderView::default(),
    };
    let bin = Location::from_path(&layout.path).is_recycle_bin();
    let text = |key: &str| says.get(key).and_then(Value::as_str).unwrap_or_default();
    let down = |key: &str| choice(says.get(key)?, &DIRECTIONS).map(|at| at == 1);

    let key = says
        .get("DirectorySortOption")
        .and_then(|option| choice(option, &SORTS));
    let key = key.and_then(|option| sort_key(option, text("DirectorySortPropertyId")));
    let group = says
        .get("DirectoryGroupOption")
        .and_then(|option| choice(option, &GROUPS));
    let unit = says
        .get("DirectoryGroupByDateUnit")
        .and_then(|unit| choice(unit, &UNITS));
    let (among, files_first) = (
        says.get("SortDirectoriesAlongsideFiles").and_then(flag),
        says.get("SortFilesFirst").and_then(flag),
    );
    let view = &mut layout.view;
    view.sort = key.map(|key| Sort {
        key,
        desc: down("DirectorySortDirection").unwrap_or(false),
    });
    view.group_by = group.and_then(|option| group_by(option, text("DirectoryGroupPropertyId")));
    view.group_unit = unit.and_then(date_unit);
    view.group_desc = down("DirectoryGroupDirection");
    view.folders = among
        .or(files_first)
        .map(|_| folders(among.unwrap_or(false), files_first.unwrap_or(false)));
    let mode = says.get("LayoutMode").and_then(|mode| choice(mode, &MODES));
    view.view = match mode {
        Some(0) => Some(ViewMode::List),
        Some(1) => Some(ViewMode::Names),
        Some(2) => Some(ViewMode::Cards),
        Some(4) => Some(ViewMode::Grid),
        // In GFiles columns are the tab's, and go along from folder to folder.
        _ => None,
    };
    if mode == Some(5) || says.get("IsAdaptiveLayoutOverridden").and_then(flag) == Some(false) {
        view.view = None;
        view.adaptive = true;
    }
    view.columns = says.get("ColumnsViewModel").and_then(|says| columns(says, bin));
    (layout.view != FolderView::default()).then_some(layout)
}

/// `path` with the backslash that Files cuts off the root of a drive: `D:` alone is where a program is on it.
fn whole(path: &str) -> PathBuf {
    match path.as_bytes() {
        [letter, b':'] if letter.is_ascii_alphabetic() => format!("{path}\\").into(),
        _ => path.into(),
    }
}

/// The columns that are shown, in Files' order. None where nothing is said of them.
fn columns(says: &Value, bin: bool) -> Option<Vec<ColumnId>> {
    let words = |key: &str| -> Option<Vec<&str>> {
        Some(says.get(key)?.as_array()?.iter().filter_map(Value::as_str).collect())
    };
    let mut shown: Vec<(&str, bool)> = OWN.iter().map(|(id, _, shown)| (*id, *shown)).collect();
    let mut properties = Vec::new();
    if let Some(entries) = words("Columns") {
        // `id|width|visible`
        for entry in entries {
            let mut parts = entry.split('|');
            let id = parts.next().unwrap_or_default();
            let on = parts.nth(1) != Some("0");
            if let Some(own) = shown.iter_mut().find(|(own, _)| *own == id) {
                own.1 = on;
            } else if on && !id.is_empty() && !properties.contains(&id) {
                properties.push(id);
            }
        }
    } else {
        // Before that, each had a field of its own.
        let mut said = false;
        for ((_, on), (_, field, _)) in shown.iter_mut().zip(OWN) {
            if let Some(folded) = says
                .get(field)
                .and_then(|column| column.get("UserCollapsed"))
                .and_then(flag)
            {
                *on = !folded;
                said = true;
            }
        }
        if !said {
            return None;
        }
    }
    let on = |id: &&str| properties.contains(id) || shown.contains(&(*id, true));
    let order = words("ColumnOrder").unwrap_or_default();
    // Files draws these two only in search results and in folders of a cloud, whatever a folder says of them.
    let here =
        |id: &ColumnId| !matches!(id, ColumnId::Path | ColumnId::Sync) && belongs(*id, bin) && !(bin && of_git(*id));
    let ids = in_order(&order, &properties).into_iter().filter(on);
    Some(ids.filter_map(of_id).filter(here).collect())
}

/// The number of a choice that is given by its name or its number.
fn choice(value: &Value, names: &[&str]) -> Option<u64> {
    let at = match value.as_str() {
        Some(name) => names.iter().position(|own| *own == name)?.try_into().ok()?,
        None => value.as_u64()?,
    };
    names.get(usize::try_from(at).ok()?).map(|_| at)
}

fn flag(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value.as_u64().map(|n| n != 0))
}
