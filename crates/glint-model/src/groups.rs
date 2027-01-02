//! Group by: the groups a folder's items fall into, and their headers, as File Explorer's Group by shows them:
//! headers over the rows.
//!
//! The group labels are plain English here. The UI layer translates them when it draws the header.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::Path;

use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};

use crate::columns::{ColumnId, MARK_SORTS, MEDIA_SORTS};
use crate::entries::{FileEntry, MarkReads, Reads};
use crate::file_types::{TYPE_GROUPS, kind_of, type_label};
use crate::marks::{Marks, shown};
use columns::{Columns, Key};

mod columns;

/// What a folder's (or a search's) items are grouped by, as File Explorer's Group by: headers over the rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GroupBy {
    /// No headers.
    #[default]
    None,
    /// By the disk-usage map's color groups, folders first.
    Kind,
    /// By how long ago the item was modified.
    Date,
    /// By size band, with folders by their calculated size when it is known.
    Size,
    /// By the type name that the Type column shows.
    Type,
    /// By label, in the labels' order, *No label* last. One nameless group until the rows' marks
    /// are handed in (`group_order_marked`).
    Label,
    /// By the first letter of the name.
    Name,
    /// By what a column says, for a column that has no grouping above. [`GroupBy::of`] makes it.
    Column(ColumnId),
}

/// The groupings of their own, by the words they are saved as.
const SAVED: [(&str, GroupBy); 7] = [
    ("none", GroupBy::None),
    ("kind", GroupBy::Kind),
    ("date", GroupBy::Date),
    ("size", GroupBy::Size),
    ("type", GroupBy::Type),
    ("label", GroupBy::Label),
    ("name", GroupBy::Name),
];

impl GroupBy {
    /// The grouping by column `id`. `None` for one that has something else for nearly every item.
    #[must_use]
    pub fn of(id: ColumnId) -> Option<Self> {
        match id {
            // In the Recycle Bin the date an item was changed is the one it was deleted on.
            ColumnId::Modified | ColumnId::Deleted => Some(Self::Date),
            ColumnId::Type => Some(Self::Type),
            ColumnId::Size => Some(Self::Size),
            ColumnId::Label => Some(Self::Label),
            ColumnId::Comment => None,
            _ => Some(Self::Column(id)),
        }
    }

    /// Whether it goes by labels or tags.
    #[must_use]
    pub fn reads_marks(self) -> bool {
        match self {
            Self::Label => true,
            Self::Column(id) => MARK_SORTS.contains(&id.def().sort),
            _ => false,
        }
    }

    /// Whether it goes by what photos, videos and songs say of themselves.
    #[must_use]
    pub fn reads_media(self) -> bool {
        matches!(self, Self::Column(id) if MEDIA_SORTS.contains(&id.def().sort))
    }

    /// Whether what it goes by hasn't been read. The rows are one nameless group then.
    fn waits(self, reads: &Reads<'_, '_>) -> bool {
        (self.reads_marks() && reads.marks.is_none())
            || (self.reads_media() && reads.facts_of.is_none())
            || (matches!(self, Self::Column(ColumnId::Property(_))) && reads.props.is_none())
    }
}

impl serde::Serialize for GroupBy {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let word = SAVED.iter().find(|(_, by)| by == self).map(|(word, _)| *word);
        serializer.serialize_str(match self {
            Self::Column(id) => id.as_str(),
            _ => word.unwrap_or("none"),
        })
    }
}

impl<'de> serde::Deserialize<'de> for GroupBy {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <String as serde::Deserialize>::deserialize(deserializer)?;
        let own = SAVED.iter().find(|(word, _)| *word == text).map(|(_, by)| *by);
        own.or_else(|| ColumnId::parse(&text).and_then(Self::of))
            .ok_or_else(|| serde::de::Error::custom("not a grouping"))
    }
}

/// How long a stretch of time one group by a date is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateUnit {
    /// Today, yesterday, this week and so on, then a group for each year.
    #[default]
    Year,
    /// The same up to last month, then a group for each month.
    Month,
    /// A group for each day.
    Day,
}

impl DateUnit {
    /// The next shorter stretch, and after the shortest the longest again.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Year => Self::Month,
            Self::Month => Self::Day,
            Self::Day => Self::Year,
        }
    }
}

/// How a list is grouped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grouping {
    /// What it is grouped by.
    pub by: GroupBy,
    /// How long a stretch each group is, for a grouping by a date.
    pub unit: DateUnit,
    /// The groups from the last to the first (`true`), from the first to the last, or as they usually stand: dates from
    /// the newest on, and all others from the first. The items in each keep their order.
    pub desc: Option<bool>,
}

impl From<GroupBy> for Grouping {
    fn from(by: GroupBy) -> Self {
        Self { by, ..Self::default() }
    }
}

/// One choice of the Group by menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupByOption {
    /// The grouping the choice applies.
    pub by: GroupBy,
    /// The choice's name in English, which the window translates.
    pub label: &'static str,
}

/// The Group by menu's choices, in order.
pub const GROUP_BYS: [GroupByOption; 6] = [
    GroupByOption {
        by: GroupBy::None,
        label: crate::english!("Nothing"),
    },
    GroupByOption {
        by: GroupBy::Kind,
        label: crate::english!("Kind"),
    },
    GroupByOption {
        by: GroupBy::Date,
        label: crate::english!("Date modified"),
    },
    GroupByOption {
        by: GroupBy::Size,
        label: crate::english!("Size"),
    },
    GroupByOption {
        by: GroupBy::Type,
        label: crate::english!("Type"),
    },
    GroupByOption {
        by: GroupBy::Label,
        label: crate::english!("Label"),
    },
];

/// The rank of the group for what has nothing to go by. It is the last one either way round.
const NOTHING: i64 = i64::MAX;

/// A group's place among the others and its header.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    /// The group's place among the others, lowest first.
    pub rank: i64,
    /// The header text. Fixed English text is translated when it is shown.
    pub label: Cow<'static, str>,
    /// How it stands among groups of the same rank.
    order: Order,
    /// What says more than the label: a folder's whole path.
    hint: Option<String>,
    /// Its rank is lower the later its time is.
    newest_first: bool,
}

/// How groups of one rank stand among each other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Order {
    /// By their labels.
    #[default]
    Rank,
    /// By a text's sort key, or a letter's or a path's as names stand.
    Text(Vec<u8>),
}

impl Group {
    /// How it stands against `other`, or, with `turned`, the other way round. Folders that aren't measured stand before
    /// the groups `by` size either way, as in Files.
    fn compare(&self, other: &Self, by: GroupBy, turned: bool) -> Ordering {
        let end = |group: &Self| match group.rank {
            NOTHING => 1,
            rank if rank < 0 && by == GroupBy::Size => -1,
            _ => 0,
        };
        end(self).cmp(&end(other)).then_with(|| {
            let by = self
                .rank
                .cmp(&other.rank)
                .then_with(|| match (&self.order, &other.order) {
                    (Order::Text(a), Order::Text(b)) => a.cmp(b),
                    _ => Ordering::Equal,
                });
            let by = by.then_with(|| js_label_order(&self.label, &other.label));
            if turned { by.reverse() } else { by }
        })
    }
}

fn group(rank: i64, label: &'static str) -> Group {
    Group {
        rank,
        label: Cow::Borrowed(label),
        ..Group::default()
    }
}

impl Group {
    /// Its header as the interface says it: a fixed name ("Today", "Folders") in the interface's language, a
    /// name made from the files (a type, a label's own name) as it is.
    fn said(&self) -> String {
        match &self.label {
            Cow::Borrowed(fixed) => crate::i18n::translate(crate::i18n::current(), fixed).to_string(),
            Cow::Owned(made) => made.clone(),
        }
    }
}

