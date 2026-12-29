//! What is copied, moved, renamed and deleted on a device. Windows' copy engine does it, with its progress and its
//! questions, but for two things that it can't be left to do:
//!
//! - A move. It deletes a folder even when it couldn't copy what is in it. So the items are copied, and the originals of
//!   those that arrived are deleted.
//! - A copy from one place on a device to another. It reads and writes at the same time, which a device refuses. So the
//!   items come to this PC, and go back from here.

use super::io_error;
use super::turns::{For, turns};
use crate::archive::clean_name;
use crate::archive::extract::{self, Extraction};
use crate::fsx::{self, lowercase};
use crate::shell::{Back, Done, Error, FileOp, Performed, Taken, forget_gone, in_front, in_sta};
use glint_model::paths::{Keeper, into_text, is_device_path, name_there, volume_of};
use glint_win::CallError;
use glint_win::shell::ShellItem;
use glint_win::shell::copy_engine::{CopyEngine, Flags};
use glint_win::shell::device::{self, DeviceItem};
use glint_win::text::exact_path;
use glint_win::window::Hwnd;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;

/// An item to copy, and where its copy goes.
struct Going {
    from: PathBuf,
    folder: PathBuf,
    /// The copy's name, which the copy gets on a device. On a disk it may need another one ([`Going::name`]).
    called: OsString,
}

impl Going {
    /// `sources`, each to go into `folder` under its own name.
    fn into(sources: Vec<PathBuf>, folder: &Path) -> Vec<Self> {
        let going = |from: PathBuf| Going {
            folder: folder.to_owned(),
            called: name_there(&from).unwrap_or_default().to_owned(),
            from,
        };
        sources.into_iter().map(going).collect()
    }

    /// The name the copy gets where it goes. A device's names can hold what Windows' can't.
    fn name(&self) -> OsString {
        if !is_there(&self.from) || is_there(&self.folder) {
            return self.called.clone();
        }
        clean_name(&into_text(&self.called)).map_or_else(|| self.called.clone(), OsString::from)
    }

    /// Whether the item is on the device that it goes to.
    fn stays_there(&self) -> bool {
        let device = |path: &Path| volume_of(&into_text(path)).to_lowercase();
        is_there(&self.from) && device(&self.from) == device(&self.folder)
    }
}

impl From<Back> for Going {
    fn from(back: Back) -> Self {
        Going {
            from: back.path,
            folder: back.folder,
            called: back.name,
        }
    }
}

/// The device or the storage of one that `op` would take away. The views don't offer it: all that is on the device would go.
fn takes_storage(op: &FileOp) -> Option<&Path> {
    let leaving: Vec<&Path> = match op {
        FileOp::Move { sources: paths, .. } | FileOp::Delete { paths, .. } | FileOp::Purge { paths } => {
            paths.iter().map(PathBuf::as_path).collect()
        }
        FileOp::MoveBack { items } | FileOp::Restore { items, .. } => {
            items.iter().map(|item| item.path.as_path()).collect()
        }
        FileOp::Copy { .. } | FileOp::CopyInto { .. } | FileOp::Rename { .. } => Vec::new(),
    };
    let is_storage = |path: &Path| is_there(path) && Keeper::of_item(&into_text(path)).is_some();
    leaving.into_iter().find(|path| is_storage(path))
}

/// What Windows leaves out when it does the delete `op`. A device has no Recycle Bin, so it asks before each, whatever
/// Settings say. Only what was asked about is purged.
pub(super) fn unasked(op: &FileOp) -> Flags {
    if matches!(op, FileOp::Purge { .. }) {
        Flags::NO_CONFIRMATION
    } else {
        Flags::NONE
    }
}

/// Whether `path` is on a device.
fn is_there(path: &Path) -> bool {
    is_device_path(&into_text(path))
}

