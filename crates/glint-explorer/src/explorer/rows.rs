//! The rows a tab shows: its listing sorted, with hidden items and the filter applied, optionally grouped. This is the
//! part that decides what is on screen, which the file list and grid both need.
//!
//! A listing arrives presorted (folders first, natural name order), so the default
//! view is the listing itself: [`Rows`] then just shares the listing's `Arc` and holds no order at all. Any
//! other sort, a hidden item left out or a filter makes an *order*: a list of indices into the listing,
//! 4 bytes a row, instead of a second copy of every name and path. Only grouping copies entries (its
//! `group_rows` reorders them), and only while a list is grouped.
//!
//! [`build_rows`] is a pure function of its inputs so a huge folder can be ordered on a background thread.

use super::choose::Choosing;
use super::types::{Hit, Hits};
use glint_model::columns::ColumnId;
use glint_model::entries::{
    DiffStatus, EntryTest, FactsOf, FileEntry, Folders, LeftOut, MarkReads, MarksOf, MediaFacts, PropsOf, Reads,
    SizeOf, Sort, SortKey, TakenOf, Then, by_name, entry_order_by, matcher, matcher_marks, shows,
};
use glint_model::groups::{GroupBy, GroupHeader, GroupedOrder, Grouping, SizeOf as GroupSizeOf, group_order_marked};
use glint_model::natural::NameKeys;
use glint_model::props::{PropId, PropValue};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};

mod tree;

pub use tree::RowTree;

/// How many of a file's matching lines are shown under its row; the rest are counted on one more line.
pub(super) const HITS_SHOWN: usize = 3;
/// Where the codes of the lines under rows start in [`GroupLayout::lines`]: line `j` of
/// [`GroupLayout::hit_lines`] is `HIT_BASE - j`. Far below any header's code (-1 - i).
const HIT_BASE: i32 = -1_000_000_000;

/// The folder sizes measured for the folder (`SizeRun.sizes`), when sorting or grouping by size needs them: a
/// folder sorts and groups by its calculated size. Equal when it is the same measuring (`version`), so a spec
/// compare never walks the map.
#[derive(Clone, Debug)]
pub struct RowSizes {
    /// Changes whenever the sizes do ([`SizeRun::version`](super::SizeRun)).
    pub version: u64,
    /// Subfolder name to bytes.
    pub sizes: Arc<HashMap<String, u64>>,
}

impl PartialEq for RowSizes {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
    }
}

impl RowSizes {
    /// The size a folder sorts by: one it has none for goes before every other. Every size is one more than it is, so
    /// "none" is 0 and still sorts below an empty folder.
    fn reader(&self) -> impl Fn(&FileEntry) -> u64 + use<> {
        let sizes = self.sizes.clone();
        move |e: &FileEntry| -> u64 {
            if e.dir {
                sizes.get(&e.name).map_or(0, |size| size.saturating_add(1))
            } else {
                e.size.saturating_add(1)
            }
        }
    }
}

/// The marks of the tab's entries (by the path the listing gave) and this PC's labels, which a sort or a group by
/// a mark and the marks filters read. Equal when they are the very same maps, so a spec
/// compare walks nothing.
#[derive(Clone, Debug)]
pub struct RowFileMarks {
    /// Each item's marks, by the path the listing gave it.
    pub marks: Arc<HashMap<PathBuf, glint_model::marks::Marks>>,
    /// The labels this PC has defined.
    pub labels: Arc<[glint_model::marks::Label]>,
}

impl PartialEq for RowFileMarks {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.marks, &other.marks) && Arc::ptr_eq(&self.labels, &other.labels)
    }
}

/// What the tab's photos, videos and songs say of themselves (by the path the listing gave; a file that says nothing
/// isn't in it), which a sort by date taken, dimensions, duration, artist or album reads. Equal when it is the very
/// same map, so a spec compare walks nothing.
#[derive(Clone)]
pub struct RowFileMedia(pub Arc<HashMap<PathBuf, MediaFacts>>);

impl PartialEq for RowFileMedia {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for RowFileMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowFileMedia").field("files", &self.0.len()).finish()
    }
}

/// What the tab's files say for the properties its rows are sorted or grouped by. A file that says nothing for any of
/// them isn't in it. Equal when it is the very same map, as [`RowFileMedia`].
#[derive(Clone)]
pub struct RowFileProps {
    /// The properties that were read of every file.
    pub ids: Arc<[PropId]>,
    /// What each file says, by the path the listing gave it.
    pub said: Arc<HashMap<PathBuf, SaidProps>>,
}

/// What one file says, by property.
pub type SaidProps = Vec<(PropId, PropValue)>;

impl PartialEq for RowFileProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.ids, &other.ids) && Arc::ptr_eq(&self.said, &other.said)
    }
}

impl std::fmt::Debug for RowFileProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowFileProps")
            .field("ids", &self.ids)
            .field("files", &self.said.len())
            .finish()
    }
}

impl RowFileProps {
    /// Whether every file was read for all of `ids`.
    #[must_use]
    pub fn cover(&self, ids: &[PropId]) -> bool {
        ids.iter().all(|id| self.ids.contains(id))
    }

    fn of(&self, entry: &FileEntry, id: PropId) -> Option<&PropValue> {
        let said = self.said.get(&entry.path)?;
        said.iter().find(|(said, _)| *said == id).map(|(_, value)| value)
    }
}

/// What a search found inside files (`inside.rs`), for the rows: which files were found by their contents alone,
/// and every file's matching lines. Equal when it is the very same findings, so a spec compare walks nothing. The
/// search names files by their paths as text, so an entry whose path isn't valid Unicode is never among them.
#[derive(Clone, Debug)]
pub struct RowInside {
    pub only: Arc<HashSet<String>>,
    pub hits: Arc<Hits>,
    /// The files whose every line is shown, not the first [`HITS_SHOWN`] and a count of the rest.
    pub expanded: Arc<HashSet<String>>,
    /// The rows show the lines and the two parts' headers (the list does; the grid and the columns view show the
    /// files alone).
    pub lines: bool,
}

