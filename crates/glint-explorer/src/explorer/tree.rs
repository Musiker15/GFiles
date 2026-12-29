//! The tree ([`ViewMode::Tree`]): folders that open in place, their contents under their row.
//!
//! A tab in this view keeps which folders are open and what is in them ([`Tree`]). `rows/tree.rs` puts that between the
//! listing's rows. The open folders are watched as the folder itself is, and each is read again when it changes. Which
//! were open is remembered for a place until the app ends, so Back brings the tree back as it was.

use super::actions_types::SizeRun;
use super::model::Explorer;
use super::moved::path_along;
use super::nav::failure_notice;
use super::rows::{RowSizes, RowTree};
use super::source::Fut;
use super::tab::{PathSet, Selection, Tab};
use super::types::{ExplorerEvent, ListError, ListKind, Listed, TabId, ViewMode};
use glint_model::entries::{FileEntry, is_recycled};
use glint_model::location::{Location, Moves};
use glint_model::paths::into_text;
use gpui_kit::Context;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How many open folders of a tree are watched: each takes a handle and a thread of its own.
const WATCHED_MOST: usize = 32;
/// How many places' open folders are remembered.
const PLACES_KEPT: usize = 64;
/// How long an open folder waits that changed while it was read, before it is read once more.
const READ_AGAIN_AFTER: Duration = Duration::from_millis(400);

/// The open folders of a tab.
#[derive(Default)]
pub(super) struct Tree {
    /// The place they are in ([`Location::fold_key`]).
    place: String,
    /// The tab shows them.
    shown: bool,
    open: BTreeMap<PathBuf, Branch>,
    /// What the rows are made of, until something in it changes.
    rows: Option<Arc<RowTree>>,
    /// The listing and what is in the open folders as one list, for whoever last asked for it.
    whole: RefCell<Option<Whole>>,
    awaited: Option<Awaited>,
}

/// Items to select once an open folder that is being read again has them: one renamed just now.
struct Awaited {
    items: Vec<PathBuf>,
    /// What was selected as they were asked for. Whoever goes on meanwhile isn't called back.
    selection: Selection,
}

/// [`Tab::shared_with_branches`], and what it was made of.
struct Whole {
    listed: Arc<[FileEntry]>,
    rows: Arc<RowTree>,
    all: Arc<[FileEntry]>,
}

/// An open folder.
#[derive(Default)]
struct Branch {
    /// What is in it, once it was read.
    entries: Option<Arc<[FileEntry]>>,
    /// The number of the read under way.
    reading: Option<u64>,
    /// It changed since that began.
    changed: bool,
}

/// Which folders were open, by place.
#[derive(Default)]
pub(super) struct Remembered {
    places: HashMap<String, (u64, Vec<PathBuf>)>,
    /// Numbers the changes, and the reads.
    turn: u64,
}

impl Remembered {
    fn next(&mut self) -> u64 {
        self.turn += 1;
        self.turn
    }

    fn keep(&mut self, place: &str, open: Vec<PathBuf>) {
        if open.is_empty() {
            self.places.remove(place);
            return;
        }
        let turn = self.next();
        self.places.insert(place.to_owned(), (turn, open));
        if self.places.len() > PLACES_KEPT
            && let Some(oldest) = self.places.iter().min_by_key(|(_, (turn, _))| *turn)
        {
            let oldest = oldest.0.clone();
            self.places.remove(&oldest);
        }
    }
}

impl Remembered {
    /// Takes the places, and what was open in them, along.
    pub(super) fn follow(&mut self, moves: &Moves) {
        self.places = std::mem::take(&mut self.places)
            .into_iter()
            .map(|(place, (turn, mut open))| {
                for path in &mut open {
                    path_along(path, moves);
                }
                (place_along(place, moves), (turn, open))
            })
            .collect();
    }
}

impl Tree {
    /// Takes the open folders along. Whether any has another path, which is to be read there.
    pub(super) fn follow(&mut self, moves: &Moves) -> bool {
        self.place = place_along(std::mem::take(&mut self.place), moves);
        let went = self.open.keys().any(|path| moves.path(path).is_some());
        if went {
            self.open = std::mem::take(&mut self.open)
                .into_iter()
                .map(|(path, branch)| match moves.path(&path) {
                    Some(there) => (there, Branch::default()),
                    None => (path, branch),
                })
                .collect();
            self.rows = None;
        }
        went
    }
}