/// The Kind groups in the order the disk-usage map lists them.
fn kind_order() -> [&'static str; 12] {
    let g = &TYPE_GROUPS;
    [
        g.images.name,
        g.video.name,
        g.audio.name,
        g.archives.name,
        g.documents.name,
        g.code.name,
        g.programs.name,
        g.system.name,
        g.disks.name,
        g.data.name,
        g.fonts.name,
        g.other.name,
    ]
}

/// A folder's size for Size grouping: `None` when it isn't known (yet).
pub type SizeOf<'a> = dyn Fn(&FileEntry) -> Option<u64> + 'a;

/// Local midnight of a day, in ms (a midnight that doesn't exist that day, as in a DST gap, becomes 1 am, as
/// JavaScript's Date does).
fn local_midnight(year: i32, month: u32, day: u32) -> Option<i64> {
    let at = |hour| Local.with_ymd_and_hms(year, month, day, hour, 0, 0);
    let time = at(0).earliest().or_else(|| at(1).earliest())?;
    Some(time.timestamp_millis())
}

/// Local midnight of `date`, as `local_midnight` gives it.
fn midnight_of(date: NaiveDate) -> Option<i64> {
    local_midnight(date.year(), date.month(), date.day())
}

/// The local day that `t` is in.
fn local_day(t: i64) -> Option<NaiveDate> {
    Some(Local.timestamp_millis_opt(t).earliest()?.date_naive())
}

/// The edges of the date groups for a "now": made once per grouping, not once per row. Each edge is a local
/// midnight found in the calendar, so a daylight-saving day, 23 or 25 hours long, does not shift them.
struct DateBounds {
    start: i64,
    tomorrow: i64,
    yesterday: i64,
    week_start: i64,
    last_week_start: i64,
    month_start: i64,
    last_month: i64,
    year_start: i64,
    year: i32,
}

impl DateBounds {
    fn new(now: i64) -> Option<DateBounds> {
        let today = Local.timestamp_millis_opt(now).earliest()?;
        let date = today.date_naive();
        let (year, month, day) = (today.year(), today.month(), today.day());
        let start = local_midnight(year, month, day)?;
        // Monday starts the week; `num_days_from_sunday` is JavaScript's getDay().
        let monday = date.checked_sub_days(Days::new(u64::from((today.weekday().num_days_from_sunday() + 6) % 7)))?;
        let (last_year, last) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
        Some(DateBounds {
            start,
            tomorrow: midnight_of(date.succ_opt()?)?,
            yesterday: midnight_of(date.pred_opt()?)?,
            week_start: midnight_of(monday)?,
            last_week_start: midnight_of(monday.checked_sub_days(Days::new(7))?)?,
            month_start: local_midnight(year, month, 1)?,
            last_month: local_midnight(last_year, last, 1)?,
            year_start: local_midnight(year, 1, 1)?,
            year,
        })
    }

    /// Where the group of `t` stands among those of `unit`, the newest first. `None` for a time chrono can't place.
    fn rank(&self, t: i64, unit: DateUnit) -> Option<i64> {
        if unit == DateUnit::Day {
            let day = |t| Some(i64::from(local_day(t)?.num_days_from_ce()));
            return Some(day(self.start)? - day(t)?);
        }
        if unit == DateUnit::Month && t < self.last_month {
            let month = |t| local_day(t).map(|day| i64::from(day.year()) * 12 + i64::from(day.month()));
            return Some(7 + month(self.start)? - month(t)?);
        }
        let group = self.group(t);
        (group.rank != NOTHING).then_some(group.rank)
    }

    /// What stands over the group of `rank`, which `t` is in.
    fn head(&self, rank: i64, t: i64, unit: DateUnit) -> Cow<'static, str> {
        let language = crate::i18n::current();
        match unit {
            DateUnit::Day if rank == 0 => Cow::Borrowed(crate::english!("Today")),
            DateUnit::Day if rank == 1 => Cow::Borrowed(crate::english!("Yesterday")),
            DateUnit::Day => Cow::Owned(crate::format::format_day_in_full(t, language)),
            DateUnit::Month if t < self.last_month => Cow::Owned(crate::format::format_month(t, language)),
            DateUnit::Month | DateUnit::Year => self.group(t).label,
        }
    }

    fn group(&self, t: i64) -> Group {
        Group {
            newest_first: true,
            ..self.stretch(t)
        }
    }

    fn stretch(&self, t: i64) -> Group {
        if t >= self.tomorrow {
            return group(0, crate::english!("Later"));
        }
        if t >= self.start {
            return group(1, crate::english!("Today"));
        }
        if t >= self.yesterday {
            return group(2, crate::english!("Yesterday"));
        }
        if t >= self.week_start {
            return group(3, crate::english!("Earlier this week"));
        }
        if t >= self.last_week_start {
            return group(4, crate::english!("Last week"));
        }
        if t >= self.month_start {
            return group(5, crate::english!("Earlier this month"));
        }
        if t >= self.last_month {
            return group(6, crate::english!("Last month"));
        }
        if t >= self.year_start {
            return group(7, crate::english!("Earlier this year"));
        }
        // A time chrono can't place is "Unknown".
        let Some(year) = Local.timestamp_millis_opt(t).earliest().map(|d| d.year()) else {
            return group(NOTHING, crate::english!("Unknown"));
        };
        Group {
            rank: 8 + i64::from(self.year) - i64::from(year),
            label: Cow::Owned(year.to_string()),
            ..Group::default()
        }
    }
}

fn size_group(size: u64) -> Group {
    if size == 0 {
        group(0, crate::english!("Empty"))
    } else if size < 16 << 10 {
        group(1, crate::english!("Tiny (under 16 KB)"))
    } else if size < 1 << 20 {
        group(2, crate::english!("Small (16 KB to 1 MB)"))
    } else if size < 128 << 20 {
        group(3, crate::english!("Medium (1 to 128 MB)"))
    } else if size < 1 << 30 {
        group(4, crate::english!("Large (128 MB to 1 GB)"))
    } else {
        group(5, crate::english!("Huge (over 1 GB)"))
    }
}

fn group_in(
    entry: &FileEntry,
    by: GroupBy,
    bounds: Option<&DateBounds>,
    size_of: Option<&SizeOf<'_>>,
    marks: Option<MarkReads<'_, '_>>,
) -> Group {
    match by {
        GroupBy::Kind => {
            if entry.dir {
                return group(-1, crate::english!("Folders"));
            }
            let name = kind_of(entry).group.name;
            let rank = kind_order()
                .iter()
                .position(|n| *n == name)
                .map_or(-1, |i| i64::try_from(i).unwrap_or(i64::MAX));
            group(rank, name)
        }
        GroupBy::Type => {
            if entry.dir {
                group(-1, crate::english!("Folders"))
            } else {
                Group {
                    rank: 0,
                    label: Cow::Owned(type_label(entry)),
                    ..Group::default()
                }
            }
        }
        GroupBy::Date => {
            if entry.modified == 0 {
                return group(NOTHING, crate::english!("Unknown"));
            }
            match bounds {
                Some(b) => b.group(entry.modified),
                None => group(NOTHING, crate::english!("Unknown")),
            }
        }
        GroupBy::Size => {
            // A folder's size is unknown (`None`) until it has been measured.
            let size = if entry.dir {
                match size_of.and_then(|f| f(entry)) {
                    Some(size) => size,
                    None => return group(-1, crate::english!("Folders")),
                }
            } else {
                entry.size
            };
            size_group(size)
        }
        // Without the marks, a label is one nameless group, as None is.
        GroupBy::Label if marks.is_some() => {
            let Some(m) = marks else { return group(0, "") };
            let none = Marks::default();
            let s = shown(m.labels, (m.of)(entry).unwrap_or(&none));
            match (s.label, s.place) {
                (Some(name), Some(at)) => Group {
                    rank: i64::try_from(at).unwrap_or(i64::MAX - 2),
                    label: Cow::Owned(name),
                    ..Group::default()
                },
                (Some(name), None) => Group {
                    rank: i64::try_from(m.labels.len()).unwrap_or(i64::MAX - 2),
                    label: Cow::Owned(name),
                    ..Group::default()
                },
                _ => Group {
                    rank: NOTHING,
                    label: Cow::Borrowed("No label"),
                    ..Group::default()
                },
            }
        }
        // `Columns` makes the groups of the last two.
        GroupBy::None | GroupBy::Label | GroupBy::Name | GroupBy::Column(_) => group(0, ""),
    }
}