impl RowInside {
    /// Whether the search found `entry` by what is in it and not by its name.
    fn found_inside(&self, entry: &FileEntry) -> bool {
        entry.path.to_str().is_some_and(|path| self.only.contains(path))
    }

    /// Whether the search found `entry` by a comment or a tag.
    fn found_by_comment(&self, entry: &FileEntry) -> bool {
        entry
            .path
            .to_str()
            .is_some_and(|path| self.only.contains(&super::in_comments::key(path)))
    }

    /// The lines of `entry` that matched.
    fn hits_in(&self, entry: &FileEntry) -> Option<&Arc<[Hit]>> {
        self.hits.get(entry.path.to_str()?)
    }

    /// Whether every matching line of `entry` is shown.
    fn shows_every_hit(&self, entry: &FileEntry) -> bool {
        entry.path.to_str().is_some_and(|path| self.expanded.contains(path))
    }
}

impl PartialEq for RowInside {
    fn eq(&self, other: &Self) -> bool {
        self.lines == other.lines
            && Arc::ptr_eq(&self.only, &other.only)
            && Arc::ptr_eq(&self.hits, &other.hits)
            && Arc::ptr_eq(&self.expanded, &other.expanded)
    }
}

/// Everything that decides which rows a listing makes, and in what order. Two equal specs make equal rows.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSpec {
    /// The sort key and its direction.
    pub sort: Sort,
    /// What the rows go by where that finds two alike.
    pub then: Then,
    /// Where the folders stand among the files.
    pub folders: Folders,
    /// Settings → Files → Show hidden items.
    pub show_hidden: bool,
    /// What is left out besides.
    pub left_out: LeftOut,
    /// What another program's dialog asks for, in a window that answers it: the files it doesn't are left out.
    pub choosing: Option<Choosing>,
    /// The search box's text, narrowing what's shown (`matcher`: terms, `ext:pdf`, `size:>10mb`…).
    pub filter: String,
    /// Group by headers. A view that shows none passes [`GroupBy::None`].
    pub group: Grouping,
    /// Whether the entries arrived presorted from the engine (a listing does; a search's results don't).
    pub presorted: bool,
    /// The measured folder sizes, set only while the sort or the grouping is by size.
    pub sizes: Option<RowSizes>,
    /// Compare panes' "diff only": the pane's comparison, whose identical items the rows leave out.
    pub diffs: Option<super::compare::RowDiffs>,
    /// A search's findings inside files: the files found by their contents alone stay whatever the box's words say
    /// of their names; in the list their lines go under their rows, and those files under a header of their own.
    pub inside: Option<RowInside>,
    /// The entries' marks, set only while the filter holds a marks key or the sort or the group is by a mark, and
    /// once every row's marks are read.
    pub marked: Option<RowFileMarks>,
    /// What the files say of themselves, set only while the sort is by it (one of
    /// [`glint_model::columns::MEDIA_SORTS`]), and once every row's is read. Until then those sorts go by the date
    /// modified, or keep the names' order.
    pub media: Option<RowFileMedia>,
    /// What each file says for the properties that the sort and the grouping go by, once every row's is read.
    pub props: Option<RowFileProps>,
    /// The groups that are closed, by their names: their heads are shown, their items aren't.
    pub closed: Arc<BTreeSet<String>>,
    /// What is in the open folders of a tree, which has no groups.
    pub tree: Option<Arc<RowTree>>,
}

impl Default for RowSpec {
    fn default() -> Self {
        RowSpec {
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            then: Then::default(),
            folders: Folders::First,
            show_hidden: false,
            left_out: LeftOut::default(),
            choosing: None,
            filter: String::new(),
            group: Grouping::default(),
            presorted: true,
            sizes: None,
            diffs: None,
            inside: None,
            marked: None,
            media: None,
            props: None,
            closed: Arc::default(),
            tree: None,
        }
    }
}

/// A line under a file's row: one of the lines in it that matched a search, or how many more there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitLine {
    /// The row it is under.
    pub row: u32,
    /// Which of the file's matching lines it is (the first one not shown, for a "more" line).
    pub hit: u32,
    /// Above zero this is not a line of the file but the count of its matching lines that aren't shown.
    pub more: u32,
}

/// The headers of the parts a search's results are in when it found files by their contents or by a comment or a tag:
/// by name (none when no name matched), in comments (none when none was found so), then inside files (`usize::MAX`
/// when no file was found so). Indices into [`GroupLayout::headers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub names: Option<usize>,
    pub comments: Option<usize>,
    pub inside: usize,
}

/// The headers of a grouped list and where its lines are (`Grouped` without its copy of the rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLayout {
    /// The headers, in the order they are shown in.
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's index, or (as -1 - i) header i, or a line under a row (see [`Rows::line`]).
    pub lines: Vec<i32>,
    /// Each row's line.
    pub line_of: Vec<i32>,
    /// The lines under rows: what a search found inside those files.
    pub hit_lines: Vec<HitLine>,
    /// Set when the headers are a search's two parts rather than a grouping.
    pub sections: Option<Sections>,
    /// The items of each closed group, as indices into the entries, by header; none for an open one. Empty when no group
    /// is closed.
    pub(super) put_away: Vec<Arc<[u32]>>,
}

/// What a group is known by while others come and go: its label, or what tells it from another of the same label.
pub(super) fn group_name(header: &GroupHeader) -> &str {
    header.hint.as_deref().unwrap_or(&header.label)
}

/// What is on one line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// Row `i`.
    Row(usize),
    /// Header `i`.
    Header(usize, &'a GroupHeader),
    /// A line under a row: a line of the file that matched the search, or the count of the ones not shown.
    Hit(HitLine),
    /// Nothing (past the end).
    Blank,
}

