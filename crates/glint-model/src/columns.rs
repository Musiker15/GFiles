//! The details view's columns: which exist, their order, widths and folder kinds.
//!
//! `grid_tracks` gives a row's layout as data (a name track, an optional "where" track, then one track per column) for
//! each width of the list.

use crate::entries::{FileEntry, Sort, SortKey, is_off_disk};
use crate::file_types::{TYPE_GROUPS, type_group};
use crate::habits::habits;
use crate::num::nearest_f64;
use crate::props::{ON_DISK, PropId};
use crate::store::{Column, ViewMode};

/// The list's columns besides the name (and, in a list of items from many folders, where each is).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnId {
    /// The modified date and time.
    Modified,
    /// The date a photo or video was taken.
    Taken,
    /// The file type's name.
    Type,
    /// The size in bytes, shown in the unit that fits.
    Size,
    /// The pixel size of pictures and videos.
    Dimensions,
    /// The length of audio and video.
    Duration,
    /// The artist from an audio file's tags.
    Artist,
    /// The album from an audio file's tags.
    Album,
    /// The item's label, as a pill with its name.
    Label,
    /// Its tags, as chips.
    Tags,
    /// Its comment's first line.
    Comment,
    /// The date it was made.
    Created,
    /// Its path.
    Path,
    /// In the Recycle Bin: the folder it was deleted from.
    Origin,
    /// In the Recycle Bin: when it was deleted.
    Deleted,
    /// Whether a cloud file is on this device, online only or on its way.
    Sync,
    /// A property that Windows knows by name.
    Property(PropId),
}

/// The names Windows and Files give the columns that have one of their own here. A property by such a name is that
/// column, so that no list offers it twice.
const OF_WINDOWS: [(&str, ColumnId); 14] = [
    ("System.DateModified", ColumnId::Modified),
    ("System.ItemTypeText", ColumnId::Type),
    ("System.Size", ColumnId::Size),
    ("System.DateCreated", ColumnId::Created),
    ("System.ItemPathDisplay", ColumnId::Path),
    ("System.Recycle.DeletedFrom", ColumnId::Origin),
    ("System.Recycle.DateDeleted", ColumnId::Deleted),
    ("System.StorageProviderUIStatus", ColumnId::Sync),
    ("System.Photo.DateTaken", ColumnId::Taken),
    ("System.Image.Dimensions", ColumnId::Dimensions),
    ("System.Media.Duration", ColumnId::Duration),
    ("System.Music.Artist", ColumnId::Artist),
    ("System.Music.AlbumTitle", ColumnId::Album),
    ("Files.Tags", ColumnId::Label),
];

impl ColumnId {
    /// The id settings files hold: "modified", "taken"...
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            ColumnId::Modified => "modified",
            ColumnId::Taken => "taken",
            ColumnId::Type => "type",
            ColumnId::Size => "size",
            ColumnId::Dimensions => "dimensions",
            ColumnId::Duration => "duration",
            ColumnId::Artist => "artist",
            ColumnId::Album => "album",
            ColumnId::Label => "label",
            ColumnId::Tags => "tags",
            ColumnId::Comment => "comment",
            ColumnId::Created => "created",
            ColumnId::Path => "path",
            ColumnId::Origin => "origin",
            ColumnId::Deleted => "deleted",
            ColumnId::Sync => "sync",
            ColumnId::Property(prop) => prop.name(),
        }
    }

    /// The column that [`as_str`](Self::as_str) writes as `text`. `None` for a column of another version, and for what
    /// can't be a property's name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match COLUMNS.iter().find(|(id, _)| id.as_str() == text) {
            Some((id, _)) => Some(*id),
            // Every property's name has a dot. A word without one is a column this version doesn't have.
            None if text.contains('.') => Self::of_windows(text),
            None => None,
        }
    }

    /// The column for the property that Windows calls `name`: one of our own where there is one.
    #[must_use]
    pub fn of_windows(name: &str) -> Option<Self> {
        Self::own_of_windows(name).or_else(|| PropId::new(name).map(Self::Property))
    }

    /// The column of our own for the property that Windows calls `name`, if there is one. Unlike
    /// [`of_windows`](Self::of_windows) it keeps no name, so all the properties Windows knows can be asked about.
    #[must_use]
    pub fn own_of_windows(name: &str) -> Option<Self> {
        let own = OF_WINDOWS.iter().find(|(known, _)| known.eq_ignore_ascii_case(name));
        own.map(|(_, id)| *id)
    }

    /// This column's definition: its row of [`COLUMNS`], or that of a property. A property's label here is the name
    /// Windows gives it, for want of one in the person's language.
    #[must_use]
    pub fn def(self) -> ColumnDef {
        let own = COLUMNS.iter().find(|(id, _)| *id == self);
        own.map_or_else(
            || {
                let (width, sort) = match self {
                    ColumnId::Property(prop) => (Column::Property(prop), SortKey::Property(prop)),
                    _ => (Column::Type, SortKey::Name),
                };
                def(
                    self.as_str(),
                    width,
                    sort,
                    Some(DropAt::Md),
                    false,
                    self.as_str() == ON_DISK,
                )
            },
            |(_, def)| *def,
        )
    }
}