/// The group `entry` falls in. `now` is when the grouping is made (Unix ms, for dates), `size_of` a folder's size.
#[must_use]
#[cfg(test)]
pub fn group_of(entry: &FileEntry, by: GroupBy, now: i64, size_of: Option<&SizeOf<'_>>) -> Group {
    let bounds = if by == GroupBy::Date {
        DateBounds::new(now)
    } else {
        None
    };
    group_in(entry, by, bounds.as_ref(), size_of, None)
}

/// A header: its label, how many items it has and their size, and where its first row is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupHeader {
    /// The header text, in the interface's language.
    pub label: String,
    /// The number of items in the group.
    pub count: usize,
    /// Their total size in bytes.
    pub size: u64,
    /// Index into `Grouped::rows` of the group's first row.
    pub first: usize,
    /// What its tooltip says: a folder's whole path, where the label is only its name.
    pub hint: Option<String>,
}

/// Rows grouped: the rows, ordered group by group (each group keeping its order), and the headers.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouped {
    /// The rows, ordered group by group.
    pub rows: Vec<FileEntry>,
    /// The group headers, in order.
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's index, or (as -1 - i) header i.
    pub lines: Vec<i32>,
    /// Each row's line.
    pub line_of: Vec<i32>,
}

/// JavaScript's `<` on strings compares UTF-16 code units, which differs from Rust's order for characters
/// beyond the Basic Multilingual Plane.
fn js_label_order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn line_number(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// `rows` (sorted) grouped `by`: group order first, the sort within each.
///
/// The `rows` are copies of the caller's entries. The list itself uses [`group_order_marked`], which copies nothing.
#[must_use]
#[cfg(test)]
pub fn group_rows(rows: &[FileEntry], by: GroupBy, now: i64, size_of: Option<&SizeOf<'_>>) -> Grouped {
    let GroupedOrder {
        order,
        headers,
        lines,
        line_of,
    } = group_order_marked(rows, by.into(), now, size_of, Reads::default());
    Grouped {
        rows: order.iter().filter_map(|&at| rows.get(at).cloned()).collect(),
        headers,
        lines,
        line_of,
    }
}

/// Rows grouped as an order. `order` holds indexes into the rows, so a list of thousands is grouped without
/// copying an entry.
#[derive(Debug)]
pub struct GroupedOrder {
    /// The rows' indexes, ordered group by group.
    pub order: Vec<usize>,
    /// The group headers, in order.
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's place in `order`, or (as -1 - i) header i.
    pub lines: Vec<i32>,
    /// Each row's line, by its place in `order`.
    pub line_of: Vec<i32>,
}

/// The rows of one group, as their indexes and their total size.
struct Bucket {
    group: Group,
    indices: Vec<usize>,
    size: u64,
}

/// What `group_order_marked` keeps between rows, so each label is made once.
#[derive(Default)]
struct GroupLabels<'a> {
    /// Type labels by extension: 100k `.jpg` rows format their label once.
    types: HashMap<&'a str, Cow<'static, str>>,
    /// Prior-year labels: older-year dates don't reallocate `year.to_string()` per row.
    years: HashMap<i32, Cow<'static, str>>,
}

/// One group holding every row, in order: the list when nothing is grouped.
fn ungrouped_order<E: std::borrow::Borrow<FileEntry>>(rows: &[E], size_of: Option<&SizeOf<'_>>) -> GroupedOrder {
    if rows.is_empty() {
        return GroupedOrder {
            order: Vec::new(),
            headers: Vec::new(),
            lines: Vec::new(),
            line_of: Vec::new(),
        };
    }
    let mut total_size = 0u64;
    let mut order = Vec::with_capacity(rows.len());
    let mut lines = Vec::with_capacity(rows.len() + 1);
    let mut line_of = Vec::with_capacity(rows.len());
    lines.push(-1);
    for (i, entry) in rows.iter().enumerate() {
        let entry = entry.borrow();
        total_size += if entry.dir {
            size_of.and_then(|f| f(entry)).unwrap_or(0)
        } else {
            entry.size
        };
        line_of.push(line_number(lines.len()));
        lines.push(line_number(i));
        order.push(i);
    }
    GroupedOrder {
        order,
        headers: vec![GroupHeader {
            label: String::new(),
            count: rows.len(),
            size: total_size,
            first: 0,
            hint: None,
        }],
        lines,
        line_of,
    }
}

/// A file's group by its type, through the labels already made.
fn type_group<'a>(entry: &'a FileEntry, labels: &mut GroupLabels<'a>) -> Group {
    // Without an extension the label depends on the whole name (".env", "LICENSE"), so the name is the key.
    let ext = entry.ext();
    let key = if ext.is_empty() { entry.lower.as_str() } else { ext };
    let label = if let Some(cached) = labels.types.get(key) {
        cached.clone()
    } else {
        let made: Cow<'static, str> = Cow::Owned(type_label(entry));
        labels.types.insert(key, made.clone());
        made
    };
    Group {
        rank: 0,
        label,
        ..Group::default()
    }
}

/// An entry's group by its label: labels in the order the user keeps them, then those not kept, then none.
fn label_group(entry: &FileEntry, marks: MarkReads<'_, '_>) -> Group {
    let none = Marks::default();
    let (label, place) = crate::marks::shown_label(marks.labels, (marks.of)(entry).unwrap_or(&none));
    match (label, place) {
        (Some(name), Some(at)) => Group {
            rank: i64::try_from(at).unwrap_or(i64::MAX - 2),
            label: Cow::Owned(name.to_owned()),
            ..Group::default()
        },
        (Some(name), None) => Group {
            rank: i64::try_from(marks.labels.len()).unwrap_or(i64::MAX - 2),
            label: Cow::Owned(name.to_owned()),
            ..Group::default()
        },
        _ => Group {
            rank: NOTHING,
            label: Cow::Borrowed("No label"),
            ..Group::default()
        },
    }
}

/// An entry's group by its modified time, with a group per year before this one.
fn date_group(entry: &FileEntry, bounds: Option<&DateBounds>, labels: &mut GroupLabels<'_>) -> Group {
    let unknown = || group(NOTHING, crate::english!("Unknown"));
    if entry.modified == 0 {
        return unknown();
    }
    let Some(b) = bounds else {
        return unknown();
    };
    // Before the oldest special window (in January it reaches back into December) a row is only a year,
    // and the cached year label stands in for what `DateBounds` would say.
    if entry.modified >= b.last_month.min(b.year_start) {
        return b.group(entry.modified);
    }
    let Some(year) = Local.timestamp_millis_opt(entry.modified).earliest().map(|d| d.year()) else {
        return unknown();
    };
    let label = labels
        .years
        .entry(year)
        .or_insert_with(|| Cow::Owned(year.to_string()))
        .clone();
    Group {
        rank: 8 + i64::from(b.year) - i64::from(year),
        label,
        newest_first: true,
        ..Group::default()
    }
}