impl Tree {
    /// Takes the items that `went` out of the open folders, and those of the open folders that went. Whether there were
    /// any.
    pub(super) fn take_out(&mut self, went: impl Fn(&Path) -> bool) -> bool {
        let open = self.open.len();
        self.open.retain(|path, _| !went(path));
        let mut any = self.open.len() < open;
        for branch in self.open.values_mut() {
            let Some(entries) = &mut branch.entries else { continue };
            if entries.iter().any(|entry| went(&entry.path)) {
                *entries = entries.iter().filter(|entry| !went(&entry.path)).cloned().collect();
                any = true;
            }
        }
        if any {
            self.rows = None;
        }
        any
    }
}

/// The key of the place `place` was, where it is now.
fn place_along(place: String, moves: &Moves) -> String {
    moves
        .text(&place)
        .map_or(place, |there| Location::from_path(there).fold_key())
}

/// Whether `entry` can be opened in place: a folder that isn't in the Recycle Bin.
#[must_use]
pub fn can_branch(entry: &FileEntry) -> bool {
    entry.dir && !is_recycled(entry)
}

/// What is in the open folder at `path`, by paths that go through it. One of Windows' old links, which don't let anyone
/// look into them, is read where it points to, and its entries come with the paths there.
fn entries_in(path: &Path, listed: &Listed) -> Arc<[FileEntry]> {
    let far = |entry: &FileEntry| glint_model::paths::is_network_path(&into_text(&entry.path));
    let in_place = |entry: &FileEntry| entry.path.parent() == Some(path) || far(entry);
    if listed.archive.is_some() || listed.entries.first().is_none_or(in_place) {
        return listed.entries.clone();
    }
    let here = listed.entries.iter().cloned().map(|mut entry| {
        entry.path = path.join(entry.path.file_name().unwrap_or_default());
        entry
    });
    here.collect()
}

impl Tab {
    /// Whether its rows are a tree: in that view, and not of a search.
    #[must_use]
    pub fn shows_tree(&self) -> bool {
        self.view == ViewMode::Tree && self.find.is_none()
    }

    /// Whether the folder at `path` is open in the tree.
    #[must_use]
    pub fn has_branch(&self, path: &Path) -> bool {
        self.tree.shown && self.tree.open.contains_key(path)
    }

    /// The folders open in the tree.
    pub fn open_branches(&self) -> impl Iterator<Item = &Path> {
        let open = self.tree.open.keys().filter(|_| self.tree.shown);
        open.map(PathBuf::as_path)
    }

    /// The entries of the folder, and of those open in it.
    pub fn every_entry(&self) -> impl Iterator<Item = &FileEntry> + Clone {
        let open = self.tree.open.values().filter(|_| self.tree.shown);
        let inside = open.filter_map(|branch| branch.entries.as_deref()).flatten();
        self.entries().iter().chain(inside)
    }

    /// [`Self::every_entry`] in one list: the listing itself where nothing is open in it.
    #[must_use]
    pub fn shared_with_branches(&self) -> Arc<[FileEntry]> {
        let listed = self.shared_entries().unwrap_or_else(|| Arc::from(Vec::new()));
        let Some(rows) = self.row_tree() else {
            return listed;
        };
        let mut whole = self.tree.whole.borrow_mut();
        // Whoever asks tells by the list's address whether it is another one.
        if let Some(known) = whole.as_ref()
            && Arc::ptr_eq(&known.listed, &listed)
            && Arc::ptr_eq(&known.rows, &rows)
        {
            return known.all.clone();
        }
        let all: Arc<[FileEntry]> = listed.iter().chain(rows.entries()).cloned().collect();
        *whole = Some(Whole {
            listed,
            rows,
            all: all.clone(),
        });
        all
    }

    /// The items are to be selected as soon as an open folder has them.
    pub(super) fn await_in_tree(&mut self, items: Vec<PathBuf>) {
        if self.tree.shown {
            let selection = self.selection.clone();
            self.tree.awaited = Some(Awaited { items, selection });
        }
    }

