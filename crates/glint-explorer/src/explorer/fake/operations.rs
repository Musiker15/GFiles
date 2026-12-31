//! What a test sets up and reads back for file operations, and the fake disk those operations change.

use super::{BIN_STORE, FakeDisk, State, empty_folder, key, sorted};
use crate::explorer::nav::same_item;
use crate::explorer::ops_types::{
    ClipboardFiles, ClipboardMode, Deleting, FileOp, ItemResult, JobKind, MoveItem, NewItem, NewKind, Performed, Taken,
};
use glint_core::held::{Going, Holder};
use glint_core::queue::Origin;
use glint_core::shell::Mover;
use glint_core::shift::{Folder, Shift, Shifted};
use glint_model::cut::Cut;
use glint_model::entries::{FileEntry, RawEntry, attr, with_details};
use glint_model::paths::{RECYCLE_BIN, into_text, name_there, parent_path};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

impl FakeDisk {
    /// Puts files on the clipboard, copied or cut, as another app would.
    pub fn set_clipboard(&self, paths: &[impl AsRef<Path>], mode: ClipboardMode) {
        self.state.borrow_mut().clipboard = Some(ClipboardFiles {
            paths: paths.iter().map(|path| path.as_ref().to_path_buf()).collect(),
            mode,
        });
    }

    /// The files on the clipboard.
    #[must_use]
    pub fn clipboard(&self) -> Option<ClipboardFiles> {
        self.state.borrow().clipboard.clone()
    }

    /// What Paste as link was asked for: the sources and the folder, each time.
    #[must_use]
    pub fn linked(&self) -> Vec<(Vec<PathBuf>, PathBuf)> {
        self.state.borrow().linked.clone()
    }

    /// Makes Paste as link make this kind of link of every file from now on.
    pub fn set_link_kind(&self, kind: glint_core::links::Kind) {
        self.state.borrow_mut().link_kind = Some(kind);
    }

    /// Files are on the clipboard that have no path, by their names, as Outlook puts attachments there.
    pub fn promise_files(&self, names: &[&str]) {
        self.state.borrow_mut().promised = names.iter().map(|name| (*name).to_string()).collect();
    }

    /// A picture or text is on the clipboard: pasting with no files makes a file with this name.
    pub fn set_paste_file(&self, name: Option<&str>) {
        self.state.borrow_mut().paste_file = name.map(str::to_string);
    }

    /// The kinds the New menu has.
    pub fn set_new_kinds(&self, kinds: Vec<NewKind>) {
        self.state.borrow_mut().new_kinds = kinds;
    }

    /// The next New menu file isn't made within the few seconds the app is given.
    pub fn set_new_pending(&self, pending: bool) {
        self.state.borrow_mut().answers.new_pending = pending;
    }

    /// The next use of the clipboard fails with this message (another program holds it).
    pub fn fail_clipboard(&self, message: &str) {
        self.state.borrow_mut().clipboard_fail = Some(message.to_string());
    }

    /// The next file operation fails with this message.
    pub fn fail_next(&self, message: &str) {
        self.state.borrow_mut().fail = Some(message.to_string());
    }

    /// The program `name` has the item at `path` open.
    pub fn open_in(&self, path: &str, name: &str) {
        let holder = Holder {
            id: 7,
            started: 1,
            name: name.to_owned(),
            closes: true,
        };
        self.state.borrow_mut().held.insert(key(path), holder);
    }

    /// No program has the item at `path` open any more.
    pub fn closed_in(&self, path: &str) {
        self.state.borrow_mut().held.remove(&key(path));
    }

    /// What was looked at for programs that have it open, before it went.
    #[must_use]
    pub fn looked_at(&self) -> Vec<(Vec<PathBuf>, Going)> {
        self.state.borrow().looked_at.clone()
    }

    /// An item of more than `bytes` is too big for the Recycle Bin.
    pub fn set_bin_limit(&self, bytes: u64) {
        self.state.borrow_mut().answers.bin_limit = Some(bytes);
    }

    /// The next file operation is cancelled by the person in one of Windows' dialogs: nothing is done and it
    /// says it did not complete.
    pub fn cancel_next(&self) {
        self.state.borrow_mut().answers.cancel = true;
    }