impl serde::Serialize for ColumnId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for ColumnId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| serde::de::Error::custom("not a column"))
    }
}

/// A saved list of columns without those this version doesn't know.
///
/// # Errors
///
/// When it isn't a list, or this version knows none of what is in it.
pub(crate) fn read_columns(saved: serde_json::Value) -> Result<Vec<ColumnId>, serde_json::Error> {
    let saved: Vec<serde_json::Value> = serde_json::from_value(saved)?;
    let known: Vec<ColumnId> = saved
        .iter()
        .filter_map(|text| text.as_str().and_then(ColumnId::parse))
        .collect();
    if known.is_empty() && !saved.is_empty() {
        return Err(serde::de::Error::custom("no column this version knows"));
    }
    Ok(known)
}

/// [`read_columns`] where there may be no list.
///
/// # Errors
///
/// As [`read_columns`].
pub(crate) fn read_own_columns(saved: serde_json::Value) -> Result<Option<Vec<ColumnId>>, serde_json::Error> {
    if saved.is_null() {
        Ok(None)
    } else {
        read_columns(saved).map(Some)
    }
}

/// Where a column is left out as the list narrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropAt {
    /// Left out first in a narrow list (under 42rem).
    Md,
    /// Left out only in a narrow pane (under 19rem), and sooner where the name has no room beside it.
    Sm,
}

/// One column's definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColumnDef {
    /// The column's header text, translated by the window.
    pub label: &'static str,
    /// Its width, dragged in the header (settings.columns).
    pub width: Column,
    /// The sort key that clicking the header applies.
    pub sort: SortKey,
    /// Left out first in a narrow list, or only in a narrow pane.
    pub drop: Option<DropAt>,
    /// Read from what photos, videos and songs say about themselves.
    pub facts: bool,
    /// Right-aligned: numbers that compare by their ends.
    pub end: bool,
}

const fn def(
    label: &'static str,
    width: Column,
    sort: SortKey,
    drop: Option<DropAt>,
    facts: bool,
    end: bool,
) -> ColumnDef {
    ColumnDef {
        label,
        width,
        sort,
        drop,
        facts,
        end,
    }
}