/// `op` in two: what is on a phone, a camera or a player or goes to one, and the rest, which can be recycled and moved by a
/// rename as ever. The Shelf holds items of both.
pub(crate) fn by_place(op: FileOp) -> (Option<FileOp>, Option<FileOp>) {
    let parts = |paths: Vec<PathBuf>, op: &dyn Fn(Vec<PathBuf>) -> FileOp| {
        let (there, here): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_there(path));
        let op = |paths: Vec<PathBuf>| (!paths.is_empty()).then(|| op(paths));
        (op(there), op(here))
    };
    let is_all_there = match op {
        FileOp::Copy { sources, dest } if !is_there(&dest) => {
            return parts(sources, &|sources| FileOp::Copy {
                sources,
                dest: dest.clone(),
            });
        }
        FileOp::Move { sources, dest } if !is_there(&dest) => {
            return parts(sources, &|sources| FileOp::Move {
                sources,
                dest: dest.clone(),
            });
        }
        FileOp::Delete { paths, how, confirm } => {
            return parts(paths, &|paths| FileOp::Delete { paths, how, confirm });
        }
        FileOp::Purge { paths } => return parts(paths, &|paths| FileOp::Purge { paths }),
        FileOp::Copy { .. } | FileOp::Move { .. } => true,
        FileOp::Rename { ref path, .. } => is_there(path),
        FileOp::MoveBack { ref items } | FileOp::Restore { ref items, .. } | FileOp::CopyInto { ref items } => {
            items.iter().any(|item| is_there(&item.path) || is_there(&item.folder))
        }
    };
    if is_all_there {
        (Some(op), None)
    } else {
        (None, Some(op))
    }
}

/// What a path is found by, in any case.
fn key(path: &Path) -> OsString {
    lowercase(path.as_os_str())
}

/// Does `op`, with items or a folder that are on a device.
///
/// # Errors
///
/// When an item isn't there, a name is taken, there is no room on this PC for what only passes through it, or Windows'
/// copy engine fails. What was done before that is in the error.
pub(crate) fn file_op(owner: isize, op: FileOp) -> Result<Performed, Error> {
    if let Some(storage) = takes_storage(&op) {
        return Err(Error::Item {
            path: into_text(storage),
            error: windows::core::Error::from_hresult(ERROR_ACCESS_DENIED.to_hresult()).into(),
        });
    }
    let unasked = unasked(&op);
    in_sta(move || match op {
        FileOp::Copy { sources, dest } => {
            // Pasted where they came from, they get names of their own, as on a disk.
            let is_own = |source: &PathBuf| source.parent().is_some_and(|folder| key(folder) == key(&dest));
            let flags = if sources.iter().all(is_own) {
                Flags::RENAME_ON_COLLISION
            } else {
                Flags::NONE
            };
            let items = Going::into(sources, &dest);
            Ok(copied(owner, &items, flags)?.performed(&items))
        }
        FileOp::CopyInto { items } => {
            let items: Vec<Going> = items.into_iter().map(Going::from).collect();
            Ok(copied(owner, &items, Flags::NONE)?.performed(&items))
        }
        FileOp::Move { mut sources, dest } => {
            sources.retain(|source| source.parent().is_none_or(|folder| key(folder) != key(&dest)));
            moved(owner, &Going::into(sources, &dest), Flags::NONE)
        }
        FileOp::MoveBack { items } => {
            let items: Vec<Going> = items.into_iter().map(Going::from).collect();
            moved(owner, &items, Flags::NONE)
        }
        FileOp::Restore { items, taken } => restored(owner, items, taken),
        FileOp::Delete { paths, .. } | FileOp::Purge { paths } => deleted(owner, &paths, unasked),
        FileOp::Rename { path, name } => renamed(owner, path, &name),
    })?
}