/// A tab's rows, in display order. Cloning is cheap (a few `Arc`s).
#[derive(Clone, Debug)]
pub struct Rows {
    entries: Arc<[FileEntry]>,
    /// Display order as indices into `entries`; `None` means `entries` as they are.
    order: Option<Arc<[u32]>>,
    groups: Option<Arc<GroupLayout>>,
    /// Each row's lines that matched the search, by row, when the rows show them.
    inside: Option<Arc<[Arc<[Hit]>]>>,
    /// The rows of a tree that aren't the listing's, and how deep each row is.
    levels: Option<Arc<tree::Levels>>,
    /// How many items the Show hidden items setting left out.
    pub hidden: usize,
    /// How many files were left out only because a program's dialog doesn't ask for them ([`RowSpec::choosing`]).
    pub other_kinds: usize,
    /// The row [`Rows::position_of`] found last.
    found: Hint,
    /// These rows' own number ([`Rows::id`]).
    id: u64,
}

/// A number no other rows have had: each `Rows` is built once and never changed, and its clones keep its number.
fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, AtomicOrdering::Relaxed)
}

/// The row a path was last found at. The focus, the anchor and the row a key moves to are each looked up a few
/// times for every key press, and a scan compares paths over the whole list (in a folder of 100,000, each one is
/// felt); the row found last, or one beside it, is nearly always the one asked for. A copy starts from the same row.
#[derive(Debug, Default)]
struct Hint(AtomicUsize);

impl Clone for Hint {
    fn clone(&self) -> Self {
        Hint(AtomicUsize::new(self.0.load(AtomicOrdering::Relaxed)))
    }
}

impl Default for Rows {
    fn default() -> Self {
        Rows::empty()
    }
}

impl Rows {
    /// No rows.
    #[must_use]
    pub fn empty() -> Self {
        Rows {
            entries: Arc::from(Vec::new()),
            order: None,
            groups: None,
            inside: None,
            levels: None,
            hidden: 0,
            other_kinds: 0,
            found: Hint::default(),
            id: new_id(),
        }
    }

    /// The listing's own entries, in their order.
    #[must_use]
    pub fn identity(entries: Arc<[FileEntry]>) -> Self {
        Rows {
            entries,
            order: None,
            groups: None,
            inside: None,
            levels: None,
            hidden: 0,
            other_kinds: 0,
            found: Hint::default(),
            id: new_id(),
        }
    }

    /// Which rows these are: the same number is the same rows in the same order, and rows built again (sorted,
    /// filtered, read again) have another one. A selection that is a run of rows says which rows by it.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// How many lines the list has: its rows, its headers and the lines under rows.
    #[cfg(test)]
    pub fn line_count(&self) -> usize {
        self.groups.as_ref().map_or(self.len(), |groups| groups.lines.len())
    }