/// The buckets in group order, with the headers and lines of the list they make.
fn order_buckets(mut buckets: Vec<Bucket>, row_count: usize, grouping: Grouping) -> GroupedOrder {
    // One answer for all of them, so that they have one order.
    let newest_first = buckets.iter().any(|bucket| bucket.group.newest_first);
    let turned = grouping.desc.is_some_and(|desc| desc != newest_first);
    buckets.sort_by(|a, b| a.group.compare(&b.group, grouping.by, turned));

    let mut order: Vec<usize> = Vec::with_capacity(row_count);
    let mut headers: Vec<GroupHeader> = Vec::with_capacity(buckets.len());
    let mut lines: Vec<i32> = Vec::with_capacity(row_count + buckets.len());
    let mut line_of: Vec<i32> = vec![0; row_count];
    let mut current: Option<(Cow<'static, str>, Option<String>)> = None;

    for bucket in buckets {
        // Two folders of one name are two groups.
        let same = |(label, hint): &(Cow<'static, str>, Option<String>)| {
            *label == bucket.group.label && *hint == bucket.group.hint
        };
        if !current.as_ref().is_some_and(same) {
            let said = bucket.group.said();
            let hint = bucket.group.hint.clone();
            current = Some((bucket.group.label, bucket.group.hint));
            headers.push(GroupHeader {
                label: said,
                count: 0,
                size: 0,
                first: order.len(),
                hint,
            });
            lines.push(-line_number(headers.len()));
        }
        if let Some(header) = headers.last_mut() {
            header.count += bucket.indices.len();
            header.size += bucket.size;
        }
        for i in bucket.indices {
            let pos = order.len();
            if let Some(slot) = line_of.get_mut(pos) {
                *slot = line_number(lines.len());
            }
            lines.push(line_number(pos));
            order.push(i);
        }
    }
    GroupedOrder {
        order,
        headers,
        lines,
        line_of,
    }
}

/// `rows` (sorted, entries or references to them) grouped by `grouping`, as an order ([`GroupedOrder`]). `reads` gives
/// what an entry doesn't say itself: its label, the artist of a song. Until that is read the rows are one nameless
/// group.
pub fn group_order_marked<E: std::borrow::Borrow<FileEntry>>(
    rows: &[E],
    grouping: Grouping,
    now: i64,
    size_of: Option<&SizeOf<'_>>,
    reads: Reads<'_, '_>,
) -> GroupedOrder {
    let (by, marks) = (grouping.by, reads.marks);
    // Fast path: ungrouped (or what it goes by isn't read) keeps all rows in one bucket with no sort.
    if by == GroupBy::None || by.waits(&reads) {
        return ungrouped_order(rows, size_of);
    }

    let bounds = if matches!(by, GroupBy::Date | GroupBy::Column(_)) {
        DateBounds::new(now)
    } else {
        None
    };
    if let Some(columns) = Columns::new(grouping, bounds.as_ref(), reads) {
        return order_buckets(column_buckets(rows, &columns, size_of), rows.len(), grouping);
    }

    // Single-pass O(N) bucketing preserves intra-group order without sorting all N rows; only the K
    // unique group headers are sorted afterwards (O(K log K)).
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut by_key: HashMap<(i64, Cow<'static, str>), usize> = HashMap::new();
    let mut labels = GroupLabels::default();

    for (i, raw) in rows.iter().enumerate() {
        let entry = raw.borrow();
        let mut computed_dir_size: Option<Option<u64>> = None;
        let grp = match (by, marks) {
            (GroupBy::Type, _) if !entry.dir => type_group(entry, &mut labels),
            (GroupBy::Size, _) if entry.dir => {
                let measured = size_of.and_then(|f| f(entry));
                computed_dir_size = Some(measured);
                match measured {
                    Some(sz) => size_group(sz),
                    None => group(-1, crate::english!("Folders")),
                }
            }
            (GroupBy::Label, Some(m)) => label_group(entry, m),
            (GroupBy::Date, _) => date_group(entry, bounds.as_ref(), &mut labels),
            _ => group_in(entry, by, bounds.as_ref(), size_of, marks),
        };
        let entry_size = if entry.dir {
            match computed_dir_size {
                Some(measured) => measured.unwrap_or(0),
                None => size_of.and_then(|f| f(entry)).unwrap_or(0),
            }
        } else {
            entry.size
        };
        let bucket_idx = if let Some(&idx) = by_key.get(&(grp.rank, grp.label.clone())) {
            idx
        } else {
            let idx = buckets.len();
            by_key.insert((grp.rank, grp.label.clone()), idx);
            buckets.push(Bucket {
                group: grp,
                indices: Vec::new(),
                size: 0,
            });
            idx
        };
        let bucket = &mut buckets[bucket_idx];
        bucket.indices.push(i);
        bucket.size += entry_size;
    }

    order_buckets(buckets, rows.len(), grouping)
}

/// The rows in the groups of a column.
fn column_buckets<E: std::borrow::Borrow<FileEntry>>(
    rows: &[E],
    columns: &Columns<'_, '_>,
    size_of: Option<&SizeOf<'_>>,
) -> Vec<Bucket> {
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut by_key: HashMap<Key, usize> = HashMap::new();
    // Nearly every row of a listing is in the folder of the one before it.
    let mut last: Option<(&Path, usize)> = None;
    for (i, entry) in rows.iter().enumerate() {
        let entry = entry.borrow();
        let folder = columns.folder(entry);
        let at = match last {
            Some((path, at)) if folder.is_some_and(|folder| folder.as_os_str() == path.as_os_str()) => at,
            _ => {
                let key = columns.key(entry);
                *by_key.entry(key).or_insert_with_key(|key| {
                    buckets.push(Bucket {
                        group: columns.head(key, entry),
                        indices: Vec::new(),
                        size: 0,
                    });
                    buckets.len() - 1
                })
            }
        };
        last = folder.map(|folder| (folder, at));
        if let Some(bucket) = buckets.get_mut(at) {
            bucket.indices.push(i);
            bucket.size += if entry.dir {
                size_of.and_then(|of| of(entry)).unwrap_or(0)
            } else {
                entry.size
            };
        }
    }
    buckets
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::columns::COLUMNS;
    use crate::entries::{MediaFacts, RawEntry, with_details};
    use crate::props::{PropId, PropOrder, PropValue};

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 86_400_000;

    /// A file (or a folder, with a trailing `/`) with a modified time.
    fn entry(name: &str, modified: i64) -> FileEntry {
        let (name, dir) = name.strip_suffix('/').map_or((name, false), |n| (n, true));
        with_details(
            RawEntry {
                name: name.into(),
                dir,
                modified,
                ..RawEntry::default()
            },
            "C:\\x",
        )
    }

    fn sized(name: &str, size: u64) -> FileEntry {
        let mut e = entry(name, 1);
        e.size = size;
        e
    }

    /// Local time, like `new Date(y, m - 1, d, h, min)`.
    fn local_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Local
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .map_or(0, |t| t.timestamp_millis())
    }

    /// A Wednesday.
    fn now() -> i64 {
        local_ms(2026, 11, 11, 15, 0)
    }

    fn label(e: &FileEntry, by: GroupBy) -> String {
        group_of(e, by, now(), None).label.into_owned()
    }

    /// The first local day in the years scanned whose length in ms satisfies `want`, as its first moment and
    /// the first moment of the next day. None when this PC's zone has no such day (a zone without daylight
    /// saving has only 24-hour days).
    fn a_day_where(want: impl Fn(NaiveDate, i64) -> bool) -> Option<(i64, i64)> {
        for year in 2000..=2030 {
            for month in 1..=12 {
                for day in 1..=28 {
                    let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                        continue;
                    };
                    let (Some(start), Some(next)) = (midnight_of(date), date.succ_opt().and_then(midnight_of)) else {
                        continue;
                    };
                    if want(date, next - start) {
                        return Some((start, next));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn date_groups_end_today_at_the_next_midnight() {
        let Some((start, next)) = a_day_where(|_, length| length != DAY) else {
            return;
        };
        let bounds = DateBounds::new(start + HOUR).expect("a local date");
        let hours = (next - start) / HOUR;
        // Half an hour before the next midnight is still today, though on a 25-hour day it is over 24 hours
        // after this one began.
        let late = next - 1_800_000;
        assert_eq!(bounds.group(late).label.as_ref(), "Today", "late on a {hours}-hour day");
        // Half an hour after it is not today, though on a 23-hour day it is under 24 hours after this one began.
        let early = next + 1_800_000;
        assert_ne!(
            bounds.group(early).label.as_ref(),
            "Today",
            "early after a {hours}-hour day"
        );
    }

    #[test]
    fn the_week_starts_at_mondays_midnight_across_a_spring_forward() {
        // A spring-forward day with two days of its week on either side: counting the days back from
        // tomorrow as 24 hours each lands an hour before Monday's midnight, and Monday is too far back to
        // be yesterday.
        let midweek = |date: NaiveDate, length: i64| {
            length < DAY
                && matches!(
                    date.weekday(),
                    chrono::Weekday::Tue
                        | chrono::Weekday::Wed
                        | chrono::Weekday::Thu
                        | chrono::Weekday::Fri
                        | chrono::Weekday::Sat
                )
        };
        let Some((_, next)) = a_day_where(midweek) else {
            return;
        };
        let now = next + 12 * HOUR;
        let bounds = DateBounds::new(now).expect("a local date");
        let today = Local.timestamp_millis_opt(now).earliest().expect("a local date");
        let monday = today
            .date_naive()
            .checked_sub_days(Days::new(u64::from((today.weekday().num_days_from_sunday() + 6) % 7)))
            .expect("a date");
        let midnight = midnight_of(monday).expect("Monday has a midnight");
        // Half an hour before Monday is in the week before, though on a spring-forward week it is under
        // seven 24-hour days before today.
        assert_eq!(bounds.group(midnight - 1_800_000).label.as_ref(), "Last week");
    }

    #[test]
    fn the_order_over_references_is_the_grouping_of_the_entries() {
        let now = now();
        let rows = vec![
            entry("old.txt", now - 400 * DAY),
            entry("today.png", now - HOUR),
            entry("docs/", now - DAY),
            entry("b.png", now - 2 * HOUR),
        ];
        let refs: Vec<&FileEntry> = rows.iter().collect();
        for by in [GroupBy::Date, GroupBy::Kind, GroupBy::Type, GroupBy::None] {
            let copied = group_rows(&rows, by, now, None);
            let ordered = group_order_marked(&refs, by.into(), now, None, Reads::default());
            let names: Vec<&str> = ordered.order.iter().map(|&at| rows[at].name.as_str()).collect();
            let copied_names: Vec<&str> = copied.rows.iter().map(|r| r.name.as_str()).collect();
            assert_eq!(names, copied_names, "{by:?}");
            assert_eq!(
                (ordered.lines, ordered.line_of),
                (copied.lines, copied.line_of),
                "{by:?}"
            );
            assert_eq!(ordered.headers.len(), copied.headers.len(), "{by:?}");
        }
    }

    #[test]
    fn group_by_rows_ordered_group_by_group_with_a_header_line_over_each() {
        let day = DAY;
        let now = now();
        let rows = vec![
            entry("old.txt", now - 400 * day),
            entry("today.png", now - HOUR),
            entry("docs/", now - day),
            entry("b.png", now - 2 * HOUR),
        ];
        let by_date = group_rows(&rows, GroupBy::Date, now, None);
        let headers: Vec<(&str, usize)> = by_date.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
        assert_eq!(headers, vec![("Today", 2), ("Yesterday", 1), ("2025", 1)]);
        let names: Vec<&str> = by_date.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["today.png", "b.png", "docs", "old.txt"]);
        // Lines: header, row, row, header, row, header, row; each row has its own line.
        assert_eq!(by_date.lines, vec![-1, 0, 1, -2, 2, -3, 3]);
        assert_eq!(by_date.line_of, vec![1, 2, 4, 6]);
        let by_kind = group_rows(&rows, GroupBy::Kind, now, None);
        assert_eq!(by_kind.headers[0].label, "Folders");
        assert_eq!(label(&sized("big.iso", 1 << 31), GroupBy::Size), "Huge (over 1 GB)");
    }

    #[test]
    fn headers_know_their_first_row_count_and_size() {
        let rows = vec![sized("a.png", 100), sized("b.txt", 50), sized("c.png", 7)];
        let g = group_rows(&rows, GroupBy::Kind, now(), None);
        let summary: Vec<(&str, usize, u64, usize)> = g
            .headers
            .iter()
            .map(|h| (h.label.as_str(), h.count, h.size, h.first))
            .collect();
        assert_eq!(summary, vec![("Images", 2, 107, 0), ("Code and text", 1, 50, 2)]);
        assert_eq!(g.lines, vec![-1, 0, 1, -2, 2]);
    }

    #[test]
    fn group_by_none_keeps_one_nameless_group_in_order() {
        let rows = vec![entry("b", 1), entry("a", 1)];
        let g = group_rows(&rows, GroupBy::None, now(), None);
        assert_eq!(g.headers.len(), 1);
        assert_eq!(g.headers[0].label, "");
        assert_eq!(g.rows[0].name, "b");
        assert_eq!(group_rows(&[], GroupBy::Date, now(), None).lines, Vec::<i32>::new());
    }

    #[test]
    fn the_menu_lists_every_choice() {
        let labels: Vec<&str> = GROUP_BYS.iter().map(|g| g.label).collect();
        assert_eq!(
            labels,
            vec!["Nothing", "Kind", "Date modified", "Size", "Type", "Label"]
        );
        assert_eq!(GROUP_BYS[0].by, GroupBy::None);
        assert_eq!(GROUP_BYS[5].by, GroupBy::Label);
    }

    #[test]
    fn kind_puts_folders_first_then_the_disk_map_order() {
        let g = group_of(&entry("docs/", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let g = group_of(&entry("a.png", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (0, "Images"));
        let g = group_of(&entry("a.mp3", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (2, "Audio"));
        let g = group_of(&entry("a.zzzz", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (11, "Other files"));
    }

    #[test]
    fn type_groups_by_the_type_column_text() {
        let g = group_of(&entry("docs/", 1), GroupBy::Type, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let e = entry("a.png", 1);
        let g = group_of(&e, GroupBy::Type, now(), None);
        assert_eq!((g.rank, g.label.into_owned()), (0, type_label(&e)));
        // Different types sort by their labels.
        let rows = vec![entry("z.zzzz", 1), entry("a.png", 1), entry("d/", 1)];
        let sorted = group_rows(&rows, GroupBy::Type, now(), None);
        assert_eq!(sorted.headers[0].label, "Folders");
        assert_eq!(sorted.rows[0].name, "d");
        assert_eq!(sorted.headers.len(), 3);
    }

    #[test]
    fn date_groups_are_judged_against_today() {
        let at = |y, m, d, h| entry("f", local_ms(y, m, d, h, 0));
        let check = |e: &FileEntry, rank: i64, name: &str| {
            let g = group_of(e, GroupBy::Date, now(), None);
            assert_eq!((g.rank, g.label.as_ref()), (rank, name));
        };
        // Wednesday 11 November 2026; the week starts on Monday the 9th.
        check(&at(2026, 11, 12, 9), 0, "Later");
        check(&at(2026, 11, 11, 0), 1, "Today");
        check(&at(2026, 11, 10, 12), 2, "Yesterday");
        check(&at(2026, 11, 9, 10), 3, "Earlier this week");
        check(&at(2026, 11, 5, 10), 4, "Last week");
        check(&at(2026, 11, 2, 0), 4, "Last week");
        check(&at(2026, 11, 1, 10), 5, "Earlier this month");
        check(&at(2026, 10, 20, 10), 6, "Last month");
        check(&at(2026, 3, 3, 10), 7, "Earlier this year");
        check(&at(2025, 12, 31, 10), 9, "2025");
        check(&at(2024, 6, 1, 10), 10, "2024");
        check(&entry("nodate", 0), NOTHING, "Unknown");
    }

    #[test]
    fn date_groups_in_january_look_back_to_december_as_last_month() {
        let now = local_ms(2026, 1, 14, 12, 0); // a Wednesday
        // Through the list's own path, not only the test-only group_of.
        let rows = vec![
            entry("jan.txt", local_ms(2026, 1, 5, 9, 0)),
            entry("dec.txt", local_ms(2025, 12, 20, 9, 0)),
        ];
        let g = group_order_marked(&rows, GroupBy::Date.into(), now, None, Reads::default());
        let headers: Vec<&str> = g.headers.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(headers, ["Last week", "Last month"]);
        let g = group_of(&entry("f", local_ms(2025, 11, 20, 9, 0)), GroupBy::Date, now, None);
        assert_eq!((g.rank, g.label.as_ref()), (9, "2025"));
    }

    #[test]
    fn date_groups_order_newest_first() {
        let rows = vec![
            entry("y2024", local_ms(2024, 5, 5, 9, 0)),
            entry("later", local_ms(2026, 12, 1, 9, 0)),
            entry("month", local_ms(2026, 11, 1, 9, 0)),
            entry("today", local_ms(2026, 11, 11, 9, 0)),
        ];
        let g = group_rows(&rows, GroupBy::Date, now(), None);
        let labels: Vec<&str> = g.headers.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(labels, vec!["Later", "Today", "Earlier this month", "2024"]);
    }

    #[test]
    fn size_groups_split_at_the_documented_edges() {
        let size = |n: u64| label(&sized("f", n), GroupBy::Size);
        assert_eq!(size(0), "Empty");
        assert_eq!(size(1), "Tiny (under 16 KB)");
        assert_eq!(size((16 << 10) - 1), "Tiny (under 16 KB)");
        assert_eq!(size(16 << 10), "Small (16 KB to 1 MB)");
        assert_eq!(size((1 << 20) - 1), "Small (16 KB to 1 MB)");
        assert_eq!(size(1 << 20), "Medium (1 to 128 MB)");
        assert_eq!(size((128 << 20) - 1), "Medium (1 to 128 MB)");
        assert_eq!(size(128 << 20), "Large (128 MB to 1 GB)");
        assert_eq!(size((1 << 30) - 1), "Large (128 MB to 1 GB)");
        assert_eq!(size(1 << 30), "Huge (over 1 GB)");
        let g = group_of(&sized("f", 5 << 20), GroupBy::Size, now(), None);
        assert_eq!(g.rank, 3);
    }

    #[test]
    fn size_groups_use_the_measured_size_of_folders() {
        let folder = entry("docs/", 1);
        // Not measured (no sizes, or none for this folder): the Folders group.
        let g = group_of(&folder, GroupBy::Size, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let unknown: &SizeOf<'_> = &|_| None;
        let g = group_of(&folder, GroupBy::Size, now(), Some(unknown));
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        // Measured: grouped like a file, an empty one included.
        let big: &SizeOf<'_> = &|_| Some(200 << 20);
        let g = group_of(&folder, GroupBy::Size, now(), Some(big));
        assert_eq!((g.rank, g.label.as_ref()), (4, "Large (128 MB to 1 GB)"));
        let zero: &SizeOf<'_> = &|_| Some(0);
        assert_eq!(group_of(&folder, GroupBy::Size, now(), Some(zero)).label, "Empty");
    }

    #[test]
    fn headers_add_up_folder_sizes_and_count_unmeasured_ones_as_nothing() {
        let rows = vec![entry("a/", 1), entry("b/", 1), sized("f.txt", 10)];
        let sizes: &SizeOf<'_> = &|e| (e.name == "a").then_some(1000);
        let g = group_rows(&rows, GroupBy::Size, now(), Some(sizes));
        let summary: Vec<(&str, usize, u64)> = g.headers.iter().map(|h| (h.label.as_str(), h.count, h.size)).collect();
        // "b" has no size yet, so it stays under Folders and adds 0; "a" (1000 bytes) is Tiny, like the file.
        assert_eq!(summary, vec![("Folders", 1, 0), ("Tiny (under 16 KB)", 2, 1010)]);
    }

    #[test]
    fn rows_keep_their_order_inside_a_group() {
        let rows = vec![
            entry("c.png", 1),
            entry("a.png", 1),
            entry("b.txt", 1),
            entry("b.png", 1),
        ];
        let g = group_rows(&rows, GroupBy::Kind, now(), None);
        let names: Vec<&str> = g.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["c.png", "a.png", "b.png", "b.txt"]);
    }

    #[test]
    fn labels_compare_like_javascript_strings() {
        // U+FF5E (a BMP character) is above U+D83D (an emoji's first UTF-16 unit); Rust's own order disagrees.
        assert_eq!(js_label_order("\u{FF5E}", "\u{1F600}"), Ordering::Greater);
        assert_eq!("\u{FF5E}".cmp("\u{1F600}"), Ordering::Less);
    }

    fn marked_rows(rows: &[(&str, Option<&str>)]) -> (Vec<FileEntry>, HashMap<String, Marks>) {
        let list = rows.iter().map(|(n, _)| entry(n, 1)).collect();
        let map = rows
            .iter()
            .filter_map(|(n, l)| {
                l.map(|l| {
                    (
                        n.to_string(),
                        Marks {
                            label: Some(l.to_string()),
                            ..Marks::default()
                        },
                    )
                })
            })
            .collect();
        (list, map)
    }

    #[test]
    fn grouping_by_label_goes_by_the_labels_order_then_unknown_ones_then_no_label() {
        let mut labels = crate::marks::default_labels();
        labels[0].name = "Important".into();
        labels[0].was = vec!["Red".into()];
        let (rows, map) = marked_rows(&[
            ("a", Some("Blue")),
            ("b", Some("Zeta")),
            ("c", Some("Red")),
            ("d", None),
            ("e", Some("Alpha")),
            ("f", Some("blue")),
            ("g", Some("Red")),
            ("unread", None),
        ]);
        let of = |e: &FileEntry| map.get(&e.name);
        let reads = MarkReads {
            of: &of,
            labels: &labels,
        };
        let g = group_order_marked(
            &rows,
            GroupBy::Label.into(),
            now(),
            None,
            Reads {
                marks: Some(reads),
                ..Reads::default()
            },
        );
        let heads: Vec<(&str, usize)> = g.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
        assert_eq!(
            heads,
            [
                ("Important", 2),
                ("Blue", 2),
                ("Alpha", 1),
                ("Zeta", 1),
                ("No label", 2)
            ]
        );
        assert_eq!(g.order, [2, 6, 0, 5, 4, 1, 3, 7]);
    }

    #[test]
    fn grouping_by_label_without_marks_is_one_nameless_group() {
        let rows = [entry("a", 1), entry("b", 1)];
        let g = group_order_marked(&rows, GroupBy::Label.into(), now(), None, Reads::default());
        assert_eq!(g.headers.len(), 1);
        assert_eq!(g.headers[0].label, "");
    }

    /// The heads of `rows` grouped by `by`, and the names under each.
    fn heads(rows: &[FileEntry], group: Grouping, reads: Reads) -> Vec<(String, String)> {
        let grouped = group_order_marked(rows, group, now(), None, reads);
        let name = |at: &usize| rows[grouped.order[*at]].name.clone();
        let under = |head: &GroupHeader| {
            let rows: Vec<usize> = (head.first..head.first + head.count).collect();
            rows.iter().map(name).collect::<Vec<_>>().join(",")
        };
        grouped
            .headers
            .iter()
            .map(|head| (head.label.clone(), under(head)))
            .collect()
    }

    fn labels_of(heads: &[(String, String)]) -> Vec<&str> {
        heads.iter().map(|(label, _)| label.as_str()).collect()
    }

    fn by(by: GroupBy) -> Grouping {
        Grouping {
            by,
            ..Grouping::default()
        }
    }

    #[test]
    fn names_group_by_their_first_letter() {
        let rows = [
            "2.txt",
            "10.txt",
            "apple/",
            "Beta",
            "bark",
            "\u{e9}pice",
            "\u{df}",
            "\u{1F600}.txt",
        ]
        .map(|n| entry(n, 1));
        let heads = heads(&rows, by(GroupBy::Name), Reads::default());
        let wanted = [
            ("1", "10.txt"),
            ("2", "2.txt"),
            ("A", "apple"),
            ("B", "Beta,bark"),
            ("\u{c9}", "\u{e9}pice"),
            ("\u{df}", "\u{df}"),
            ("\u{1F600}", "\u{1F600}.txt"),
        ];
        assert_eq!(heads, wanted.map(|(head, names)| (head.to_string(), names.to_string())));
    }

    #[test]
    fn months_and_days_have_their_own_heads() {
        let at = |name: &str, y, m, d| entry(name, local_ms(y, m, d, 12, 0));
        let rows = [
            at("tomorrow", 2026, 11, 12),
            at("today", 2026, 11, 11),
            at("yesterday", 2026, 11, 10),
            at("last month", 2026, 10, 3),
            at("september", 2026, 9, 16),
            at("september too", 2026, 9, 1),
            at("a year ago", 2025, 9, 16),
            entry("never", 0),
        ];
        let group = |unit, desc| Grouping {
            by: GroupBy::Date,
            unit,
            desc,
        };
        crate::i18n::speaking(crate::i18n::Language::En, || {
            let months = heads(&rows, group(DateUnit::Month, None), Reads::default());
            assert_eq!(
                labels_of(&months),
                [
                    "Later",
                    "Today",
                    "Yesterday",
                    "Last month",
                    "September 2026",
                    "September 2025",
                    "Unknown"
                ]
            );
            assert_eq!(months[4].1, "september,september too");
            let days = heads(&rows, group(DateUnit::Day, None), Reads::default());
            assert_eq!(
                labels_of(&days),
                [
                    "Thursday, November 12, 2026",
                    "Today",
                    "Yesterday",
                    "Saturday, October 3, 2026",
                    "Wednesday, September 16, 2026",
                    "Tuesday, September 1, 2026",
                    "Tuesday, September 16, 2025",
                    "Unknown"
                ]
            );
        });
        crate::i18n::speaking(crate::i18n::Language::De, || {
            let months = heads(&rows, group(DateUnit::Month, None), Reads::default());
            assert_eq!(months[5].0, "September 2025");
            let days = heads(&rows, group(DateUnit::Day, None), Reads::default());
            assert_eq!(days[3].0, "Samstag, 3. Oktober 2026");
        });
    }

    #[test]
    fn year_is_what_glint_does() {
        let at = |y, m, d| entry("f", local_ms(y, m, d, 12, 0));
        let mut rows = vec![entry("f", 0)];
        for (y, m, d) in [
            (2026, 11, 12),
            (2026, 11, 11),
            (2026, 11, 9),
            (2026, 3, 3),
            (2025, 12, 31),
            (1999, 1, 1),
        ] {
            rows.push(at(y, m, d));
        }
        let old = heads(&rows, by(GroupBy::Date), Reads::default());
        assert_eq!(
            labels_of(&old),
            [
                "Later",
                "Today",
                "Earlier this week",
                "Earlier this year",
                "2025",
                "1999",
                "Unknown"
            ]
        );
        // Any other date is cut the same way.
        for row in &mut rows {
            row.created = std::mem::take(&mut row.modified);
        }
        let made = heads(&rows, by(GroupBy::Column(ColumnId::Created)), Reads::default());
        assert_eq!(labels_of(&made)[..6], labels_of(&old)[..6]);
        assert_eq!(made[6].0, "Not specified");
    }

    #[test]
    fn turned_groups_keep_the_empty_one_last() {
        let rows = [
            entry("new", now()),
            entry("none", 0),
            entry("old", local_ms(2020, 1, 1, 0, 0)),
        ];
        for group in [GroupBy::Date, GroupBy::Column(ColumnId::Created)] {
            let mut rows = rows.clone();
            for row in &mut rows {
                row.created = row.modified;
            }
            for (desc, wanted) in [
                (None, ["Today", "2020"]),
                (Some(true), ["Today", "2020"]),
                (Some(false), ["2020", "Today"]),
            ] {
                let group = Grouping { desc, ..by(group) };
                let heads = heads(&rows, group, Reads::default());
                assert_eq!(labels_of(&heads)[..2], wanted, "{group:?}");
                assert_eq!(heads[2].1, "none", "{group:?}");
            }
        }
        // What isn't a time begins with the first.
        for (desc, wanted) in [(None, "n,o"), (Some(false), "n,o"), (Some(true), "o,n")] {
            let group = Grouping {
                desc,
                ..by(GroupBy::Name)
            };
            let heads = heads(&rows, group, Reads::default());
            assert_eq!(labels_of(&heads).join(",").to_lowercase(), wanted);
        }
    }

    #[test]
    fn a_property_that_is_a_time_begins_with_the_newest_and_folders_stay_before_the_sizes() {
        let rows = [entry("old", 1), entry("new", 2)];
        let value = |at| PropValue {
            text: "".into(),
            order: PropOrder::Time(at),
        };
        let (old, new) = (value(local_ms(2020, 1, 1, 0, 0)), value(now()));
        let props = |entry: &FileEntry, _: PropId| Some(if entry.name == "old" { &old } else { &new });
        let id = ColumnId::Property(PropId::new("System.Test.Time").expect("a property"));
        let reads = Reads {
            props: Some(&props),
            ..Reads::default()
        };
        for (desc, wanted) in [(None, "new"), (Some(true), "new"), (Some(false), "old")] {
            let group = Grouping {
                desc,
                ..by(GroupBy::Column(id))
            };
            assert_eq!(heads(&rows, group, reads)[0].1, wanted, "{desc:?}");
        }
        let mut folder = entry("folder", 1);
        folder.dir = true;
        let mut big = entry("big", 1);
        big.size = 1 << 21;
        for (desc, wanted) in [(None, ["folder", "old", "big"]), (Some(true), ["folder", "big", "old"])] {
            let group = Grouping {
                desc,
                ..by(GroupBy::Size)
            };
            let heads = heads(&[big.clone(), rows[0].clone(), folder.clone()], group, Reads::default());
            let names: Vec<&str> = heads.iter().map(|head| head.1.as_str()).collect();
            assert_eq!(names, wanted, "{desc:?}");
        }
    }

    #[test]
    fn two_folders_with_one_name_are_two_groups() {
        let at = |folder: &str, name: &str| {
            with_details(
                RawEntry {
                    name: name.into(),
                    origin: Some(folder.into()),
                    ..RawEntry::default()
                },
                folder,
            )
        };
        let rows = [
            at(r"C:\b\src", "1"),
            at(r"C:\a\src", "2"),
            at(r"c:\B\SRC", "3"),
            at(r"C:\", "4"),
            at(r"C:\a 10", "5"),
            at(r"C:\a 9", "6"),
        ];
        for id in [ColumnId::Path, ColumnId::Origin] {
            let grouped = group_order_marked(&rows, by(GroupBy::Column(id)), now(), None, Reads::default());
            let heads: Vec<(&str, Option<&str>, usize)> = grouped
                .headers
                .iter()
                .map(|head| (head.label.as_str(), head.hint.as_deref(), head.count))
                .collect();
            assert_eq!(
                heads,
                [
                    (r"C:\", Some(r"C:\"), 1),
                    ("a 9", Some(r"C:\a 9"), 1),
                    ("a 10", Some(r"C:\a 10"), 1),
                    ("src", Some(r"C:\a\src"), 1),
                    ("src", Some(r"C:\b\src"), 2),
                ],
                "{id:?}"
            );
        }
    }

    #[test]
    fn a_property_groups_by_its_value() {
        let id = PropId::new("System.Document.PageCount").expect("a property");
        let kept: HashMap<&str, PropValue> = [
            ("a", "9 pages", PropOrder::Number(9.)),
            ("b", "10 pages", PropOrder::Number(10.)),
            ("c", "9 pages", PropOrder::Number(9.)),
            ("d", "text 10", PropOrder::Text),
            ("e", "Text 9", PropOrder::Text),
            ("f", "any", PropOrder::Time(now())),
            ("g", "", PropOrder::Bytes(300 << 20)),
            ("h", "", PropOrder::Bytes(5)),
            ("i", "", PropOrder::Bytes(200 << 20)),
        ]
        .map(|(name, text, order)| {
            (
                name,
                PropValue {
                    text: text.into(),
                    order,
                },
            )
        })
        .into();
        let said = |e: &FileEntry, _: PropId| kept.get(e.name.as_str());
        let reads = Reads {
            props: Some(&said),
            ..Reads::default()
        };
        let group = by(GroupBy::Column(ColumnId::Property(id)));
        let of = |names: &[&str]| heads(&names.iter().map(|n| entry(n, 1)).collect::<Vec<_>>(), group, reads);
        let own = |heads: &[(&str, &str)]| -> Vec<(String, String)> {
            heads
                .iter()
                .map(|(a, b)| ((*a).to_string(), (*b).to_string()))
                .collect()
        };
        assert_eq!(
            of(&["b", "none", "a", "c"]),
            own(&[("9 pages", "a,c"), ("10 pages", "b"), ("Not specified", "none")])
        );
        assert_eq!(of(&["d", "e"]), own(&[("Text 9", "e"), ("text 10", "d")]));
        assert_eq!(of(&["f"]), own(&[("Today", "f")]));
        // Sizes stand in the groups that sizes have.
        assert_eq!(
            of(&["h", "none", "g", "i"]),
            own(&[
                ("Tiny (under 16 KB)", "h"),
                ("Large (128 MB to 1 GB)", "g,i"),
                ("Not specified", "none")
            ])
        );
        // Nothing read yet: one nameless group.
        assert_eq!(heads(&[entry("a", 1)], group, Reads::default()), own(&[("", "a")]));
    }

    #[test]
    fn files_and_songs_group_by_what_they_say() {
        let song = |artist: Option<&str>, size: Option<(u32, u32)>, length: Option<f64>| MediaFacts {
            artist: artist.map(Into::into),
            width: size.map(|size| size.0),
            height: size.map(|size| size.1),
            duration: length,
            ..MediaFacts::default()
        };
        let said: HashMap<&str, MediaFacts> = [
            ("a", song(Some("Bj\u{f6}rk"), Some((1920, 1080)), Some(185.))),
            ("b", song(Some("Abba"), Some((640, 480)), Some(60.))),
            ("c", song(None, None, None)),
            ("d", song(Some("Abba"), Some((1080, 1920)), Some(185.2))),
        ]
        .into();
        let facts = |e: &FileEntry| said.get(e.name.as_str());
        let reads = Reads {
            facts_of: Some(&facts),
            ..Reads::default()
        };
        let rows = ["a", "b", "c", "d"].map(|n| entry(n, 1));
        let of = |id| {
            let heads = heads(&rows, by(GroupBy::Column(id)), reads);
            heads.iter().map(|(a, b)| format!("{a}: {b}")).collect::<Vec<_>>()
        };
        assert_eq!(of(ColumnId::Artist), ["Abba: b,d", "Bj\u{f6}rk: a", "Not specified: c"]);
        assert_eq!(
            of(ColumnId::Dimensions),
            [
                "640 \u{d7} 480: b",
                "1080 \u{d7} 1920: d",
                "1920 \u{d7} 1080: a",
                "Not specified: c"
            ]
        );
        assert_eq!(of(ColumnId::Duration), ["1:00: b", "3:05: a,d", "Not specified: c"]);
    }

    #[test]
    fn clouds_and_tags_have_heads_of_their_own() {
        use crate::entries::attr;
        let with = |name: &str, attrs| FileEntry {
            attrs,
            ..entry(name, 1)
        };
        let rows = [
            with("no", 0),
            with("here", attr::CLOUD),
            with("coming", attr::CLOUD_PENDING),
        ];
        let sync = heads(&rows, by(GroupBy::Column(ColumnId::Sync)), Reads::default());
        assert_eq!(
            labels_of(&sync),
            ["Sync pending", "Available on this device", "Not synced"]
        );

        let tagged = |tags: &[&str]| Marks {
            tags: tags.iter().map(|tag| (*tag).to_string()).collect(),
            ..Marks::default()
        };
        let kept: HashMap<&str, Marks> = [
            ("a", tagged(&["work", "blue"])),
            ("b", tagged(&["home"])),
            ("c", tagged(&["work"])),
        ]
        .into();
        let of = |e: &FileEntry| kept.get(e.name.as_str());
        let reads = Reads {
            marks: Some(MarkReads { of: &of, labels: &[] }),
            ..Reads::default()
        };
        let tags = heads(
            &["a", "x", "b", "c"].map(|n| entry(n, 1)),
            by(GroupBy::Column(ColumnId::Tags)),
            reads,
        );
        let tags: Vec<String> = tags.iter().map(|(a, b)| format!("{a}: {b}")).collect();
        assert_eq!(tags, ["home: b", "work: a,c", "No tag: x"]);
    }

    #[test]
    fn the_order_within_a_group_stays() {
        let rows: Vec<FileEntry> = ["b2", "a9", "b1", "a1", "b9"].map(|n| entry(n, now())).into();
        for desc in [false, true] {
            for group in [
                GroupBy::Name,
                GroupBy::Date,
                GroupBy::Column(ColumnId::Path),
                GroupBy::Kind,
            ] {
                let heads = heads(
                    &rows,
                    Grouping {
                        desc: Some(desc),
                        ..by(group)
                    },
                    Reads::default(),
                );
                for (label, names) in heads {
                    let left: Vec<&str> = rows
                        .iter()
                        .map(|e| e.name.as_str())
                        .filter(|n| names.contains(n))
                        .collect();
                    assert_eq!(names, left.join(","), "{group:?} {label} {desc}");
                }
            }
        }
    }

    #[test]
    fn a_grouping_is_read_back_from_its_text() {
        let author = GroupBy::of(ColumnId::Property(PropId::new("System.Author").expect("a property")));
        let own = COLUMNS.iter().filter_map(|(id, _)| GroupBy::of(*id));
        for by in own
            .chain(GROUP_BYS.map(|option| option.by))
            .chain([GroupBy::Name])
            .chain(author)
        {
            let text = serde_json::to_string(&by).expect("it is written");
            assert_eq!(serde_json::from_str::<GroupBy>(&text).ok(), Some(by), "{text}");
        }
        assert_eq!(
            GroupBy::of(ColumnId::Deleted),
            Some(GroupBy::Date),
            "the bin's date is when it was deleted"
        );
        assert_eq!(GroupBy::of(ColumnId::Size), Some(GroupBy::Size));
        assert_eq!(GroupBy::of(ColumnId::Comment), None);
        for unknown in ["git", "comment", "a/b.c"] {
            assert!(
                serde_json::from_str::<GroupBy>(&format!("\"{unknown}\"")).is_err(),
                "{unknown}"
            );
        }
    }
}