/// Where the items went that were copied.
struct Went {
    /// False when the person stopped it, or skipped an item.
    completed: bool,
    /// Each item that has a copy now, with the copy: those asked for, and those in the folders among them.
    done: Vec<(PathBuf, PathBuf)>,
    /// The folders on this PC that a folder went into, by their [`key`].
    were_there: HashSet<OsString>,
    /// Items asked for that a device has under one name, by their [`key`]: which of them arrived isn't known.
    unsure: HashSet<OsString>,
}

impl Went {
    /// The copies by the [`key`] of what they were made of.
    fn by_original(&self) -> HashMap<OsString, &Path> {
        let copies = self.done.iter();
        copies.map(|(from, to)| (key(from), to.as_path())).collect()
    }

    /// The copies made of `items`. For a folder that went into one of its name, they are those of what is in it, as Undo
    /// must not take away what was there.
    fn performed(&self, items: &[Going]) -> Performed {
        let asked: HashSet<OsString> = items.iter().map(|item| key(&item.from)).collect();
        let was_there = |folder: &Path| self.were_there.contains(&key(folder));
        let counts = |from: &Path, to: &Path| {
            !was_there(to) && (asked.contains(&key(from)) || to.parent().is_some_and(was_there))
        };
        let done = self.done.iter().filter(|(from, to)| counts(from, to));
        Performed {
            completed: self.completed,
            items: done
                .map(|(from, to)| Done {
                    from: from.clone(),
                    to: Some(to.clone()),
                })
                .collect(),
            uncarried: Vec::new(),
        }
    }
}

/// Copies `items`: those that stay on their device by way of this PC, and the others straight.
///
/// # Errors
///
/// When an item or a folder isn't there, there is no room on this PC for what passes through it, or Windows' copy engine
/// fails.
fn copied(owner: isize, items: &[Going], flags: Flags) -> Result<Went, Error> {
    let (around, straight): (Vec<&Going>, Vec<&Going>) = items.iter().partition(|item| item.stays_there());
    let mut went = copy(owner, &straight, flags)?;
    if went.completed && !around.is_empty() {
        let halfway = extract::new_folder(Extraction::Copy).map_err(fsx::Error::from)?;
        let back = by_way_of(&halfway, owner, &around, flags);
        extract::remove_tree(&halfway);
        let back = back?;
        went.completed = back.completed;
        went.done.extend(back.done);
        went.unsure.extend(back.unsure);
    }
    Ok(went)
}

/// Copies `items` into the new folder `halfway` on this PC, and from there to where they go.
///
/// # Errors
///
/// The same as [`copied`]'s.
fn by_way_of(halfway: &Path, owner: isize, items: &[&Going], flags: Flags) -> Result<Went, Error> {
    let mut coming = Vec::new();
    for (number, item) in items.iter().enumerate() {
        // Each in a folder of its own, as two of them can have one name.
        let folder = halfway.join(number.to_string());
        std::fs::create_dir(&folder).map_err(fsx::Error::Folder)?;
        coming.push(Going {
            from: item.from.clone(),
            folder,
            called: item.called.clone(),
        });
    }
    let here = copy(owner, &coming.iter().collect::<Vec<_>>(), Flags::NONE)?;
    let mut there = Went {
        completed: false,
        done: Vec::new(),
        were_there: HashSet::new(),
        unsure: here.unsure.clone(),
    };
    if here.completed {
        let arrived = here.by_original();
        let going = items.iter().filter_map(|item| {
            Some(Going {
                from: arrived.get(&key(&item.from))?.to_path_buf(),
                folder: item.folder.clone(),
                called: item.called.clone(),
            })
        });
        let going: Vec<Going> = going.collect();
        there = Went {
            unsure: there.unsure,
            ..copy(owner, &going.iter().collect::<Vec<_>>(), flags)?
        };
        let copies: HashMap<OsString, PathBuf> = there.done.iter().map(|(from, to)| (key(from), to.clone())).collect();
        let all_the_way = |(from, here): (PathBuf, PathBuf)| Some((from, copies.get(&key(&here))?.clone()));
        there.done = here.done.into_iter().filter_map(all_the_way).collect();
    }
    Ok(there)
}