    /// What is on line `line` of the list.
    pub fn line(&self, line: usize) -> Line<'_> {
        let Some(groups) = &self.groups else {
            return if line < self.len() {
                Line::Row(line)
            } else {
                Line::Blank
            };
        };
        match groups.lines.get(line).copied() {
            Some(at) if at >= 0 => Line::Row(at.unsigned_abs() as usize),
            Some(at) if at > HIT_BASE => {
                let index = at.unsigned_abs() as usize - 1;
                groups
                    .headers
                    .get(index)
                    .map_or(Line::Blank, |header| Line::Header(index, header))
            }
            Some(at) => groups
                .hit_lines
                .get((HIT_BASE - at).unsigned_abs() as usize)
                .map_or(Line::Blank, |hit| Line::Hit(*hit)),
            None => Line::Blank,
        }
    }

    /// The file a line under a row belongs to, and the line of it that matched (the first one not shown, for a
    /// "more" line).
    pub fn hit(&self, line: HitLine) -> Option<(&FileEntry, &Hit)> {
        let entry = self.get(line.row as usize)?;
        let hit = self.inside.as_ref()?.get(line.row as usize)?.get(line.hit as usize)?;
        Some((entry, hit))
    }

    /// Whether the rows are a search's two parts (by name, inside files), and which headers those are.
    pub fn sections(&self) -> Option<Sections> {
        self.groups.as_ref()?.sections
    }

    /// Number of rows (not counting group headers).
    pub fn len(&self) -> usize {
        self.order.as_ref().map_or(self.entries.len(), |o| o.len())
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Row `i`, in display order.
    pub fn get(&self, i: usize) -> Option<&FileEntry> {
        let Some(order) = &self.order else {
            return self.entries.get(i);
        };
        self.entry_at(*order.get(i)?)
    }

    /// The entry at `at` of the entries.
    fn entry_at(&self, at: u32) -> Option<&FileEntry> {
        let at = at as usize;
        // Past the listing's end is what an open folder of a tree holds.
        self.entries
            .get(at)
            .or_else(|| self.levels.as_ref()?.extra.get(at.checked_sub(self.entries.len())?))
    }

    /// The items of the closed group `group`; none when it is open.
    fn put_away(&self, group: usize) -> impl Iterator<Item = &FileEntry> + '_ {
        let away = self.groups.as_ref().and_then(|groups| groups.put_away.get(group));
        away.into_iter()
            .flat_map(|away| away.iter())
            .filter_map(|&at| self.entry_at(at))
    }

    /// Whether the group under header `group` is closed: its head counts its items, and none of them is a row.
    #[must_use]
    pub fn is_closed(&self, group: usize) -> bool {
        let away = self.groups.as_ref().and_then(|groups| groups.put_away.get(group));
        away.is_some_and(|away| !away.is_empty())
    }

    /// Whether any group is closed.
    #[must_use]
    pub fn has_closed(&self) -> bool {
        self.groups.as_ref().is_some_and(|groups| !groups.put_away.is_empty())
    }

    /// The items in closed groups.
    pub(super) fn in_closed(&self) -> impl Iterator<Item = &FileEntry> + '_ {
        let groups = self.groups.as_ref().map_or(0, |groups| groups.put_away.len());
        (0..groups).flat_map(|group| self.put_away(group))
    }

    /// The name of the group under header `group`.
    #[must_use]
    pub fn group_called(&self, group: usize) -> Option<&str> {
        self.groups.as_ref()?.headers.get(group).map(group_name)
    }

    /// How many items there are, those in closed groups too.
    #[must_use]
    pub fn count(&self) -> usize {
        let away = self.groups.iter().flat_map(|groups| &groups.put_away);
        self.len() + away.map(|away| away.len()).sum::<usize>()
    }

    /// Every item in its order, those in closed groups where they were.
    #[must_use]
    pub fn all(&self) -> Vec<&FileEntry> {
        match &self.groups {
            Some(groups) if !groups.put_away.is_empty() => (0..groups.headers.len())
                .flat_map(|group| self.of_group(group))
                .collect(),
            _ => self.iter().collect(),
        }
    }

    /// The items of the group under header `group`, whether it is closed or open.
    pub(super) fn of_group(&self, group: usize) -> Vec<&FileEntry> {
        if self.is_closed(group) {
            return self.put_away(group).collect();
        }
        let header = self.groups.as_ref().and_then(|groups| groups.headers.get(group));
        header.map_or_else(Vec::new, |header| {
            let rows = header.first..header.first + header.count;
            rows.filter_map(|row| self.get(row)).collect()
        })
    }

    /// The names of the closed groups that hold any of `paths`.
    pub(super) fn closed_around(&self, paths: &HashSet<PathBuf>) -> BTreeSet<String> {
        if paths.is_empty() || !self.has_closed() {
            return BTreeSet::new();
        }
        let headers = self.groups.iter().flat_map(|groups| groups.headers.iter().enumerate());
        headers
            .filter(|(group, _)| self.put_away(*group).any(|entry| paths.contains(&entry.path)))
            .map(|(_, header)| group_name(header).to_owned())
            .collect()
    }

    /// How many open folders of a tree row `i` is in: 0 for what is in the folder itself.
    #[must_use]
    pub fn depth(&self, i: usize) -> usize {
        self.levels.as_ref().map_or(0, |levels| levels.depth(i))
    }

    /// The row of the folder that row `i` of a tree is in, if it is in one.
    #[must_use]
    pub fn parent_row(&self, i: usize) -> Option<usize> {
        let depth = self.depth(i).checked_sub(1)?;
        (0..i).rev().find(|&above| self.depth(above) == depth)
    }

    /// The row to select once those of `selection` are gone, with what is in them: the next one, or else the one before.
    #[must_use]
    pub fn beside(&self, selection: &super::tab::Selection) -> Option<&FileEntry> {
        let mut inside: Option<usize> = None;
        let (mut latest, mut after, mut any) = (None, None, false);
        for (i, entry) in self.iter().enumerate() {
            let depth = self.depth(i);
            if inside.is_some_and(|folder| depth > folder) {
                continue;
            }
            let goes = selection.contains(&entry.path);
            inside = goes.then_some(depth);
            if goes {
                (after, any) = (None, true);
            } else {
                latest = Some(entry);
                after = after.or_else(|| latest.filter(|_| any));
            }
        }
        after.or(latest).filter(|_| any)
    }

    /// Every row in display order.
    pub fn iter(&self) -> impl Iterator<Item = &FileEntry> + Clone + '_ {
        (0..self.len()).filter_map(|i| self.get(i))
    }

    /// The index of the row with this path (`findIndex`), compared exactly, unit by unit. The row found last and the
    /// two beside it are tried first (a tab's rows never hold a path twice), then every row.
    pub fn position_of(&self, path: &Path) -> Option<usize> {
        let path = path.as_os_str();
        let last = self.found.0.load(AtomicOrdering::Relaxed);
        let near = [last, last.wrapping_add(1), last.wrapping_sub(1)]
            .into_iter()
            .find(|&at| self.get(at).is_some_and(|e| e.path.as_os_str() == path));
        let at = near.or_else(|| self.iter().position(|e| e.path.as_os_str() == path))?;
        self.found.0.store(at, AtomicOrdering::Relaxed);
        Some(at)
    }

    /// The index of the row at this location: [`Rows::position_of`], and when the path isn't spelled as the row's is
    /// (another case, a closing separator), the row that is the same place. That second look reads every row, so
    /// it is not made in a listing too long for it to go unnoticed. It compares text, so a path that isn't valid
    /// Unicode is found only as the row spells it.
    pub fn row_of(&self, path: &Path) -> Option<usize> {
        /// The most rows read one by one for a path spelled another way.
        const MOST_COMPARED: usize = 5_000;
        self.position_of(path).or_else(|| {
            let path = path.to_str()?;
            (self.len() <= MOST_COMPARED)
                .then(|| {
                    self.iter().position(|entry| {
                        entry
                            .path
                            .to_str()
                            .is_some_and(|own| glint_model::paths::same_path(own, path))
                    })
                })
                .flatten()
        })
    }

    /// Whether `other` is these very rows: the same entries in the same order (shared, not compared).
    pub fn same_lists(&self, other: &Rows) -> bool {
        let same_order = match (&self.order, &other.order) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.entries, &other.entries) && same_order
    }

    /// Group headers and lines when the list is grouped.
    pub fn groups(&self) -> Option<&GroupLayout> {
        self.groups.as_deref()
    }

    /// Whether these rows are the listing's own entries untouched (the fast, default case).
    #[cfg(test)]
    pub fn is_identity(&self) -> bool {
        self.order.is_none() && self.groups.is_none()
    }

    /// The entries the rows are drawn from, shared: the listing's own, or the grouped copy.
    pub(super) fn shared(&self) -> &Arc<[FileEntry]> {
        &self.entries
    }

    /// The rows of a selection, in display order.
    ///
    /// A selection that is a run of these rows (Shift, Select all) is those rows, taken as they are. Otherwise a few
    /// selected items are each looked for by their own path (a compare a row, most settled by the lengths alone); many
    /// are found in one pass over the rows that ends at the last of them. None of them hashes every row's path to ask
    /// the selection about it, which cost 2.5 ms for each press of an arrow key in a folder of 100,000, and 4 ms for
    /// Select all.
    ///
    /// In a tree, what is in a chosen folder isn't among them: it goes where its folder goes, and a copy of both would
    /// have it twice.
    pub fn chosen<'a>(&'a self, selection: &super::tab::Selection) -> Vec<&'a FileEntry> {
        const FEW: usize = 4;
        if self.levels.is_some() {
            return self.outermost(selection);
        }
        if let Some((first, last)) = selection.paths.run_in(self) {
            return (first..=last).filter_map(|i| self.get(i)).collect();
        }
        let wanted = selection.len();
        if wanted == 0 {
            return Vec::new();
        }
        if wanted <= FEW {
            let mut found: Vec<(usize, &FileEntry)> = selection
                .iter()
                .filter_map(|path| {
                    let at = self.position_of(path)?;
                    Some((at, self.get(at)?))
                })
                .collect();
            found.sort_by_key(|(at, _)| *at);
            return found.into_iter().map(|(_, entry)| entry).collect();
        }
        let mut found = Vec::with_capacity(wanted.min(self.len()));
        for entry in self.iter() {
            if selection.contains(&entry.path) {
                found.push(entry);
                if found.len() == wanted {
                    break;
                }
            }
        }
        found
    }

    /// The rows of a selection that aren't in another row of it. What is in a folder comes right after it.
    fn outermost<'a>(&'a self, selection: &super::tab::Selection) -> Vec<&'a FileEntry> {
        let mut found = Vec::new();
        let mut inside: Option<usize> = None;
        for (i, entry) in self.iter().enumerate() {
            let depth = self.depth(i);
            if inside.is_some_and(|folder| depth > folder) {
                continue;
            }
            inside = None;
            if selection.contains(&entry.path) {
                inside = Some(depth);
                found.push(entry);
            }
        }
        found
    }
}