    /// The open folders to watch.
    pub(super) fn watched_branches(&self) -> impl Iterator<Item = &Path> {
        self.branches_on_disk().take(WATCHED_MOST)
    }

    fn branches_on_disk(&self) -> impl Iterator<Item = &Path> {
        // Nothing in an archive changes by itself.
        let on_disk = self.archive().is_none();
        let open = self.tree.open.keys().filter(move |_| self.tree.shown && on_disk);
        open.map(PathBuf::as_path)
    }

    /// What the rows are made of, for a tab that shows a tree with something open in it.
    pub(super) fn row_tree(&self) -> Option<Arc<RowTree>> {
        self.tree.rows.clone().filter(|_| self.shows_tree())
    }
}

impl Explorer {
    /// Opens the folder at `path` in the tree of `tab`, or closes it.
    pub fn toggle_branch(&mut self, tab: TabId, path: &Path, cx: &mut Context<Self>) {
        if self.tabs.get(&tab).is_some_and(|tab| tab.has_branch(path)) {
            self.close_branch(tab, path, cx);
        } else {
            self.open_branch(tab, path, cx);
        }
    }

    /// Opens the folder at `path` in the tree of `tab`: its contents come under its row once they are read.
    pub fn open_branch(&mut self, id: TabId, path: &Path, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id).filter(|tab| tab.tree.shown) else {
            return;
        };
        if tab.tree.open.contains_key(path) {
            return;
        }
        tab.tree.open.insert(path.to_path_buf(), Branch::default());
        self.read_branch(id, path, cx);
        self.branches_changed(id, cx);
    }

    /// Closes the folder at `path` in the tree of `tab`, with those open in it. What was selected in it no longer is:
    /// the folder is instead.
    pub fn close_branch(&mut self, id: TabId, path: &Path, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id).filter(|tab| tab.tree.open.contains_key(path)) else {
            return;
        };
        tab.tree.open.retain(|open, _| !open.starts_with(path));
        tab.tree.rows = None;
        tab.tree.awaited = None;
        let within = |item: &Path| item != path && item.starts_with(path);
        let hidden = tab.selection.iter().any(within) || tab.selection.focus().is_some_and(within);
        if hidden {
            let kept: Vec<&Path> = tab.selection.iter().filter(|item| !within(item)).collect();
            let kept = if kept.is_empty() { vec![path] } else { kept };
            let selection = Selection {
                paths: Arc::new(kept.into_iter().collect()),
                anchor: Some(path.to_path_buf()),
                focus: Some(path.to_path_buf()),
            };
            self.apply_selection(id, selection, cx);
        }
        self.branches_changed(id, cx);
        self.rebuild_rows(id, cx);
    }

    /// Another folder is open, or one less.
    fn branches_changed(&mut self, id: TabId, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(&id) {
            let open = tab.tree.open.keys().cloned().collect();
            self.trees.keep(&tab.tree.place, open);
        }
        self.sync_watches();
        cx.notify();
    }

    /// Before the rows of `tab` are made: it may have come to another place, or to the tree, or have left it.
    pub(super) fn follow_tree(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let shows = tab.shows_tree();
        if !shows && !tab.tree.shown {
            // It isn't one, and wasn't: by far the most tabs.
            return;
        }
        let place = tab.location.fold_key();
        // What the old place had open is watched until the watches are gone through again.
        let left = tab.tree.place != place && tab.tree.shown;
        if tab.tree.place != place {
            tab.tree = Tree {
                place,
                ..Tree::default()
            };
        }
        let turned = shows != tab.tree.shown;
        if turned {
            tab.tree.shown = shows;
            if shows {
                for path in self.trees.places.get(&tab.tree.place).iter().flat_map(|(_, open)| open) {
                    tab.tree.open.entry(path.clone()).or_default();
                }
                self.read_branches(id, cx);
            }
        }
        if left || turned {
            self.sync_watches();
        }
        let Some(tab) = self.tabs.get(&id).filter(|tab| shows && tab.tree.rows.is_none()) else {
            return;
        };
        let open = tab.tree.open.iter().filter_map(|(path, branch)| {
            let sizes = self.size_run(&Location::from_path(path)).map(|run| RowSizes {
                version: run.version,
                sizes: run.sizes.clone(),
            });
            Some((path.as_path(), branch.entries.as_ref()?, sizes))
        });
        let rows = RowTree::of(open).map(Arc::new);
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.tree.rows = rows;
        }
    }

    /// Reads every open folder of `tab` again.
    pub(super) fn read_branches(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id).filter(|tab| tab.tree.shown) else {
            return;
        };
        for path in tab.tree.open.keys().cloned().collect::<Vec<_>>() {
            self.read_branch(id, &path, cx);
        }
    }

    /// `folder` changed on disk: the trees on screen that have it open read it again.
    pub(super) fn reread_branches_at(&mut self, folder: &str, cx: &mut Context<Self>) {
        let changed: Vec<(TabId, PathBuf)> = self
            .visible_tabs()
            .into_iter()
            .filter_map(|id| self.tabs.get(&id))
            .flat_map(|tab| tab.branches_on_disk().map(move |path| (tab.id, path)))
            .filter(|(_, path)| glint_model::merged::shows(path, folder))
            .map(|(id, path)| (id, path.to_path_buf()))
            .collect();
        for (id, path) in changed {
            self.read_branch(id, &path, cx);
        }
    }

    /// Reads an open folder. One read at a time: what changes meanwhile is read a moment after it.
    fn read_branch(&mut self, id: TabId, path: &Path, cx: &mut Context<Self>) {
        let number = self.trees.next();
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(branch) = tab.tree.open.get_mut(path) else {
            return;
        };
        if branch.reading.is_some() {
            branch.changed = true;
            return;
        }
        branch.reading = Some(number);
        let path = path.to_path_buf();
        let reading: Fut<Result<Listed, ListError>> = self.source.list(&Location::from_path(&path));
        cx.spawn(async move |this, cx| {
            let result = reading.await;
            let again = this
                .update(cx, |this, cx| this.branch_read(id, &path, number, result, cx))
                .unwrap_or(false);
            if again {
                cx.background_executor().timer(READ_AGAIN_AFTER).await;
                this.update(cx, |this, cx| this.read_branch(id, &path, cx)).ok();
            }
        })
        .detach();
    }

    /// An open folder was read. Whether it is to be read once more.
    fn branch_read(
        &mut self,
        id: TabId,
        path: &Path,
        number: u64,
        result: Result<Listed, ListError>,
        cx: &mut Context<Self>,
    ) -> bool {
        // Closed meanwhile, or closed and opened again, or the tab went somewhere else.
        let Some(tab) = self.tabs.get_mut(&id) else {
            return false;
        };
        let Some(branch) = tab.tree.open.get_mut(path).filter(|b| b.reading == Some(number)) else {
            return false;
        };
        branch.reading = None;
        let changed = std::mem::take(&mut branch.changed);
        match result {
            Ok(mut listed) => {
                listed.entries = entries_in(path, &listed);
                let known = branch.entries.is_some();
                // Every folder in it is read again with the one around it, and mostly nothing is new.
                let is_new = branch.entries.as_deref() != Some(&*listed.entries);
                if is_new {
                    branch.entries = Some(listed.entries.clone());
                    tab.tree.rows = None;
                }
                self.size_branch(id, path, &listed, cx);
                self.select_awaited(id, path, cx);
                if is_new {
                    self.rebuild_rows(id, cx);
                }
                if known {
                    // What the files say of themselves may be new where the listing isn't.
                    cx.emit(ExplorerEvent::ListingChanged { tab: id, same: true });
                }
                if is_new {
                    self.tab_changed(id, cx);
                }
            }
            Err(error) => {
                let known = branch.entries.is_some();
                if known && error.kind != ListKind::Gone {
                    // What was read before stays, as it does for the folder itself.
                    return changed;
                }
                if !known {
                    let folder = Location::from_path(path);
                    if let Some(notice) = failure_notice(error.kind, &error.message, &folder, id, None) {
                        cx.emit(ExplorerEvent::Notice(notice));
                    }
                }
                self.close_branch(id, path, cx);
                return false;
            }
        }
        changed
    }

    /// The open folder at `path` was read: what was to be selected in it is, and what is gone no longer is.
    fn select_awaited(&mut self, id: TabId, path: &Path, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let branch = tab.tree.open.get(path).and_then(|branch| branch.entries.as_deref());
        // It is asked for once: what isn't there now doesn't take the selection later.
        let of_this = |awaited: &mut Awaited| awaited.items.iter().any(|item| item.parent() == Some(path));
        let awaited = tab.tree.awaited.take_if(of_this).filter(|awaited| {
            let (then, now) = (&awaited.selection, &tab.selection);
            tab.renaming.is_none() && then.focus() == now.focus() && Arc::ptr_eq(&then.paths, &now.paths)
        });
        let found: Vec<PathBuf> = branch
            .unwrap_or_default()
            .iter()
            .filter(|entry| {
                awaited
                    .as_ref()
                    .is_some_and(|awaited| awaited.items.contains(&entry.path))
            })
            .map(|entry| entry.path.clone())
            .collect();
        if !found.is_empty() {
            let focus = found.last().cloned();
            let selection = Selection {
                paths: Arc::new(found.iter().map(PathBuf::as_path).collect()),
                anchor: focus.clone(),
                focus,
            };
            self.apply_selection(id, selection, cx);
            self.flash_paths(found, cx);
            return;
        }
        if !tab.selection.iter().any(|item| item.parent() == Some(path)) {
            return;
        }
        let paths = PathSet::listed_among(&tab.selection.paths, tab.every_entry());
        if Arc::ptr_eq(&paths, &tab.selection.paths) {
            return;
        }
        let there = |item: Option<&Path>| item.filter(|item| paths.contains(item)).map(Path::to_path_buf);
        let focus = there(tab.selection.focus()).or_else(|| paths.last().map(Path::to_path_buf));
        let anchor = there(tab.selection.anchor()).or_else(|| focus.clone());
        self.apply_selection(id, Selection { paths, anchor, focus }, cx);
    }

    /// The sizes of an open folder's subfolders, where they cost nothing: an archive's listing has them, and instant
    /// search's index does.
    fn size_branch(&mut self, id: TabId, path: &Path, listed: &Listed, cx: &mut Context<Self>) {
        let folder = Location::from_path(path);
        let number = self.trees.next();
        let run = move |sizes: HashMap<String, u64>, total: u64, elapsed: f64, engine: String, version: u64| SizeRun {
            sizes: Arc::new(sizes),
            total,
            elapsed,
            running: false,
            engine,
            lane: id,
            version,
            run: version,
        };
        if let Some(archive) = &listed.archive {
            let folders = listed.entries.iter().filter(|entry| entry.dir);
            let sizes = folders.map(|entry| (entry.name.clone(), entry.size)).collect();
            let total = listed
                .entries
                .iter()
                .fold(0u64, |sum, entry| sum.saturating_add(entry.size));
            self.actions.run_seq += 1;
            let run = run(sizes, total, 0.0, archive.format.to_string(), self.actions.run_seq);
            self.save_sizes(&folder, Some(run), cx);
            return;
        }
        if !self.indexed_location(&folder) {
            return;
        }
        // Another lane than the tab's: asking for one folder's sizes gives up those asked for before it in the same.
        let asking = self
            .source
            .folder_sizes(&folder.text(), &format!("{id}-tree-{number}"), true);
        cx.spawn(async move |this, cx| {
            let Ok(measured) = asking.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.actions.run_seq += 1;
                let sizes = measured.sizes.into_iter().collect();
                let version = this.actions.run_seq;
                let run = run(sizes, measured.total, measured.elapsed, measured.engine, version);
                this.save_sizes(&folder, Some(run), cx);
            })
            .ok();
        })
        .detach();
    }

    /// The tabs whose tree has `folder` open: its subfolders' sizes are other ones now.
    pub(super) fn branches_measured(&mut self, folder: &Location) -> Vec<TabId> {
        let Location::Disk(path) = folder else {
            return Vec::new();
        };
        let with_it = |tab: &&mut Tab| tab.tree.shown && tab.tree.open.contains_key(path);
        self.tabs
            .values_mut()
            .filter(with_it)
            .map(|tab| {
                tab.tree.rows = None;
                tab.id
            })
            .collect()
    }
}
