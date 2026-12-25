//! The rows of a tree: a folder's listing with the contents of its open folders under their rows, level by level.
//!
//! Each level is narrowed and sorted by itself, as a listing of its own would be. Nothing is copied: an index past the
//! listing's end is one of what is in the open folders, counted from one folder to the next ([`Extra`]).

use super::{
    Hint, MarkReads, RowSizes, RowSpec, Rows, SizeOf, kept_positions, marks_reader, matcher, matcher_marks, new_id,
    order_is_the_listings, sort_order,
};
use glint_model::entries::FileEntry;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is in the open folders of a tree. Equal when it is the very same one, so a spec compare walks nothing.
#[derive(Debug)]
pub struct RowTree {
    id: u64,
    extra: Arc<Extra>,
    branches: HashMap<PathBuf, Branch>,
}

/// The entries of every open folder, one folder after the other.
#[derive(Debug, Default)]
pub(super) struct Extra {
    /// Each folder's, with the number of those before it.
    parts: Vec<(usize, Arc<[FileEntry]>)>,
    len: usize,
}

impl Extra {
    pub(super) fn get(&self, at: usize) -> Option<&FileEntry> {
        let part = self.parts.partition_point(|(from, _)| *from <= at).checked_sub(1)?;
        let (from, entries) = self.parts.get(part)?;
        entries.get(at - from)
    }
}

/// One open folder.
#[derive(Debug)]
struct Branch {
    entries: Arc<[FileEntry]>,
    /// How many entries of other folders are before its own in [`Extra`].
    from: usize,
    /// Its subfolders as they were measured, if they were.
    sizes: Option<RowSizes>,
}

impl PartialEq for RowTree {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl RowTree {
    /// The tree with these folders open, or `None` when there are none.
    pub(in crate::explorer) fn of<'a>(
        open: impl IntoIterator<Item = (&'a Path, &'a Arc<[FileEntry]>, Option<RowSizes>)>,
    ) -> Option<Self> {
        let mut extra = Extra::default();
        let mut branches = HashMap::new();
        for (folder, entries, sizes) in open {
            let from = extra.len;
            // An empty folder would stand where the next one begins.
            if !entries.is_empty() {
                extra.parts.push((from, entries.clone()));
            }
            extra.len += entries.len();
            let entries = entries.clone();
            branches.insert(folder.to_path_buf(), Branch { entries, from, sizes });
        }
        (!branches.is_empty()).then(|| Self {
            id: new_id(),
            extra: Arc::new(extra),
            branches,
        })
    }

    /// Every entry of the open folders.
    pub(in crate::explorer) fn entries(&self) -> impl Iterator<Item = &FileEntry> {
        self.extra.parts.iter().flat_map(|(_, entries)| entries.iter())
    }

    /// How many entries the open folders have.
    pub(in crate::explorer) fn len(&self) -> usize {
        self.extra.len
    }

    fn branch(&self, entry: &FileEntry) -> Option<&Branch> {
        // Only a folder's path is looked up: files are most of what there is.
        entry.dir.then(|| self.branches.get(&entry.path)).flatten()
    }
}

/// Where the rows past the listing's end are, and how deep each row is.
#[derive(Debug)]
pub(super) struct Levels {
    pub(super) extra: Arc<Extra>,
    depths: Box<[u16]>,
}

impl Levels {
    /// How many folders of the tree row `i` is in.
    pub(super) fn depth(&self, i: usize) -> usize {
        self.depths.get(i).copied().map_or(0, usize::from)
    }
}

/// One level: its entries, and where they start among all of them.
struct Level<'a> {
    entries: &'a [FileEntry],
    base: usize,
    sizes: Option<&'a RowSizes>,
    depth: u16,
    /// The open folder whose level this is, and the level it is in.
    of: Option<(&'a Path, &'a Level<'a>)>,
}

impl Level<'_> {
    /// Whether it is in the folder at `path`. Some of Windows' old links hold the folder they are in, and so
    /// themselves.
    fn is_in(&self, path: &Path) -> bool {
        self.of.is_some_and(|(own, around)| own == path || around.is_in(path))
    }
}