/// Whether a filter, a sort or a grouping reads the entries' marks (`tag:`… in the box, a sort by label, tags or
/// comment, Group by Label): only then are the marks read and handed to the rows.
pub(super) fn reads_marks(filter: &str, sort: Sort, then: Then, group: Grouping) -> bool {
    let by_mark = |sort: Sort| glint_model::columns::MARK_SORTS.contains(&sort.key);
    group.by.reads_marks()
        || by_mark(sort)
        || then.iter().any(by_mark)
        || glint_model::entries::has_marks_filter(filter)
}

/// Whether a sort or a grouping goes by what files say of themselves (date taken, dimensions, duration, artist, album):
/// only then is every row's read and handed to the rows.
pub(super) fn reads_media(sort: Sort, then: Then, group: Grouping) -> bool {
    let by_media = |sort: Sort| glint_model::columns::MEDIA_SORTS.contains(&sort.key);
    group.by.reads_media() || by_media(sort) || then.iter().any(by_media)
}

/// An entry's marks out of the map handed in (by its path); one not in it has none known.
fn marks_reader(map: &HashMap<PathBuf, glint_model::marks::Marks>) -> Box<MarksOf<'_>> {
    Box::new(move |entry| map.get(&entry.path))
}

/// The properties that a sort and a grouping go by: only then is every row's value read and handed to the rows.
pub(super) fn reads_props(sort: Sort, then: Then, group: Grouping) -> Vec<PropId> {
    let mut ids = Vec::new();
    for sort in std::iter::once(sort).chain(then.iter()) {
        if let SortKey::Property(id) = sort.key {
            ids.push(id);
        }
    }
    if let GroupBy::Column(ColumnId::Property(id)) = group.by
        && !ids.contains(&id)
    {
        ids.push(id);
    }
    ids
}

/// Makes the rows for `entries` under `spec`. `now` is the time for Group by date (ms since the epoch).
///
/// The steps, in order: sort (skipped for the engine's own order), hide hidden items, narrow by the filter, then group.
#[must_use]
pub fn build_rows(entries: &Arc<[FileEntry]>, spec: &RowSpec, now: i64) -> Rows {
    build_rows_while(entries, spec, now, &|| true)
}