/// Has Windows' copy engine copy `items`.
///
/// # Errors
///
/// When an item or a folder isn't there, or the engine fails.
fn copy(owner: isize, items: &[&Going], flags: Flags) -> Result<Went, Error> {
    let mut went = Went {
        completed: true,
        done: Vec::new(),
        were_there: HashSet::new(),
        unsure: HashSet::new(),
    };
    if items.is_empty() {
        return Ok(went);
    }
    let engine = engine(owner, flags | Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
    let mut folders = HashMap::new();
    // Windows has long names where the path asked for can have an 8.3 one.
    let mut asked_as = HashMap::new();
    for item in items {
        let folder = match folders.entry(item.folder.as_path()) {
            Entry::Occupied(folder) => folder.into_mut(),
            Entry::Vacant(folder) => folder.insert(shell_item(&item.folder)?),
        };
        let from = shell_item(&item.from)?;
        if let Some(path) = from.path()
            && let Some(twin) = asked_as.insert(key(&path), item.from.as_path())
        {
            went.unsure.extend([key(twin), key(&item.from)]);
        }
        let name = item.name();
        if !is_there(&item.folder) && flags != Flags::RENAME_ON_COLLISION {
            let folder = folder.path().unwrap_or_else(|| item.folder.clone());
            note_folders(folder.join(&name), &mut went.were_there);
        }
        engine.copy_item(&from, folder, Some(&name))?;
    }
    let paths = items
        .iter()
        .flat_map(|item| [item.from.as_path(), item.folder.as_path()]);
    let _turns = turns(paths, For::Copy);
    let outcome = in_front(engine)?;
    went.completed = outcome.completed;
    for done in outcome.done {
        if let Some(to) = done.to {
            went.done.push((as_asked(&asked_as, done.from), to));
        }
    }
    Ok(went)
}

/// `path`, an item as Windows names it, by the path that was asked for: its own, or that of the folder it came in.
/// `asked_as` has those by the [`key`] of Windows' paths.
fn as_asked(asked_as: &HashMap<OsString, &Path>, path: PathBuf) -> PathBuf {
    let asked = path
        .ancestors()
        .find_map(|above| Some((asked_as.get(&key(above))?, path.strip_prefix(above).ok()?)));
    match asked {
        Some((item, inside)) if inside.as_os_str().is_empty() => item.to_path_buf(),
        Some((folder, inside)) => folder.join(inside),
        None => path,
    }
}

/// Adds the folder at `path`, when there is one, and the folders in it to `found`, by their [`key`].
fn note_folders(path: PathBuf, found: &mut HashSet<OsString>) {
    let is_folder = |path: &Path| path.symlink_metadata().is_ok_and(|item| item.is_dir());
    let mut left = vec![path];
    while let Some(folder) = left.pop() {
        if is_folder(&folder) {
            let inside = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            left.extend(inside.map(|item| item.path()));
            found.insert(key(&folder));
        }
    }
}

/// Takes out of `copies`, each an item and its copy, those that are shorter than the item or aren't there: an operation that
/// says it succeeded isn't proof enough to delete the original. A longer one is fine, as a phone can convert a photo on the
/// way. Returns the name of the first of them.
pub(super) fn cut_short(copies: &mut Vec<(PathBuf, PathBuf)>) -> Option<String> {
    let mut sizes = Sizes::default();
    for path in copies.iter().flat_map(|(from, to)| [from, to]) {
        sizes.note(path);
    }
    let is_short = |(from, to): &&(PathBuf, PathBuf)| match (sizes.of(from), sizes.of(to)) {
        // A device doesn't always say how big a file is.
        (Some(Size::Bytes(original)), Some(Size::Bytes(copy))) => copy < original,
        (_, Some(_)) => false,
        (_, None) => true,
    };
    let short: HashSet<PathBuf> = copies.iter().filter(is_short).map(|(from, _)| from.clone()).collect();
    let first = copies.iter().find(|(from, _)| short.contains(from));
    let first = first.and_then(|(from, _)| Some(into_text(from.file_name()?)));
    copies.retain(|(from, _)| !short.contains(from));
    first
}

/// How big an item is.
#[derive(Clone, Copy)]
enum Size {
    Bytes(u64),
    /// It is a folder, or a device doesn't say.
    Unknown,
}

/// How big files are, on a disk and on devices.
#[derive(Default)]
struct Sizes {
    /// How many files are to be looked up in each folder of a device. One that has many of them is listed once.
    wanted: HashMap<PathBuf, usize>,
    listed: RefCell<HashMap<PathBuf, HashMap<OsString, Size>>>,
}

impl Sizes {
    /// So many at least, and the folder is listed.
    const MANY: usize = 5;

    fn note(&mut self, path: &Path) {
        if let Some(folder) = path.parent().filter(|_| is_there(path)) {
            *self.wanted.entry(folder.to_owned()).or_default() += 1;
        }
    }

    /// The size of the file at `path`. None when nothing is there.
    fn of(&self, path: &Path) -> Option<Size> {
        if !is_there(path) {
            let found = exact_path(path).symlink_metadata().ok()?;
            return Some(if found.is_dir() {
                Size::Unknown
            } else {
                Size::Bytes(found.len())
            });
        }
        let size = |item: &DeviceItem| match item.size {
            0 => Size::Unknown,
            _ if item.is_folder => Size::Unknown,
            size => Size::Bytes(size),
        };
        let folder = path.parent()?;
        if self.wanted.get(folder).is_some_and(|wanted| *wanted >= Self::MANY) {
            let mut listed = self.listed.borrow_mut();
            let items = listed.entry(folder.to_owned()).or_insert_with(|| {
                let items = device::list(folder).unwrap_or_default();
                items.iter().map(|item| (lowercase(&item.name), size(item))).collect()
            });
            if let Some(size) = path.file_name().and_then(|name| items.get(&lowercase(name))) {
                return Some(*size);
            }
        }
        device::item(path).ok().map(|item| size(&item))
    }
}

/// Copies `items`, looks at the copies, and deletes the originals of all that arrived whole.
///
/// # Errors
///
/// The same as [`copied`]'s, when a copy isn't complete ([`Error::CutShort`]), or when an original can't be deleted.
fn moved(owner: isize, items: &[Going], flags: Flags) -> Result<Performed, Error> {
    let mut went = copied(owner, items, flags)?;
    let first_short = cut_short(&mut went.done);
    let copies = went.by_original();
    let mut leaving = Vec::new();
    let mut performed = went.performed(items);
    for item in items {
        let mut arrived = arrived(&item.from, &copies);
        if went.unsure.contains(&key(&item.from)) {
            arrived.clear();
        }
        performed.completed &= arrived.first() == Some(&item.from);
        leaving.extend(arrived);
    }
    // The Shelf can hold a folder and something in it: Windows would look for the second when it is gone with the first.
    leaving.sort_unstable();
    leaving.dedup_by(|path, before| path.starts_with(before));
    let gone = deleted(owner, &leaving, Flags::NO_CONFIRMATION);
    match (gone, first_short) {
        (Ok(_), None) => Ok(performed),
        (Ok(_), Some(name)) => Err(Error::incomplete(performed.items, Error::CutShort(name))),
        (Err(error), _) => Err(Error::incomplete(performed.items, error)),
    }
}

/// Brings `items` from the Recycle Bin onto a device.
///
/// # Errors
///
/// [`Error::Taken`] with the items whose names are taken, when they are to be asked about, and else the same as
/// [`moved`]'s, with what is done.
fn restored(owner: isize, items: Vec<Back>, taken: Taken) -> Result<Performed, Error> {
    let (flags, (held, items)) = match taken {
        // Windows would ask by the names that they have in the Recycle Bin.
        Taken::Ask => (Flags::NONE, items.into_iter().partition(is_taken)),
        Taken::Replace => (Flags::NO_CONFIRMATION, (Vec::new(), items)),
        Taken::KeepBoth => (Flags::RENAME_ON_COLLISION, (Vec::new(), items)),
    };
    let recycled: Vec<PathBuf> = items.iter().map(|item: &Back| item.path.clone()).collect();
    let moved = moved(owner, &items.into_iter().map(Going::from).collect::<Vec<_>>(), flags);
    // Some may have gone before one couldn't.
    forget_gone(&recycled);
    let performed = moved?;
    if held.is_empty() || !performed.completed {
        return Ok(performed);
    }
    Err(Error::incomplete(performed.items, Error::Taken(held)))
}

/// Whether something else has the place that `item` goes to. A folder goes into one of its name.
fn is_taken(item: &Back) -> bool {
    device::item(&item.place()).is_ok_and(|there| !there.is_folder || !item.path.is_dir())
}

/// What can be deleted of the item at `top`, now that `copies` were made: the item, when all that is in it arrived with it,
/// or else what did arrive.
pub(super) fn arrived(top: &Path, copies: &HashMap<OsString, &Path>) -> Vec<PathBuf> {
    struct Found {
        path: PathBuf,
        /// Where the folder that it is in stands in the list.
        above: Option<usize>,
        /// Whether it arrived, and all that is in it.
        whole: bool,
    }
    let look = |path: PathBuf, above| Found {
        whole: copies.contains_key(&key(&path)),
        path,
        above,
    };
    let mut found = vec![look(top.to_owned(), None)];
    let mut at = 0;
    while let Some(folder) = found.get_mut(at) {
        match held_in(&folder.path) {
            Ok(items) => found.extend(items.into_iter().map(|path| look(path, Some(at)))),
            // Nobody knows what is in it, so it stays.
            Err(_) => folder.whole = false,
        }
        at += 1;
    }
    // What is in a folder comes after it in the list.
    for at in (0..found.len()).rev() {
        let left = found.get(at).filter(|item| !item.whole).and_then(|item| item.above);
        if let Some(folder) = left.and_then(|above| found.get_mut(above)) {
            folder.whole = false;
        }
    }
    let goes_along = |item: &Found| {
        item.above
            .and_then(|above| found.get(above))
            .is_some_and(|folder| folder.whole)
    };
    let leaving = found.iter().filter(|item| item.whole && !goes_along(item));
    leaving.map(|item| item.path.clone()).collect()
}

/// The paths of what is in the item at `path`: nothing for a file, or for a link to a folder.
///
/// # Errors
///
/// When the item can't be looked into.
fn held_in(path: &Path) -> io::Result<Vec<PathBuf>> {
    if is_there(path) {
        let items = device::item(path).and_then(|item| {
            if item.is_folder {
                device::list(path)
            } else {
                Ok(Vec::new())
            }
        });
        let items = items.map_err(|error| io_error(path, error))?;
        return Ok(items.into_iter().map(|item| path.join(item.name)).collect());
    }
    if !exact_path(path).symlink_metadata()?.is_dir() {
        return Ok(Vec::new());
    }
    let items = std::fs::read_dir(exact_path(path))?;
    items.map(|item| Ok(path.join(item?.file_name()))).collect()
}

/// Deletes `paths` for good.
///
/// # Errors
///
/// When an item isn't there, or Windows' copy engine fails.
fn deleted(owner: isize, paths: &[PathBuf], flags: Flags) -> Result<Performed, Error> {
    let mut performed = Performed {
        completed: true,
        items: Vec::new(),
        uncarried: Vec::new(),
    };
    if paths.is_empty() {
        return Ok(performed);
    }
    let engine = engine(owner, flags)?;
    for path in paths {
        engine.delete_item(&shell_item(path)?)?;
    }
    let _turns = turns(paths.iter().map(PathBuf::as_path), For::Copy);
    let outcome = in_front(engine)?;
    let asked: HashSet<OsString> = paths.iter().map(|path| key(path)).collect();
    let gone = outcome.done.into_iter().filter(|done| asked.contains(&key(&done.from)));
    performed.completed = outcome.completed;
    performed.items = gone
        .map(|done| Done {
            from: done.from,
            to: None,
        })
        .collect();
    Ok(performed)
}

/// Renames the item at `path` to `name`.
///
/// # Errors
///
/// When the item isn't there, another one in its folder has the name, or Windows' copy engine fails.
fn renamed(owner: isize, path: PathBuf, name: &OsStr) -> Result<Performed, Error> {
    let other = path.with_file_name(name);
    // Windows only says that "the parameter is incorrect".
    if key(&other) != key(&path) && device::item(&other).is_ok() {
        return Err(Error::NameTaken(into_text(name)));
    }
    let engine = engine(owner, Flags::ALLOW_UNDO)?;
    engine.rename_item(&shell_item(&path)?, name)?;
    let _turns = turns([path.as_path()], For::Copy);
    let outcome = in_front(engine)?;
    let to = outcome.done.into_iter().find_map(|done| done.to);
    Ok(Performed {
        completed: outcome.completed,
        items: vec![Done { from: path, to }],
        uncarried: Vec::new(),
    })
}

/// Makes the folder `name` in the folder `parent`, on a device.
///
/// # Errors
///
/// When `parent` isn't there, or Windows' copy engine fails.
pub(super) fn new_folder(parent: &Path, name: &OsStr) -> Result<(), CallError> {
    let engine = CopyEngine::new(None)?;
    engine.set_flags(Flags::NO_CONFIRMATION)?;
    engine.new_folder(&ShellItem::from_path(parent)?, name)?;
    let _turns = turns([parent], For::Copy);
    in_front(engine).map(|_| ())
}

/// Copies the file at `file` into the folder `into`, on a device, as `name`.
///
/// # Errors
///
/// When one of them isn't there, or Windows' copy engine fails.
pub(super) fn send(file: &Path, into: &Path, name: &OsStr) -> Result<(), CallError> {
    bring(file, into, name).map(|_| ())
}

/// Copies the file at `file` into the folder `into` as `name`, and gives where it is there. None when the person stopped
/// it.
///
/// # Errors
///
/// When one of them isn't there, or Windows' copy engine fails.
pub(super) fn bring(file: &Path, into: &Path, name: &OsStr) -> Result<Option<PathBuf>, CallError> {
    let engine = CopyEngine::new(None)?;
    engine.copy_item(&ShellItem::from_path(file)?, &ShellItem::from_path(into)?, Some(name))?;
    let _turns = turns([file, into], For::Copy);
    Ok(in_front(engine)?.done.into_iter().find_map(|done| done.to))
}

/// Windows' copy engine, whose windows belong to `owner`.
///
/// # Errors
///
/// When Windows can't start it.
fn engine(owner: isize, flags: Flags) -> Result<CopyEngine, CallError> {
    let engine = CopyEngine::new((owner != 0).then_some(Hwnd::from_raw(owner)))?;
    engine.set_flags(flags)?;
    Ok(engine)
}

/// The shell item at `path`.
///
/// # Errors
///
/// When nothing is there, or Windows would take another item for it.
fn shell_item(path: &Path) -> Result<ShellItem, Error> {
    if is_there(path) {
        // A device's names can end in anything.
        return ShellItem::from_path(path).map_err(|error| Error::Item {
            path: into_text(path),
            error: error.into(),
        });
    }
    crate::shell::shell_item(path)
}