/// What is the same for every level.
struct Build<'a> {
    spec: &'a RowSpec,
    tree: &'a RowTree,
    /// How many entries the listing has.
    listed: usize,
    now: i64,
    wanted: &'a dyn Fn() -> bool,
}

/// The rows of one level and all below it, and what the level itself left out.
struct Made {
    rows: Vec<(u32, u16)>,
    hidden: usize,
    other_kinds: usize,
}

/// The rows of `entries` with the open folders of `tree` under theirs. The listing as it is once `wanted` says no.
pub(super) fn build(
    entries: &Arc<[FileEntry]>,
    spec: &RowSpec,
    tree: &RowTree,
    now: i64,
    wanted: &dyn Fn() -> bool,
) -> Rows {
    let build = Build {
        spec,
        tree,
        listed: entries.len(),
        now,
        wanted,
    };
    let top = Level {
        entries,
        base: 0,
        sizes: spec.sizes.as_ref(),
        depth: 0,
        of: None,
    };
    let Some(made) = build.level(&top) else {
        return Rows::identity(entries.clone());
    };
    let (order, depths): (Vec<u32>, Vec<u16>) = made.rows.into_iter().unzip();
    Rows {
        entries: entries.clone(),
        order: Some(order.into()),
        groups: None,
        inside: None,
        levels: Some(Arc::new(Levels {
            extra: tree.extra.clone(),
            depths: depths.into(),
        })),
        hidden: made.hidden,
        other_kinds: made.other_kinds,
        found: Hint::default(),
        id: new_id(),
    }
}

impl Build<'_> {
    fn level(&self, level: &Level<'_>) -> Option<Made> {
        let mut below: HashMap<usize, Vec<(u32, u16)>> = HashMap::new();
        for (at, entry) in level.entries.iter().enumerate() {
            let Some(branch) = self.tree.branch(entry).filter(|_| !level.is_in(&entry.path)) else {
                continue;
            };
            let inner = Level {
                entries: &branch.entries,
                base: self.listed + branch.from,
                sizes: branch.sizes.as_ref(),
                depth: level.depth.saturating_add(1),
                of: Some((&entry.path, level)),
            };
            below.insert(at, self.level(&inner)?.rows);
        }

        let spec = self.spec;
        let of = spec.marked.as_ref().map(|marked| marks_reader(&marked.marks));
        let marks = spec.marked.as_ref().zip(of.as_deref()).map(|(marked, of)| MarkReads {
            of,
            labels: &marked.labels,
        });
        let test = match &of {
            Some(of) => matcher_marks(&spec.filter, None, Some(&**of), self.now),
            None => matcher(&spec.filter, None),
        };
        // The other pane's folder has nothing beside what is further down here.
        let diffs = spec.diffs.as_ref().filter(|_| level.depth == 0);
        let diffs = diffs.map(|diffs| &diffs.comparison.diffs);
        // A folder stays that has something in it the filter lets through.
        let holds = |at: usize| below.get(&at).is_some_and(|rows| !rows.is_empty());
        let mut kept = kept_positions(level.entries, spec, test.as_ref(), diffs, &holds, self.wanted)?;
        if !order_is_the_listings(spec) {
            let measured = level.sizes.map(RowSizes::reader);
            let size_of = measured.as_ref().map(|size_of| -> &SizeOf { size_of });
            sort_order(level.entries, &mut kept.order, spec, size_of, marks);
        }

        let mut rows = Vec::with_capacity(kept.order.len());
        for at in kept.order {
            let base = u32::try_from(level.base).unwrap_or(u32::MAX);
            rows.push((base.saturating_add(at), level.depth));
            if let Some(inner) = below.remove(&(at as usize)) {
                rows.extend(inner);
            }
        }
        Some(Made {
            rows,
            hidden: kept.hidden,
            other_kinds: kept.other_kinds,
        })
    }
}