/// [`build_rows`] for as long as `wanted` says so: a big folder's rows are made on a background thread, and the box
/// has other text before a slow build is done (every key typed starts one). Asked every few thousand entries and
/// before the sort; once it says no, what comes back is the listing as it is, to be thrown away.
pub(super) fn build_rows_while(
    entries: &Arc<[FileEntry]>,
    spec: &RowSpec,
    now: i64,
    wanted: &dyn Fn() -> bool,
) -> Rows {
    if let Some(tree) = &spec.tree {
        return tree::build(entries, spec, tree, now, wanted);
    }
    let by_default = order_is_the_listings(spec);
    // `matcher` is `None` for text that filters nothing (empty, or asking the models).
    let of = spec.marked.as_ref().map(|m| marks_reader(&m.marks));
    let mark_reads = spec
        .marked
        .as_ref()
        .zip(of.as_deref())
        .map(|(m, of)| MarkReads { of, labels: &m.labels });
    let test = match &of {
        Some(of) => matcher_marks(&spec.filter, None, Some(&**of), now),
        None => matcher(&spec.filter, None),
    };
    let (mut hidden, mut other_kinds) = (0usize, 0usize);
    let diffs = spec.diffs.as_ref().map(|d| &d.comparison.diffs);
    let narrowing = test.is_some()
        || !spec.show_hidden
        || spec.left_out != LeftOut::default()
        || spec.choosing.is_some()
        || diffs.is_some();

    let mut order: Option<Vec<u32>> = None;
    if narrowing {
        let Some(kept) = kept_positions(entries, spec, test.as_ref(), diffs, &|_| false, wanted) else {
            return Rows::identity(entries.clone());
        };
        (hidden, other_kinds) = (kept.hidden, kept.other_kinds);
        // Nothing was left out and the order is the engine's: the listing is the rows.
        if kept.order.len() != entries.len() || !by_default {
            order = Some(kept.order);
        }
    } else if !by_default {
        order = Some(
            (0..entries.len())
                .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
                .collect(),
        );
    }

    let measured = spec.sizes.as_ref().map(RowSizes::reader);
    if !by_default {
        if !wanted() {
            return Rows::identity(entries.clone());
        }
        if let Some(order) = order.as_mut() {
            let size_of = measured.as_ref().map(|f| -> &SizeOf { f });
            sort_order(entries, order, spec, size_of, mark_reads);
        }
    }

    let sorted = Rows {
        entries: entries.clone(),
        order: order.map(Arc::from),
        groups: None,
        inside: None,
        levels: None,
        hidden,
        other_kinds,
        found: Hint::default(),
        id: new_id(),
    };
    if spec.group.by == GroupBy::None {
        return with_lines(sorted, spec);
    }
    with_lines(grouped(&sorted, spec, now, mark_reads), spec)
}

/// Whether the rows are in the order the engine sent the listing in. Two can have one name, in the Recycle Bin, and the
/// engine doesn't know the sorts behind the first.
pub(super) fn order_is_the_listings(spec: &RowSpec) -> bool {
    spec.presorted
        && spec.folders == Folders::First
        && spec.sort.key == SortKey::Name
        && !spec.sort.desc
        && spec.then.is_empty()
}

/// `rows` with the lines found inside files under their rows, when the search found any.
fn with_lines(rows: Rows, spec: &RowSpec) -> Rows {
    match spec.inside.as_ref().filter(|inside| inside.lines) {
        Some(inside) => with_hits(rows, inside),
        None => rows,
    }
}

/// `sorted` as an order over the listing's own entries, split into the groups of `spec`: no row is copied.
fn grouped<'s>(sorted: &Rows, spec: &'s RowSpec, now: i64, mark_reads: Option<MarkReads<'_, 's>>) -> Rows {
    let shown: Vec<&FileEntry> = sorted.iter().collect();
    let group_size = spec.sizes.as_ref().map(|s| {
        let sizes = s.sizes.clone();
        move |e: &FileEntry| -> Option<u64> { sizes.get(&e.name).copied() }
    });
    let said = spec.media.as_ref().map(|media| &*media.0);
    let facts_of = said.map(|said| move |e: &FileEntry| said.get(&e.path));
    let said = spec.props.as_ref();
    let props_of = said.map(|said| move |e: &FileEntry, id: PropId| said.of(e, id));
    let GroupedOrder {
        order: picked,
        headers,
        lines,
        line_of,
    } = group_order_marked(
        &shown,
        spec.group,
        now,
        group_size.as_ref().map(|f| -> &GroupSizeOf { f }),
        Reads {
            facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
            marks: mark_reads,
            props: props_of.as_ref().map(|f| -> &PropsOf { f }),
            ..Reads::default()
        },
    );
    let in_entries = |at: usize| -> u32 {
        match &sorted.order {
            Some(order) => order.get(at).copied().unwrap_or(u32::MAX),
            None => u32::try_from(at).unwrap_or(u32::MAX),
        }
    };
    let mut order: Vec<u32> = picked.into_iter().map(in_entries).collect();
    let mut layout = GroupLayout {
        headers,
        lines,
        line_of,
        hit_lines: Vec::new(),
        sections: None,
        put_away: Vec::new(),
    };
    if layout
        .headers
        .iter()
        .any(|header| spec.closed.contains(group_name(header)))
    {
        order = close(&order, &mut layout, &spec.closed);
    }
    Rows {
        entries: sorted.entries.clone(),
        order: Some(Arc::from(order)),
        groups: Some(Arc::new(layout)),
        inside: None,
        levels: None,
        hidden: sorted.hidden,
        other_kinds: sorted.other_kinds,
        found: Hint::default(),
        id: new_id(),
    }
}

/// Takes the items of the groups named in `closed` out of `order`, and their lines out of `layout`. What is left of the
/// order comes back.
fn close(order: &[u32], layout: &mut GroupLayout, closed: &BTreeSet<String>) -> Vec<u32> {
    let number = |at: usize| i32::try_from(at).unwrap_or(i32::MAX);
    let mut left = Vec::with_capacity(order.len());
    layout.lines.clear();
    layout.line_of.clear();
    for (group, header) in layout.headers.iter_mut().enumerate() {
        let items = order.get(header.first..header.first + header.count).unwrap_or_default();
        header.first = left.len();
        layout.lines.push(-1 - number(group));
        if closed.contains(group_name(header)) {
            layout.put_away.push(Arc::from(items));
            continue;
        }
        layout.put_away.push(Arc::default());
        for &item in items {
            layout.line_of.push(number(layout.lines.len()));
            layout.lines.push(number(left.len()));
            left.push(item);
        }
    }
    left
}

/// The entries that stay in a narrowed list.
struct Kept {
    /// Their positions in the listing, in its order.
    order: Vec<u32>,
    /// How many were left out for being hidden, or what [`RowSpec::left_out`] says.
    hidden: usize,
    /// How many were left out only for being what a dialog doesn't ask for.
    other_kinds: usize,
}