/// The definition of every column but the properties', in `ColumnId` order. `ColumnId::def` looks one up.
pub static COLUMNS: [(ColumnId, ColumnDef); 16] = [
    (
        ColumnId::Modified,
        def(
            crate::english!("Date modified"),
            Column::Date,
            SortKey::Modified,
            Some(DropAt::Sm),
            false,
            false,
        ),
    ),
    (
        ColumnId::Taken,
        def(
            crate::english!("Date taken"),
            Column::Taken,
            SortKey::Taken,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Type,
        def(
            crate::english!("Type"),
            Column::Type,
            SortKey::Type,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Size,
        def(crate::english!("Size"), Column::Size, SortKey::Size, None, false, true),
    ),
    (
        ColumnId::Dimensions,
        def(
            crate::english!("Dimensions"),
            Column::Dimensions,
            SortKey::Dimensions,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Duration,
        def(
            crate::english!("Duration"),
            Column::Duration,
            SortKey::Duration,
            Some(DropAt::Md),
            true,
            true,
        ),
    ),
    (
        ColumnId::Artist,
        def(
            crate::english!("Artist"),
            Column::Artist,
            SortKey::Artist,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Album,
        def(
            crate::english!("Album"),
            Column::Album,
            SortKey::Album,
            Some(DropAt::Md),
            true,
            false,
        ),
    ),
    (
        ColumnId::Label,
        def(
            crate::english!("Label"),
            Column::Label,
            SortKey::Label,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Tags,
        def(
            crate::english!("Tags"),
            Column::Tags,
            SortKey::Tags,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Comment,
        def(
            crate::english!("Comment"),
            Column::Comment,
            SortKey::Comment,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Created,
        def(
            crate::english!("Date created"),
            Column::Created,
            SortKey::Created,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Path,
        def(
            crate::english!("Path"),
            Column::Path,
            SortKey::Path,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Origin,
        def(
            crate::english!("Original location"),
            Column::Origin,
            SortKey::Origin,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
    (
        ColumnId::Deleted,
        def(
            crate::english!("Date deleted"),
            Column::Deleted,
            SortKey::Modified,
            Some(DropAt::Sm),
            false,
            false,
        ),
    ),
    (
        ColumnId::Sync,
        def(
            crate::english!("Status"),
            Column::Sync,
            SortKey::Sync,
            Some(DropAt::Md),
            false,
            false,
        ),
    ),
];

/// Sorts by what an item is marked with: every row's marks are read before they sort.
pub const MARK_SORTS: [SortKey; 3] = [SortKey::Label, SortKey::Tags, SortKey::Comment];

/// Sorts by what a file says of itself (when a photo or video was taken, how many pixels, how long a video or song
/// lasts, a song's artist and album): every row's media facts are read before they sort.
pub const MEDIA_SORTS: [SortKey; 5] = [
    SortKey::Taken,
    SortKey::Dimensions,
    SortKey::Duration,
    SortKey::Artist,
    SortKey::Album,
];

/// Whether the first click that sorts by `key` puts the biggest, longest or newest first.
#[must_use]
pub fn starts_descending(key: SortKey) -> bool {
    DESCENDING.contains(&key) || matches!(key, SortKey::Property(id) if id.name() == ON_DISK)
}

/// Sorts whose first click puts the biggest, longest or newest first.
pub const DESCENDING: [SortKey; 6] = [
    SortKey::Modified,
    SortKey::Created,
    SortKey::Taken,
    SortKey::Size,
    SortKey::Dimensions,
    SortKey::Duration,
];

/// The order Glint's columns show in, whichever are chosen. The marks' three stand before the size.
pub const COLUMN_ORDER: [ColumnId; 11] = [
    ColumnId::Modified,
    ColumnId::Taken,
    ColumnId::Type,
    ColumnId::Dimensions,
    ColumnId::Duration,
    ColumnId::Artist,
    ColumnId::Album,
    ColumnId::Label,
    ColumnId::Tags,
    ColumnId::Comment,
    ColumnId::Size,
];

/// Chosen columns in their order (unknown ones left out): Glint's own order, or where an app offers every column
/// ([`Habits::all_columns`](crate::habits::Habits::all_columns)), the one they were put in. Takes the ids as text, as
/// settings hold them.
pub fn in_order<S: AsRef<str>>(columns: &[S]) -> Vec<ColumnId> {
    if habits().all_columns {
        let mut chosen = Vec::with_capacity(columns.len());
        for id in columns.iter().filter_map(|text| ColumnId::parse(text.as_ref())) {
            if !chosen.contains(&id) {
                chosen.push(id);
            }
        }
        return chosen;
    }
    COLUMN_ORDER
        .iter()
        .copied()
        .filter(|id| columns.iter().any(|c| c.as_ref() == id.as_str()))
        .collect()
}

/// The order in which every column but the properties is offered, and the place a column gets that joins others.
pub const USUAL_ORDER: [ColumnId; 16] = [
    ColumnId::Origin,
    ColumnId::Deleted,
    ColumnId::Modified,
    ColumnId::Created,
    ColumnId::Taken,
    ColumnId::Type,
    ColumnId::Dimensions,
    ColumnId::Duration,
    ColumnId::Artist,
    ColumnId::Album,
    ColumnId::Label,
    ColumnId::Tags,
    ColumnId::Comment,
    ColumnId::Size,
    ColumnId::Path,
    ColumnId::Sync,
];

/// What the Recycle Bin shows until it is given columns of its own, where an app offers every column.
pub const BIN_COLUMNS: [ColumnId; 4] = [ColumnId::Origin, ColumnId::Deleted, ColumnId::Type, ColumnId::Size];

/// What a search's results show until they are given columns of their own, where an app offers every column.
pub const RESULTS_COLUMNS: [ColumnId; 3] = [ColumnId::Path, ColumnId::Modified, ColumnId::Size];

/// Whether `id` says something in the Recycle Bin (`bin`), or outside it: only there does an item have a place and a
/// time it was deleted, and the time stands where the change stood.
#[must_use]
pub fn belongs(id: ColumnId, bin: bool) -> bool {
    match id {
        ColumnId::Origin | ColumnId::Deleted => bin,
        ColumnId::Modified => !bin,
        _ => true,
    }
}

/// The columns offered in the Recycle Bin (`bin`) or outside it, but for the properties: Glint's, or where an app offers
/// every column, all that [belong](belongs) there.
#[must_use]
pub fn offered(bin: bool) -> Vec<ColumnId> {
    if habits().all_columns {
        USUAL_ORDER.into_iter().filter(|id| belongs(*id, bin)).collect()
    } else {
        COLUMN_ORDER.to_vec()
    }
}

/// `columns` with `id` put before `before`, or behind them all.
#[must_use]
pub fn moved(columns: &[ColumnId], id: ColumnId, before: Option<ColumnId>) -> Vec<ColumnId> {
    if before == Some(id) || !columns.contains(&id) {
        return columns.to_vec();
    }
    let mut columns: Vec<ColumnId> = columns.iter().copied().filter(|one| *one != id).collect();
    let at = before.and_then(|before| columns.iter().position(|one| *one == before));
    columns.insert(at.unwrap_or(columns.len()), id);
    columns
}

/// `columns` with `id` shown or not. The others keep the order they were put in. The new one stands before the first of
/// them that usually comes after it, and a property behind them all.
#[must_use]
pub fn switched(columns: &[ColumnId], id: ColumnId, on: bool) -> Vec<ColumnId> {
    let mut columns: Vec<ColumnId> = columns.iter().copied().filter(|one| *one != id).collect();
    if on {
        let place = |id: ColumnId| USUAL_ORDER.iter().position(|one| *one == id);
        let at = place(id).and_then(|own| {
            let later = |one: &ColumnId| place(*one).is_some_and(|other| other > own);
            columns.iter().position(later)
        });
        // What an item takes up on the drive stands beside its size.
        let beside = columns.iter().position(|one| *one == ColumnId::Size);
        let beside = beside.filter(|_| id.as_str() == ON_DISK).map(|at| at + 1);
        columns.insert(beside.or(at).unwrap_or(columns.len()), id);
    }
    columns
}

/// Kinds of folder, each with the columns (and sort) it opens with until it's given its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FolderKind {
    /// Any folder not matched by another kind.
    General,
    /// A folder mostly of pictures.
    Pictures,
    /// A folder mostly of videos.
    Videos,
    /// A folder mostly of songs.
    Music,
    /// The Downloads folder.
    Downloads,
    /// The Recent files page.
    Recent,
    /// The gallery of photos and videos.
    Gallery,
}

/// What a kind of folder opens with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindDef {
    /// The kind's name, translated by the window.
    pub label: &'static str,
    /// The columns shown, in order.
    pub columns: &'static [ColumnId],
    /// The sort the kind opens with, or `None` for the default sort.
    pub sort: Option<Sort>,
    /// The view the kind opens in, or `None` for the default view.
    pub view: Option<ViewMode>,
}

const NEWEST_FIRST: Option<Sort> = Some(Sort {
    key: SortKey::Modified,
    desc: true,
});

/// Every kind's definition. Use `FolderKind::def` to look one up.
pub static KINDS: [(FolderKind, KindDef); 7] = [
    (
        FolderKind::General,
        KindDef {
            label: crate::english!("Any folder"),
            columns: &[ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Pictures,
        KindDef {
            label: crate::english!("Pictures"),
            columns: &[ColumnId::Taken, ColumnId::Dimensions, ColumnId::Type, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Videos,
        KindDef {
            label: crate::english!("Videos"),
            columns: &[
                ColumnId::Modified,
                ColumnId::Duration,
                ColumnId::Dimensions,
                ColumnId::Size,
            ],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Music,
        KindDef {
            label: crate::english!("Music"),
            columns: &[ColumnId::Artist, ColumnId::Album, ColumnId::Duration, ColumnId::Size],
            sort: None,
            view: None,
        },
    ),
    (
        FolderKind::Downloads,
        KindDef {
            label: crate::english!("Downloads"),
            columns: &[ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: None,
        },
    ),
    (
        FolderKind::Recent,
        KindDef {
            label: crate::english!("Recent"),
            columns: &[ColumnId::Modified, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: None,
        },
    ),
    (
        FolderKind::Gallery,
        KindDef {
            label: crate::english!("Gallery"),
            columns: &[ColumnId::Modified, ColumnId::Dimensions, ColumnId::Size],
            sort: NEWEST_FIRST,
            view: Some(ViewMode::Grid),
        },
    ),
];

impl FolderKind {
    /// This kind's definition (`KINDS[kind]`).
    #[must_use]
    pub fn def(self) -> &'static KindDef {
        // Every kind has a row, in discriminant order.
        &KINDS[self as usize].1
    }

    /// Whether what is in it is better told apart by pictures than by names: photos, videos, and albums by their
    /// covers.
    #[must_use]
    pub fn suits_tiles(self) -> bool {
        matches!(self, Self::Pictures | Self::Videos | Self::Music)
    }

    /// Whether what is in it has shapes of its own to stand side by side in: photos and videos.
    #[must_use]
    pub fn suits_photos(self) -> bool {
        matches!(self, Self::Pictures | Self::Videos)
    }
}

/// Places that decide a folder's kind by where they are (the `place` argument of `folder_kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderPlace {
    /// The Recent files page.
    Recent,
    /// The gallery of photos and videos.
    Gallery,
    /// The Downloads folder.
    Downloads,
}

/// What kind of folder a listing is: Recent and Downloads by where they are, else by what's in it: mostly
/// pictures, videos or songs (at least five files, three in five of them of one kind), or any.
#[must_use]
#[cfg(test)]
pub fn folder_kind(entries: &[FileEntry], place: Option<FolderPlace>) -> FolderKind {
    folder_kind_of(entries, place)
}

/// `folder_kind` of any run of entries: all of a folder's, or an even sample of a big one's (the shares decide,
/// and a sample has the same shares). What is in an archive or on a phone makes no kind of its own, as what the columns
/// of one show is read from files on a disk alone.
pub fn folder_kind_of<'a>(entries: impl IntoIterator<Item = &'a FileEntry>, place: Option<FolderPlace>) -> FolderKind {
    if let Some(place) = place {
        return match place {
            FolderPlace::Recent => FolderKind::Recent,
            FolderPlace::Gallery => FolderKind::Gallery,
            FolderPlace::Downloads => FolderKind::Downloads,
        };
    }
    let mut files = 0usize;
    let (mut pictures, mut videos, mut music) = (0usize, 0usize, 0usize);
    for e in entries {
        if e.dir || is_off_disk(e) {
            continue;
        }
        files += 1;
        let group = type_group(e);
        if *group == TYPE_GROUPS.images {
            pictures += 1;
        } else if *group == TYPE_GROUPS.video {
            videos += 1;
        } else if *group == TYPE_GROUPS.audio {
            music += 1;
        }
    }
    if files < 5 {
        return FolderKind::General;
    }
    // The first of the highest count wins a tie.
    let mut best = (FolderKind::Pictures, pictures);
    for next in [(FolderKind::Videos, videos), (FolderKind::Music, music)] {
        if next.1 > best.1 {
            best = next;
        }
    }
    let (kind, count) = best;
    let files = nearest_f64(files);
    // Photos and videos together (a phone's camera folder): the kind there's more of.
    let media = nearest_f64(pictures + videos);
    if matches!(kind, FolderKind::Pictures | FolderKind::Videos) && media >= files * 0.6 {
        return if pictures >= videos {
            FolderKind::Pictures
        } else {
            FolderKind::Videos
        };
    }
    if nearest_f64(count) >= files * 0.6 {
        kind
    } else {
        FolderKind::General
    }
}

/// Where a column is left out as the list narrows: the date goes sooner among items from many folders.
fn drop_of(id: ColumnId, located: bool) -> Option<DropAt> {
    if located && id == ColumnId::Modified {
        Some(DropAt::Md)
    } else {
        id.def().drop
    }
}

/// One track of the row's grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridTrack {
    /// The name: takes what's left (`minmax(0, 1fr)`).
    Name,
    /// Where each item is, in a list of items from many folders (`minmax(0, 0.9fr)`).
    Where,
    /// A column, as wide as its draggable width.
    Column(ColumnId),
}

/// The row's grid as data, for each width of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GridTracks {
    /// As wide as it is.
    pub full: Vec<GridTrack>,
    /// Narrow (under 42rem).
    pub md: Vec<GridTrack>,
    /// In a narrow pane (under 19rem).
    pub sm: Vec<GridTrack>,
}

/// The row's grid: the name, where each item is (in a list of items from many folders), then the columns;
/// as wide as it is, narrow (under 42rem) and in a narrow pane (under 19rem).
#[must_use]
pub fn grid_tracks(columns: &[ColumnId], located: bool) -> GridTracks {
    let start = || {
        let mut tracks = vec![GridTrack::Name];
        if located {
            tracks.push(GridTrack::Where);
        }
        tracks
    };
    let with = |keep: &dyn Fn(ColumnId) -> bool| {
        let mut tracks = start();
        tracks.extend(columns.iter().copied().filter(|&id| keep(id)).map(GridTrack::Column));
        tracks
    };
    GridTracks {
        full: with(&|_| true),
        md: with(&|id| drop_of(id, located) != Some(DropAt::Md)),
        sm: with(&|id| drop_of(id, located).is_none()),
    }
}

/// A song's or a video's length: "3:05", "1:02:03".
#[must_use]
pub fn clock_time(seconds: f64) -> String {
    let seconds = crate::num::saturating_u64(seconds.round());
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, attr, with_details};
    use crate::props::PropId;

    /// `named(...)` of the check file: files of size 1 in `D:/music`.
    fn named(names: &[&str]) -> Vec<FileEntry> {
        names
            .iter()
            .map(|name| {
                with_details(
                    RawEntry {
                        name: (*name).into(),
                        dir: false,
                        size: 1,
                        modified: 0,
                        attrs: 0,
                        ..RawEntry::default()
                    },
                    "D:/music",
                )
            })
            .collect()
    }

    // Folder kinds, columns, grid and clock
    #[test]
    fn a_column_is_moved_before_another_or_behind_them_all() {
        let columns = [ColumnId::Modified, ColumnId::Type, ColumnId::Size];
        let to = |id, before| moved(&columns, id, before);
        assert_eq!(
            to(ColumnId::Size, Some(ColumnId::Modified)),
            [ColumnId::Size, ColumnId::Modified, ColumnId::Type]
        );
        assert_eq!(
            to(ColumnId::Modified, None),
            [ColumnId::Type, ColumnId::Size, ColumnId::Modified]
        );
        assert_eq!(to(ColumnId::Type, Some(ColumnId::Type)), columns);
        assert_eq!(to(ColumnId::Label, None), columns, "one that isn't shown");
    }

    #[test]
    fn the_bin_alone_offers_where_and_when_an_item_was_deleted() {
        assert!(belongs(ColumnId::Origin, true) && belongs(ColumnId::Deleted, true));
        assert!(!belongs(ColumnId::Origin, false) && !belongs(ColumnId::Deleted, false));
        assert!(belongs(ColumnId::Modified, false) && !belongs(ColumnId::Modified, true));
        assert!(BIN_COLUMNS.iter().all(|id| belongs(*id, true)));
        assert!(RESULTS_COLUMNS.iter().all(|id| belongs(*id, false)));
    }

    #[test]
    fn folder_kind_by_what_is_in_it() {
        assert_eq!(
            folder_kind(&named(&["a.jpg", "b.jpg", "c.png", "d.heic", "e.txt"]), None),
            FolderKind::Pictures
        );
        assert_eq!(
            folder_kind(&named(&["a.mp4", "b.mov", "c.mkv", "d.jpg", "e.txt"]), None),
            FolderKind::Videos
        );
        assert_eq!(
            folder_kind(&named(&["a.mp3", "b.flac", "c.m4a", "d.mp3", "cover.jpg"]), None),
            FolderKind::Music
        );
        assert_eq!(
            folder_kind(&named(&["a.jpg", "b.jpg", "c.txt", "d.txt", "e.txt"]), None),
            FolderKind::General
        );
        // "too few to tell"
        assert_eq!(folder_kind(&named(&["a.jpg", "b.jpg"]), None), FolderKind::General);
        assert_eq!(
            folder_kind(&named(&["a.jpg"]), Some(FolderPlace::Recent)),
            FolderKind::Recent
        );
    }

    /// The columns of a folder of photos would stay empty there: when a photo was taken is read from its file.
    #[test]
    fn what_is_on_a_phone_or_in_an_archive_makes_no_kind_of_its_own() {
        for mark in [attr::ON_DEVICE, attr::IN_ARCHIVE] {
            let mut photos = named(&["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg"]);
            assert_eq!(folder_kind(&photos, None), FolderKind::Pictures);
            for photo in &mut photos {
                photo.attrs |= mark;
            }
            assert_eq!(folder_kind(&photos, None), FolderKind::General);
        }
    }

    #[test]
    fn an_even_sample_of_a_folder_says_the_same_kind() {
        // A thousand items, four in five of them photos: mostly pictures, whichever of them are looked at.
        let names: Vec<String> = (0..1000)
            .map(|i| {
                if i % 5 == 0 {
                    format!("note{i}.txt")
                } else {
                    format!("photo{i}.jpg")
                }
            })
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let all = named(&names);
        assert_eq!(folder_kind(&all, None), FolderKind::Pictures);
        assert_eq!(folder_kind_of(all.iter().step_by(7), None), FolderKind::Pictures);
        assert_eq!(folder_kind_of(all.iter().step_by(64), None), FolderKind::Pictures);
        // Where the folder is still decides first.
        assert_eq!(
            folder_kind_of(all.iter().step_by(7), Some(FolderPlace::Downloads)),
            FolderKind::Downloads
        );
    }

    #[test]
    fn glint_keeps_its_fixed_order() {
        let _lock = crate::habits::HABITS_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(
            in_order(&["created", "size", "System.Author", "type", "modified"]),
            vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            "what Glint doesn't offer isn't shown"
        );
        assert_eq!(
            in_order(&["size", "type", "bogus", "modified"]),
            vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size]
        );
    }

    #[test]
    fn every_column_is_read_back_from_its_text() {
        let author = ColumnId::Property(PropId::new("System.Author").expect("a property"));
        for id in COLUMNS.iter().map(|(id, _)| *id).chain([author]) {
            assert_eq!(ColumnId::parse(id.as_str()), Some(id));
            let kept = serde_json::to_string(&id).expect("it is written");
            assert_eq!(kept, format!("\"{}\"", id.as_str()));
            assert_eq!(serde_json::from_str::<ColumnId>(&kept).ok(), Some(id));
        }
        assert_eq!(author.as_str(), "System.Author");
        assert_eq!(
            ColumnId::parse("bogus"),
            None,
            "a word without a dot is a column of another version"
        );
        assert!(serde_json::from_str::<ColumnId>("\"bogus\"").is_err());
    }

    #[test]
    fn files_names_become_our_columns() {
        for (name, id) in [
            ("System.DateModified", ColumnId::Modified),
            ("System.ItemTypeText", ColumnId::Type),
            ("System.Size", ColumnId::Size),
            ("System.DateCreated", ColumnId::Created),
            ("System.ItemPathDisplay", ColumnId::Path),
            ("System.Recycle.DeletedFrom", ColumnId::Origin),
            ("System.Recycle.DateDeleted", ColumnId::Deleted),
            ("System.StorageProviderUIStatus", ColumnId::Sync),
            ("System.Photo.DateTaken", ColumnId::Taken),
            ("System.Image.Dimensions", ColumnId::Dimensions),
            ("System.Media.Duration", ColumnId::Duration),
            ("System.Music.Artist", ColumnId::Artist),
            ("System.Music.AlbumTitle", ColumnId::Album),
            ("Files.Tags", ColumnId::Label),
            // Windows doesn't mind the case.
            ("system.size", ColumnId::Size),
        ] {
            assert_eq!(ColumnId::of_windows(name), Some(id), "{name}");
            assert_eq!(
                ColumnId::parse(name),
                Some(id),
                "{name}: never a second time as a property"
            );
        }
        let author = PropId::new("System.Author").map(ColumnId::Property);
        assert_eq!(ColumnId::of_windows("System.Author"), author);
        assert_eq!(ColumnId::of_windows("System/Author"), None);
        assert_eq!(ColumnId::own_of_windows("system.size"), Some(ColumnId::Size));
        assert_eq!(ColumnId::own_of_windows("System.Author"), None);
    }

    /// Lists offer every column until this is dropped. Whoever sets it holds the lock.
    struct AllColumns(#[expect(dead_code, reason = "held")] std::sync::MutexGuard<'static, ()>);

    impl AllColumns {
        fn new() -> Self {
            let lock = crate::habits::HABITS_LOCK
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::habits::set_habits(crate::habits::Habits {
                all_columns: true,
                ..crate::habits::Habits::GLINT
            });
            Self(lock)
        }
    }

    impl Drop for AllColumns {
        fn drop(&mut self) {
            crate::habits::set_habits(crate::habits::Habits::GLINT);
        }
    }

    #[test]
    fn a_column_that_joins_others_stands_where_it_usually_does() {
        use ColumnId::{Created, Modified, Size, Type};
        let author = ColumnId::Property(PropId::new("System.Author").expect("a property"));
        assert_eq!(
            switched(&[Modified, Type, Size], Created, true),
            [Modified, Created, Type, Size]
        );
        assert_eq!(
            switched(&[Size, Modified], Type, true),
            [Type, Size, Modified],
            "the order chosen stays"
        );
        assert_eq!(switched(&[Modified, Size], author, true), [Modified, Size, author]);
        assert_eq!(switched(&[Modified, Size], Modified, true), [Modified, Size], "once");
        assert_eq!(switched(&[Modified, Size], Modified, false), [Size]);
        for (id, _) in &COLUMNS {
            assert!(USUAL_ORDER.contains(id), "{id:?}");
        }
    }

    #[test]
    fn chosen_order_is_kept_with_all_columns() {
        let _all = AllColumns::new();
        assert_eq!(
            in_order(&["size", "System.Author", "bogus", "modified", "size", "created"]),
            vec![
                ColumnId::Size,
                ColumnId::Property(PropId::new("System.Author").expect("a property")),
                ColumnId::Modified,
                ColumnId::Created,
            ]
        );
    }

    #[test]
    fn grid_tracks_drop_columns_as_the_list_narrows() {
        use GridTrack::{Column, Name, Where};
        let plain = grid_tracks(&[ColumnId::Modified, ColumnId::Type, ColumnId::Size], false);
        assert_eq!(
            plain.full,
            vec![
                Name,
                Column(ColumnId::Modified),
                Column(ColumnId::Type),
                Column(ColumnId::Size)
            ]
        );
        assert_eq!(plain.md, vec![Name, Column(ColumnId::Modified), Column(ColumnId::Size)]);
        assert_eq!(plain.sm, vec![Name, Column(ColumnId::Size)]);
        let found = grid_tracks(&[ColumnId::Modified, ColumnId::Size], true);
        assert_eq!(
            found.full,
            vec![Name, Where, Column(ColumnId::Modified), Column(ColumnId::Size)]
        );
        // The date goes sooner among items from many folders.
        assert_eq!(found.md, vec![Name, Where, Column(ColumnId::Size)]);
    }

    #[test]
    fn a_column_drops_out_at_its_width() {
        assert_eq!(drop_of(ColumnId::Modified, true), Some(DropAt::Md));
        assert_eq!(drop_of(ColumnId::Modified, false), Some(DropAt::Sm));
        assert_eq!(drop_of(ColumnId::Size, false), None);
    }

    #[test]
    fn clock_time_shows_minutes_or_hours() {
        assert_eq!(clock_time(185.0), "3:05");
        assert_eq!(clock_time(3723.0), "1:02:03");
        assert_eq!(clock_time(59.5), "1:00", "half a second rounds up");
    }

    #[test]
    fn tables_line_up_with_their_ids() {
        for (id, def) in &COLUMNS {
            assert_eq!(id.def(), *def);
            assert_eq!(COLUMNS.iter().filter(|(other, _)| other == id).count(), 1);
        }
        for (i, (kind, def)) in KINDS.iter().enumerate() {
            assert_eq!(*kind as usize, i);
            assert_eq!(kind.def(), def);
        }
        assert_eq!(FolderKind::Gallery.def().view, Some(ViewMode::Grid));
    }

    #[test]
    fn what_an_item_takes_on_the_drive_stands_beside_its_size() {
        use ColumnId::{Modified, Size, Type};
        let taken = ColumnId::parse(ON_DISK).expect("a column");
        assert_eq!(
            switched(&[Size, Modified, Type], taken, true),
            [Size, taken, Modified, Type]
        );
        // Without a size it is one property like another.
        assert_eq!(switched(&[Modified, Type], taken, true), [Modified, Type, taken]);
        assert_eq!(switched(&[Size, taken, Modified], taken, false), [Size, Modified]);
        // It is a number, whose first click puts the biggest first.
        assert!(taken.def().end && starts_descending(taken.def().sort));
        let author = ColumnId::parse("System.Author").expect("a column");
        assert!(!author.def().end && !starts_descending(author.def().sort));
    }
}