    /// Holds file operations back until the returned sender sends (or is dropped): slow work.
    #[must_use]
    pub fn hold_ops(&self) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().op_gate = Some(wait);
        gate
    }

    /// The copy queue refuses the next job with `error`.
    pub fn fail_queue(&self, error: glint_core::queue::Error) {
        self.state.borrow_mut().queue_error = Some(error);
    }

    /// Every file operation asked for, in order.
    #[must_use]
    pub fn ops(&self) -> Vec<FileOp> {
        self.state.borrow().ops.clone()
    }

    /// Who was to move the items of each of [`Self::ops`].
    #[must_use]
    pub fn movers(&self) -> Vec<Mover> {
        self.state.borrow().movers.clone()
    }

    /// Every job added to the copy queue: kind, sources, destination, how it came.
    #[must_use]
    pub fn queued(&self) -> Vec<(JobKind, Vec<PathBuf>, PathBuf, Origin)> {
        self.state.borrow().queued.clone()
    }

    /// Whether the queue does the copies and moves from now on in place of Windows' engine.
    pub fn let_queue_want(&self, wants: bool) {
        self.state.borrow_mut().queue_wants = wants;
    }

    /// The names in a folder as listed (sorted as the engine sorts them, hidden ones included).
    #[must_use]
    pub fn names(&self, path: &str) -> Vec<String> {
        self.state
            .borrow()
            .folders
            .get(&key(path))
            .map(|f| f.entries.iter().map(|e| e.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Whether something is at `path`.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        entry_of(&self.state.borrow(), path).is_some()
    }

    /// The names in the Recycle Bin.
    #[must_use]
    pub fn bin_names(&self) -> Vec<String> {
        self.names(RECYCLE_BIN)
    }
}

pub(super) fn entry_of(state: &State, path: impl AsRef<Path>) -> Option<FileEntry> {
    let path = path.as_ref();
    // A share is in its server, which is no folder to `Path`.
    let folder = path
        .parent()
        .map_or_else(|| PathBuf::from(parent_path(&into_text(path))), Path::to_path_buf);
    state
        .folders
        .get(&key(&folder))?
        .entries
        .iter()
        .find(|e| same_item(&e.path, path))
        .cloned()
}

/// The last part of the entry's path: its name with every unit (a recycled item's path is its `$R` copy).
pub(super) fn own_name(entry: &FileEntry) -> &OsStr {
    name_there(&entry.path).unwrap_or_default()
}

pub(super) fn taken(state: &State, folder: &Path, name: &OsStr) -> bool {
    state
        .folders
        .get(&key(folder))
        .is_some_and(|f| f.entries.iter().any(|e| own_name(e).eq_ignore_ascii_case(name)))
}

/// Puts a copy of `source` (and everything below it, for a folder) into `folder` under `name`.
pub(super) fn copy_tree(state: &mut State, source: &FileEntry, folder: &Path, name: &OsStr) -> PathBuf {
    let made = with_details(
        RawEntry {
            name: name.to_os_string(),
            dir: source.dir,
            size: source.size,
            modified: source.modified,
            attrs: source.attrs & !(attr::RECYCLED | attr::IN_ARCHIVE),
            ..Default::default()
        },
        folder,
    );
    let path = made.path.clone();
    let target = state.folders.entry(key(folder)).or_insert_with(empty_folder);
    target.entries.push(made);
    target.entries = sorted(std::mem::take(&mut target.entries));
    target.stamp += 1.0;
    if source.dir {
        let children = state
            .folders
            .get(&key(&source.path))
            .map(|f| f.entries.clone())
            .unwrap_or_default();
        state.folders.insert(key(&path), empty_folder());
        for child in children {
            copy_tree(state, &child, &path, own_name(&child));
        }
    }
    path
}

/// Takes the item at `path` off the disk, and everything below it.
pub(super) fn remove_tree(state: &mut State, path: &Path) {
    if let Some(folder) = path.parent().and_then(|parent| state.folders.get_mut(&key(parent))) {
        folder.entries.retain(|e| !same_item(&e.path, path));
        folder.stamp += 1.0;
    }
    let own = key(path);
    let below = format!("{own}\\");
    state.folders.retain(|k, _| *k != own && !k.starts_with(&below));
}

/// "name (2).ext", the way Explorer numbers a name that is taken, and "v1.2 (2)" for a folder, whose whole name is
/// its stem.
pub(super) fn numbered(name: &str, item: NewItem, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    match (item, name.rfind('.')) {
        (NewItem::File, Some(dot)) if dot > 0 => format!("{} ({n}){}", name.cut(..dot), name.cut(dot..)),
        _ => format!("{name} ({n})"),
    }
}

/// Makes a file or folder in `folder`, as `item` says, under the first free numbered name.
///
/// # Errors
///
/// When `folder` isn't on the fake disk, or no free name is found.
pub(super) fn make_numbered(
    state: &mut State,
    folder: impl AsRef<Path>,
    name: &str,
    item: NewItem,
) -> Result<PathBuf, DiskError> {
    let folder = folder.as_ref();
    if !state.folders.contains_key(&key(folder)) {
        return Err(DiskError::NoFolder);
    }
    let dir = item == NewItem::Folder;
    let free = (1..10_000)
        .map(|n| numbered(name, item, n))
        .find(|candidate| !taken(state, folder, OsStr::new(candidate)))
        .ok_or(DiskError::NoFreeName)?;
    let made = with_details(
        RawEntry {
            name: free.into(),
            dir,
            attrs: if dir { attr::DIRECTORY } else { 0 },
            modified: 100,
            ..Default::default()
        },
        folder,
    );
    let path = made.path.clone();
    let target = state.folders.entry(key(folder)).or_insert_with(empty_folder);
    target.entries.push(made);
    target.entries = sorted(std::mem::take(&mut target.entries));
    target.stamp += 1.0;
    if dir {
        state.folders.insert(key(&path), empty_folder());
    }
    Ok(path)
}

/// Does what Windows' file engine would, on the fake disk. A name that's taken is skipped (Windows would ask).
///
/// # Errors
///
/// The message a test set to fail the next operation, or when an item to copy, move, delete or rename isn't on the fake
/// disk, or a rename's name is taken.
pub(super) fn apply(state: &mut State, op: &FileOp) -> Result<Performed, DiskError> {
    if let Some(message) = state.fail.take() {
        return Err(DiskError::Told(message));
    }
    if std::mem::take(&mut state.answers.cancel) {
        return Ok(Performed {
            completed: false,
            items: Vec::new(),
            uncarried: Vec::new(),
        });
    }
    let items = match op {
        FileOp::Copy { sources, dest } => transfer(state, sources, dest, JobKind::Copy)?,
        FileOp::Move { sources, dest } => transfer(state, sources, dest, JobKind::Move)?,
        FileOp::Delete { paths, how, .. } => delete(state, paths, *how)?,
        FileOp::Rename { path, name } => rename(state, path, name)?,
        FileOp::MoveBack { items } => place_back(state, items, Placing::Move)?,
        FileOp::Restore { items, taken } => restore(state, items, *taken)?,
        FileOp::CopyInto { items } => place_back(state, items, Placing::Copy)?,
        FileOp::Purge { paths } => purge(state, paths),
    };
    // As when someone chooses to skip a name that is taken.
    let transfers = matches!(op, FileOp::Copy { .. } | FileOp::Move { .. } | FileOp::MoveBack { .. });
    let skipped = transfers && items.iter().any(|item| item.to.is_none());
    Ok(Performed {
        completed: !skipped,
        items,
        uncarried: Vec::new(),
    })
}

/// Why an operation on the fake disk failed.
#[derive(Debug, thiserror::Error)]
pub(super) enum DiskError {
    /// What a test asked the next operation to say.
    #[error("{0}")]
    Told(String),
    #[error("Can't find “{}”", .0.display())]
    Missing(PathBuf),
    #[error("The system cannot find the path specified")]
    NoFolder,
    #[error("Couldn't find a free name")]
    NoFreeName,
    #[error("A file with that name already exists")]
    NameTaken,
    /// These are too big for the Recycle Bin.
    #[error("Too big for the Recycle Bin")]
    TooBig(Vec<PathBuf>),
    /// The names of these are taken where they go back to from the Recycle Bin.
    #[error("The name is taken")]
    Taken(Vec<MoveItem>),
    /// An operation stopped after some items were done: those, and why it stopped.
    #[error("{why}")]
    Stopped {
        /// The items done before it stopped.
        done: Vec<ItemResult>,
        /// Why it stopped.
        why: Box<DiskError>,
    },
}

/// `why` after `done`, keeping what was done when there is any.
fn stopped(done: Vec<ItemResult>, why: DiskError) -> DiskError {
    if done.is_empty() {
        why
    } else {
        DiskError::Stopped {
            done,
            why: Box::new(why),
        }
    }
}

/// Copies or moves `sources` into `dest`, as `kind` says. A folder whose name another folder has there goes into that one,
/// item by item, and any other item whose name is taken is skipped.
///
/// # Errors
///
/// When a source isn't on the fake disk.
pub(super) fn transfer(
    state: &mut State,
    sources: &[PathBuf],
    dest: &Path,
    kind: JobKind,
) -> Result<Vec<ItemResult>, DiskError> {
    let mut items = Vec::new();
    for from in sources {
        let Some(entry) = entry_of(state, from) else {
            return Err(stopped(items, DiskError::Missing(from.clone())));
        };
        if kind == JobKind::Copy && from.parent().is_some_and(|folder| key(folder) == key(dest)) {
            let name = beside(state, dest, &entry);
            items.push(ItemResult {
                from: from.clone(),
                to: Some(copy_tree(state, &entry, dest, &name)),
            });
            continue;
        }
        let there = entry_of(state, dest.join(own_name(&entry)));
        let another = there.filter(|there| there.dir && entry.dir && !same_item(&there.path, from));
        if let Some(there) = another {
            items.extend(merge(state, from, &there.path, kind)?);
            continue;
        }
        if taken(state, dest, own_name(&entry)) {
            items.push(ItemResult {
                from: from.clone(),
                to: None,
            });
            continue;
        }
        let to = copy_tree(state, &entry, dest, own_name(&entry));
        if kind == JobKind::Move {
            remove_tree(state, from);
        }
        items.push(ItemResult {
            from: from.clone(),
            to: Some(to),
        });
    }
    Ok(items)
}

/// Copies or moves what is in the folder `from` into the folder `into`, item by item, as `kind` says. A folder that a
/// move left nothing in goes.
///
/// # Errors
///
/// Those of [`transfer`].
fn merge(state: &mut State, from: &Path, into: &Path, kind: JobKind) -> Result<Vec<ItemResult>, DiskError> {
    let inside = |state: &State| -> Vec<PathBuf> {
        let folder = state.folders.get(&key(from));
        let entries = folder.into_iter().flat_map(|folder| &folder.entries);
        entries.map(|item| item.path.clone()).collect()
    };
    let items = transfer(state, &inside(state), into, kind)?;
    if kind == JobKind::Move && inside(state).is_empty() {
        remove_tree(state, from);
    }
    Ok(items)
}

/// The name Windows gives a copy of `entry` in `folder`, which it is in: "notes - Copy.txt", then "notes - Copy (2).txt".
fn beside(state: &State, folder: &Path, entry: &FileEntry) -> OsString {
    let name = into_text(own_name(entry));
    let dot = name
        .rfind('.')
        .filter(|&dot| dot > 0 && !entry.dir)
        .unwrap_or(name.len());
    let (stem, ext) = (name.cut(..dot), name.cut(dot..));
    let copies = (1..).map(|n| match n {
        1 => format!("{stem} - Copy{ext}"),
        n => format!("{stem} - Copy ({n}){ext}"),
    });
    let free = copies.map(OsString::from).find(|name| !taken(state, folder, name));
    free.unwrap_or_default()
}

/// Moves `paths` to the fake Recycle Bin, or deletes them for good, as `how` says.
///
/// # Errors
///
/// When a path isn't on the fake disk, or is too big for the Recycle Bin, after the others went.
pub(super) fn delete(state: &mut State, paths: &[PathBuf], how: Deleting) -> Result<Vec<ItemResult>, DiskError> {
    let (mut items, mut too_big) = (Vec::new(), Vec::new());
    for from in paths {
        let Some(entry) = entry_of(state, from) else {
            return Err(stopped(items, DiskError::Missing(from.clone())));
        };
        if how == Deleting::ForGood {
            remove_tree(state, from);
            items.push(ItemResult {
                from: from.clone(),
                to: None,
            });
            continue;
        }
        if state.answers.bin_limit.is_some_and(|limit| entry.size > limit) {
            too_big.push(from.clone());
            continue;
        }
        state.bin_seq += 1;
        let name = own_name(&entry).to_os_string();
        let mut staged = OsString::from(format!("$R{}", state.bin_seq));
        staged.push(&name);
        let stored = copy_tree(state, &entry, Path::new(BIN_STORE), &staged);
        remove_tree(state, from);
        let listed = with_details(
            RawEntry {
                name,
                path: Some(stored.clone()),
                dir: entry.dir,
                size: entry.size,
                modified: 500,
                created: entry.created,
                attrs: attr::RECYCLED | if entry.dir { attr::DIRECTORY } else { 0 },
                origin: from.parent().map(Path::to_path_buf),
            },
            BIN_STORE,
        );
        let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
        bin.entries.push(listed);
        bin.entries = sorted(std::mem::take(&mut bin.entries));
        bin.stamp += 1.0;
        items.push(ItemResult {
            from: from.clone(),
            to: Some(stored),
        });
    }
    if too_big.is_empty() {
        Ok(items)
    } else {
        Err(stopped(items, DiskError::TooBig(too_big)))
    }
}

/// Gives `path` the name `name`, in the same folder.
///
/// # Errors
///
/// When `path` isn't on the fake disk, or its folder already has an item named `name`.
pub(super) fn rename(state: &mut State, path: &Path, name: &OsStr) -> Result<Vec<ItemResult>, DiskError> {
    let entry = entry_of(state, path).ok_or_else(|| DiskError::Missing(path.to_path_buf()))?;
    let folder = path.parent().ok_or_else(|| DiskError::Missing(path.to_path_buf()))?;
    if taken(state, folder, name) {
        return Err(DiskError::NameTaken);
    }
    let to = copy_tree(state, &entry, folder, name);
    remove_tree(state, path);
    Ok(vec![ItemResult {
        from: path.to_path_buf(),
        to: Some(to),
    }])
}

/// Takes `back` out of the fake Recycle Bin. For one whose name is taken, `how` says what to do. A folder goes into one
/// that has its name, without a question.
///
/// # Errors
///
/// When an item isn't on the fake disk, or its name is taken and `how` is to ask, after the others went back.
pub(super) fn restore(state: &mut State, back: &[MoveItem], how: Taken) -> Result<Vec<ItemResult>, DiskError> {
    let (mut ready, mut waiting, mut replaced) = (Vec::new(), Vec::new(), Vec::new());
    for item in back {
        let mut item = item.clone();
        let is_folder = |path: &Path| entry_of(state, path).is_some_and(|entry| entry.dir);
        let merges = is_folder(&item.path) && is_folder(&item.folder.join(&item.name));
        match how {
            _ if merges || !taken(state, &item.folder, &item.name) => ready.push(item),
            Taken::Ask => waiting.push(item),
            Taken::Replace => {
                let there = item.folder.join(&item.name);
                replaced.extend(delete(state, &[there], Deleting::ToRecycleBin)?);
                ready.push(item);
            }
            Taken::KeepBoth => {
                let name = into_text(&item.name);
                let free = (2..10_000)
                    .map(|n| OsString::from(numbered(&name, NewItem::File, n)))
                    .find(|free| !taken(state, &item.folder, free));
                item.name = free.ok_or(DiskError::NoFreeName)?;
                ready.push(item);
            }
        }
    }
    let mut items = place_back(state, &ready, Placing::Restore)?;
    items.extend(replaced);
    if waiting.is_empty() {
        Ok(items)
    } else {
        Err(stopped(items, DiskError::Taken(waiting)))
    }
}

/// What happens to the files an operation puts back where they were.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Placing {
    /// Moved back by undo.
    Move,
    /// Taken out of the Recycle Bin.
    Restore,
    /// Copied back by undo, leaving the originals.
    Copy,
}