/// Which entries pass the hidden, comparison, filter and dialog tests of `spec`; one that `holds` says holds a row
/// passes the filter. `None` once `wanted` says no.
fn kept_positions(
    entries: &[FileEntry],
    spec: &RowSpec,
    test: Option<&EntryTest<'_>>,
    diffs: Option<&HashMap<String, DiffStatus>>,
    holds: &dyn Fn(usize) -> bool,
    wanted: &dyn Fn() -> bool,
) -> Option<Kept> {
    let (mut hidden, mut other_kinds) = (0usize, 0usize);
    let mut order = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        if i % 8192 == 0 && !wanted() {
            return None;
        }
        if !shows(entry, spec.show_hidden, spec.left_out) {
            hidden += 1;
            continue;
        }
        if diffs.is_some_and(|d| d.get(&entry.lower) == Some(&DiffStatus::Same)) {
            continue;
        }
        // The box's words are looked for in names here; a file found by what is in it needn't be named so
        // (the search's filters were applied to it when it was found).
        let by_contents = spec.inside.as_ref().is_some_and(|inside| inside.found_inside(entry));
        if !by_contents && test.is_some_and(|test| !test(entry)) && !holds(i) {
            continue;
        }
        if spec.choosing.as_ref().is_some_and(|choosing| !choosing.lists(entry)) {
            other_kinds += 1;
            continue;
        }
        order.push(u32::try_from(i).unwrap_or(u32::MAX));
    }
    Some(Kept {
        order,
        hidden,
        other_kinds,
    })
}

/// Puts `order` (positions in `entries`) in the order of `spec`'s sort. A stable sort, so ties keep the engine's
/// name order.
///
/// A sort that compares names (by name, or any sort whose ties go by name) makes every name's natural-order key
/// once and compares those: reading each name's digit runs again at every comparison cost most of the time of
/// sorting a big folder.
fn sort_order<'s>(
    entries: &[FileEntry],
    order: &mut Vec<u32>,
    spec: &'s RowSpec,
    size_of: Option<&SizeOf>,
    marks: Option<MarkReads<'_, 's>>,
) {
    /// A row on its way into place: its entry, where it is in `entries`, and where it started in the sort.
    struct Slot<'e> {
        entry: &'e FileEntry,
        index: u32,
        start: usize,
    }
    fn entry_in<'a>(slot: &'a Slot<'_>) -> &'a FileEntry {
        slot.entry
    }
    let mut slots: Vec<Slot> = order
        .iter()
        .filter_map(|&index| entries.get(index as usize).map(|entry| (index, entry)))
        .enumerate()
        .map(|(start, (index, entry))| Slot { entry, index, start })
        .collect();
    let by_name_too = spec.then.iter().any(|sort| sort.key == SortKey::Name);
    let by_names = !spec.presorted || spec.sort.key == SortKey::Name || by_name_too;
    let keys = if by_names {
        NameKeys::new(slots.iter().map(|slot| slot.entry.lower.as_str()))
    } else {
        None
    };
    let name_order = |a: &Slot, b: &Slot| match &keys {
        Some(keys) => keys
            .compare(a.start, b.start)
            .then_with(|| a.entry.name.cmp(&b.entry.name)),
        None => by_name(a.entry, b.entry),
    };
    // What the files say, once handed in. A date taken of 0 says nothing, as in the Date taken column: that photo
    // goes by its date modified.
    let said = spec.media.as_ref().map(|media| &*media.0);
    let facts_of = said.map(|said| move |e: &FileEntry| said.get(&e.path));
    let taken_of = said.map(|said| move |e: &FileEntry| said.get(&e.path).and_then(|f| f.taken).filter(|&ms| ms != 0));
    let said = spec.props.as_ref();
    let props_of = said.map(|said| move |e: &FileEntry, id: PropId| said.of(e, id));
    let reads = Reads {
        size_of,
        taken_of: taken_of.as_ref().map(|f| -> &TakenOf { f }),
        facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
        marks,
        props: props_of.as_ref().map(|f| -> &PropsOf { f }),
    };
    if spec.then.is_empty() {
        slots.sort_by(entry_order_by(
            spec.sort,
            spec.folders,
            spec.presorted,
            reads,
            entry_in,
            name_order,
        ));
    } else {
        // Each on its own says when two are alike: only behind the last one do the names decide.
        let sorts = std::iter::once(spec.sort).chain(spec.then.iter());
        let orders: Vec<_> = sorts
            .map(|sort| entry_order_by(sort, spec.folders, true, reads, entry_in, &name_order))
            .collect();
        slots.sort_by(|a, b| {
            let first = orders.iter().map(|order| order(a, b)).find(|order| order.is_ne());
            first.unwrap_or_else(|| {
                if spec.presorted {
                    std::cmp::Ordering::Equal
                } else {
                    name_order(a, b)
                }
            })
        });
    }
    *order = slots.iter().map(|slot| slot.index).collect();
}

/// `rows` with what a search found inside files: each file's matching lines under its row (the first
/// [`HITS_SHOWN`], then a count of the rest). Rows that aren't grouped are put in the search's parts, each under
/// its header: the files found by name (in their order), then the ones found by a comment or a tag (`in_comments.rs`
/// marks them), then the ones found by their contents alone. A grouped list keeps its groups.
fn with_hits(rows: Rows, inside: &RowInside) -> Rows {
    let Placement {
        headers,
        slots,
        order,
        sections,
    } = place_rows(&rows, inside);
    let count = rows.len();
    let placed = Rows {
        entries: rows.entries.clone(),
        order,
        groups: None,
        inside: None,
        levels: None,
        hidden: rows.hidden,
        other_kinds: rows.other_kinds,
        found: Hint::default(),
        id: new_id(),
    };
    let mut lines: Vec<i32> = Vec::with_capacity(slots.len());
    let mut line_of: Vec<i32> = vec![0; count];
    let mut hit_lines: Vec<HitLine> = Vec::new();
    for slot in slots {
        match slot {
            Slot::Header(i) => lines.push(-1 - i32::try_from(i).unwrap_or(0)),
            Slot::Row(row) => {
                if let Some(line) = line_of.get_mut(row) {
                    *line = i32::try_from(lines.len()).unwrap_or(i32::MAX);
                }
                lines.push(i32::try_from(row).unwrap_or(i32::MAX));
                push_hit_lines(&placed, row, inside, &mut lines, &mut hit_lines);
            }
        }
    }
    // Nothing to add: the rows as they were (a search whose files all went, say).
    if hit_lines.is_empty() && sections.is_none() {
        return rows;
    }
    // The lines under each row, by the row's place on screen: a copy of the map per view would keep it from
    // being changed in place while the search runs.
    let row_hits: Arc<[Arc<[Hit]>]> = (0..count)
        .map(|i| {
            let entry = match &placed.order {
                Some(order) => order.get(i).and_then(|at| placed.entries.get(*at as usize)),
                None => placed.entries.get(i),
            };
            entry
                .and_then(|entry| entry.path.to_str())
                .and_then(|path| inside.hits.get(path))
                .cloned()
                .unwrap_or_else(|| Arc::from(Vec::new()))
        })
        .collect();
    Rows {
        groups: Some(Arc::new(GroupLayout {
            headers,
            lines,
            line_of,
            hit_lines,
            sections,
            put_away: rows.groups.map_or_else(Vec::new, |groups| groups.put_away.clone()),
        })),
        inside: Some(row_hits),
        ..placed
    }
}

/// Where each row goes, and the headers between them: (row or header) in display order.
enum Slot {
    Header(usize),
    Row(usize),
}

/// How a search with lines inside files lays out its rows.
struct Placement {
    headers: Vec<GroupHeader>,
    slots: Vec<Slot>,
    /// The rows' new order, when the parts moved them.
    order: Option<Arc<[u32]>>,
    sections: Option<Sections>,
}

/// Lays `rows` out under `inside`'s parts: a grouped list keeps its groups, any other is put in the search's parts.
fn place_rows(rows: &Rows, inside: &RowInside) -> Placement {
    let count = rows.len();
    let index_of = |i: usize| -> u32 {
        match &rows.order {
            Some(order) => order.get(i).copied().unwrap_or(u32::MAX),
            None => u32::try_from(i).unwrap_or(u32::MAX),
        }
    };
    let mut headers: Vec<GroupHeader> = Vec::new();
    let mut slots: Vec<Slot> = Vec::new();
    let mut order: Option<Arc<[u32]>> = rows.order.clone();
    let mut sections = None;
    if let Some(layout) = rows.groups.as_deref() {
        headers.clone_from(&layout.headers);
        for &at in &layout.lines {
            if at >= 0 {
                slots.push(Slot::Row(at.unsigned_abs() as usize));
            } else if at > HIT_BASE {
                slots.push(Slot::Header(at.unsigned_abs() as usize - 1));
            }
        }
    } else {
        let (mut named, mut commented, mut found): (Vec<u32>, Vec<u32>, Vec<u32>) =
            (Vec::new(), Vec::new(), Vec::new());
        for i in 0..count {
            let entry = rows.get(i);
            let by_contents = entry.is_some_and(|entry| inside.found_inside(entry));
            let by_comment = by_contents && entry.is_some_and(|entry| inside.found_by_comment(entry));
            if by_comment {
                commented.push(index_of(i));
            } else if by_contents {
                found.push(index_of(i));
            } else {
                named.push(index_of(i));
            }
        }
        if found.is_empty() && commented.is_empty() {
            slots.extend((0..count).map(Slot::Row));
        } else {
            // Each part: its header (when it has rows), then its rows, which follow one another in the new order.
            let mut part = |label: &str, rows: usize, first: usize| -> Option<usize> {
                if rows == 0 {
                    return None;
                }
                headers.push(GroupHeader {
                    label: label.to_string(),
                    count: rows,
                    size: 0,
                    first,
                    hint: None,
                });
                slots.push(Slot::Header(headers.len() - 1));
                slots.extend((first..first + rows).map(Slot::Row));
                Some(headers.len() - 1)
            };
            let names_header = part("Names", named.len(), 0);
            let comments_header = part("In comments", commented.len(), named.len());
            let inside_header = part("Inside files", found.len(), named.len() + commented.len());
            sections = Some(Sections {
                names: names_header,
                comments: comments_header,
                inside: inside_header.unwrap_or(usize::MAX),
            });
            named.append(&mut commented);
            named.append(&mut found);
            order = Some(Arc::from(named));
        }
    }
    Placement {
        headers,
        slots,
        order,
        sections,
    }
}

/// The lines under row `row`: its first [`HITS_SHOWN`] hits (all of them when it is expanded), then a count of the
/// rest.
fn push_hit_lines(placed: &Rows, row: usize, inside: &RowInside, lines: &mut Vec<i32>, hit_lines: &mut Vec<HitLine>) {
    let hits = placed
        .get(row)
        .and_then(|entry| inside.hits_in(entry))
        .map_or(0, |hits| hits.len());
    let shown = if placed.get(row).is_some_and(|entry| inside.shows_every_hit(entry)) {
        hits
    } else {
        hits.min(HITS_SHOWN)
    };
    let row_number = u32::try_from(row).unwrap_or(u32::MAX);
    for hit in 0..shown {
        lines.push(HIT_BASE - i32::try_from(hit_lines.len()).unwrap_or(0));
        hit_lines.push(HitLine {
            row: row_number,
            hit: u32::try_from(hit).unwrap_or(0),
            more: 0,
        });
    }
    if hits > shown {
        lines.push(HIT_BASE - i32::try_from(hit_lines.len()).unwrap_or(0));
        hit_lines.push(HitLine {
            row: row_number,
            hit: u32::try_from(shown).unwrap_or(0),
            more: u32::try_from(hits - shown).unwrap_or(u32::MAX),
        });
    }
}

#[cfg(test)]
mod tests;