/// Makes `folder` again, and those it is in, where they are gone.
///
/// # Errors
///
/// When no folder above it is on the fake disk.
fn make_again(state: &mut State, folder: &Path) -> Result<(), DiskError> {
    if entry_of(state, folder).is_some() || state.folders.contains_key(&key(folder)) {
        return Ok(());
    }
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Err(DiskError::NoFolder);
    };
    make_again(state, parent)?;
    make_numbered(state, parent, &into_text(name), NewItem::Folder).map(drop)
}

/// Puts `back` into the folders the items name; one whose name is taken there is skipped, unless both are folders. What
/// is restored goes into such a folder item by item, each told as the folder that it came in. An undo and a restore
/// make a folder again that is gone.
///
/// # Errors
///
/// When an item isn't on the fake disk, or its folder can't be made again.
pub(super) fn place_back(state: &mut State, back: &[MoveItem], placing: Placing) -> Result<Vec<ItemResult>, DiskError> {
    let mut items = Vec::new();
    for item in back {
        let Some(entry) = entry_of(state, &item.path) else {
            return Err(stopped(items, DiskError::Missing(item.path.clone())));
        };
        if placing != Placing::Copy {
            make_again(state, &item.folder)?;
        }
        let went = |to: Option<PathBuf>| ItemResult {
            from: item.path.clone(),
            to,
        };
        match entry_of(state, item.folder.join(&item.name)) {
            Some(there) if !(there.dir && entry.dir) => items.push(went(None)),
            Some(there) if placing == Placing::Restore => {
                let came = merge(state, &item.path, &there.path, JobKind::Move)?;
                items.extend(came.into_iter().map(|came| went(came.to)));
            }
            _ => {
                items.push(went(Some(copy_tree(state, &entry, &item.folder, &item.name))));
                if placing != Placing::Copy {
                    remove_tree(state, &item.path);
                }
            }
        }
        if placing == Placing::Restore && entry_of(state, &item.path).is_none() {
            let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
            bin.entries.retain(|e| !same_item(&e.path, &item.path));
            bin.stamp += 1.0;
        }
    }
    Ok(items)
}

/// Removes `paths` from the fake Recycle Bin for good.
pub(super) fn purge(state: &mut State, paths: &[PathBuf]) -> Vec<ItemResult> {
    let mut items = Vec::new();
    for from in paths {
        remove_tree(state, from);
        let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
        bin.entries.retain(|e| !same_item(&e.path, from));
        bin.stamp += 1.0;
        items.push(ItemResult {
            from: from.clone(),
            to: None,
        });
    }
    items
}

/// [`glint_core::shift::shift`] on the fake disk.
pub(super) fn shifted(state: &mut State, shift: &Shift) -> Shifted {
    let mut done = Shifted::default();
    let mut made: Vec<PathBuf> = Vec::new();
    for folder in &shift.make {
        let (above, name) = (folder.path.parent(), folder.path.file_name());
        let (Some(above), Some(name)) = (above, name) else {
            continue;
        };
        if state.folders.contains_key(&key(&folder.path)) {
            continue;
        }
        if taken(state, above, name) {
            // As on a real disk, where a file has the name: what was made before it goes again.
            for folder in &made {
                remove_tree(state, folder);
            }
            done.failed
                .push((folder.path.clone(), std::io::ErrorKind::AlreadyExists.into()));
            return done;
        }
        match make_numbered(state, above, &into_text(name), NewItem::Folder) {
            Ok(path) => made.insert(0, path),
            Err(error) => {
                done.failed.push((folder.path.clone(), std::io::Error::other(error)));
                return done;
            }
        }
    }
    for (from, to) in &shift.moves {
        let dest = to.parent().unwrap_or(to);
        // A name alone brings nothing to another drive.
        if from.components().next() != to.components().next() {
            done.failed
                .push((from.clone(), std::io::ErrorKind::CrossesDevices.into()));
            continue;
        }
        match entry_of(state, from) {
            // As Windows says it: no folder comes to be by a move.
            Some(_) if !state.folders.contains_key(&key(dest)) => {
                done.failed.push((from.clone(), std::io::ErrorKind::NotFound.into()));
            }
            Some(entry) if !taken(state, dest, to.file_name().unwrap_or_default()) => {
                copy_tree(state, &entry, dest, to.file_name().unwrap_or_default());
                remove_tree(state, from);
                done.back.moves.push((to.clone(), from.clone()));
            }
            found => {
                let why = found.map_or(std::io::ErrorKind::NotFound, |_| std::io::ErrorKind::AlreadyExists);
                done.failed.push((from.clone(), why.into()));
            }
        }
    }
    if done.back.moves.is_empty() && !shift.moves.is_empty() {
        made.drain(..).for_each(|folder| remove_tree(state, &folder));
    }
    for folder in &shift.remove {
        if state
            .folders
            .get(&key(folder))
            .is_some_and(|there| there.entries.is_empty())
        {
            remove_tree(state, folder);
            done.back.make.insert(0, Folder::new(folder.clone()));
        }
    }
    done.back.remove = made;
    done
}
