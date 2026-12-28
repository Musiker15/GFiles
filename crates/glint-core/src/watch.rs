//! Watches the folders on screen (one per visible pane) so their lists refresh when files change
//! elsewhere, like Explorer.
//!
//! A watched folder is open, and Windows ejects no drive on which something is open. So each is let go when Windows asks
//! for its drive, whoever wants to eject it, and watched again if the drive stays.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{Event, State, Window};
use glint_model::paths::path_key;
use glint_win::removal::{Removal, RemovalNotice, Standing};
use glint_win::text::exact_path;
use glint_win::volumes::{DriveType, NoDiskDialogs, drive_type};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long a drive that wasn't taken away after all is left alone before its folders are watched again: a program that
/// was refused often asks once more, and one that has emptied a card reader gives the volume back just before.
const LEFT_ALONE: Duration = Duration::from_secs(1);

/// How long a program may have a volume for itself after Windows refused to remove its drive, before its folders are
/// watched again.
const LONGEST_LOCK: Duration = if cfg!(test) {
    Duration::from_secs(3)
} else {
    Duration::from_mins(1)
};

/// The folders watched, and the drives whose going is told.
#[derive(Default)]
pub struct FolderWatcher(Arc<Mutex<Watched>>);

impl std::fmt::Debug for FolderWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderWatcher").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Watched {
    /// By their lowercase paths.
    folders: HashMap<String, Entry>,
    /// By their roots.
    drives: HashMap<String, Going>,
}

/// A folder watched, with Windows' word about its drive.
struct Entry {
    folder: Arc<Folder>,
    /// None where Windows tells nothing, as for a share. A call it makes only ever waits for the folder's own lock, so
    /// it can be dropped while all of them are locked.
    _notice: Option<RemovalNotice>,
}

/// A folder that is watched, but for the time in which Windows wants its drive back.
struct Folder {
    window: Window,
    path: String,
    held: Mutex<Held>,
}

/// What a [`Folder`] has open.
#[derive(Default)]
struct Held {
    watcher: Option<RecommendedWatcher>,
    /// Nothing here is open on the drive while it is wanted.
    drive: Standing,
    /// Counts the times the folder was let go, so that watching it again is only done for the last one.
    turn: u64,
}

impl Folder {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Watches the folder, unless its drive was asked for meanwhile.
    ///
    /// # Errors
    ///
    /// When it can't be watched.
    fn watch(&self) -> notify::Result<()> {
        let mut held = self.held();
        if !held.drive.is_wanted() {
            held.watcher = Some(watch(&self.window, &self.path)?);
        }
        Ok(())
    }

    /// What Windows says of the folder's drive. When the drive is wanted, nothing here is open on it any more once this
    /// returns.
    fn heard(self: &Arc<Self>, removal: Removal) {
        match removal {
            Removal::Asked | Removal::LockAsked | Removal::Gone => self.let_go(removal),
            Removal::Refused | Removal::LockOver => {
                let (turn, wait) = {
                    let mut held = self.held();
                    held.drive.hear(removal);
                    let wait = if held.drive.is_wanted() {
                        if removal == Removal::LockOver {
                            // Windows says how its own question ends.
                            return;
                        }
                        // A program still has the volume for itself. If nobody says that this is over, it is by then.
                        LONGEST_LOCK
                    } else {
                        LEFT_ALONE
                    };
                    (held.turn, wait)
                };
                let folder = Arc::downgrade(self);
                crate::host::async_runtime::spawn(async move {
                    tokio::time::sleep(wait).await;
                    let again = spawn_blocking(move || folder.upgrade().map(|folder| folder.watch_again(turn)));
                    let _ = again.await;
                });
            }
        }
    }

    /// Closes what is open here, for `removal`.
    fn let_go(&self, removal: Removal) {
        let mut held = self.held();
        held.turn += 1;
        held.drive.hear(removal);
        if let Some(mut watcher) = held.watcher.take() {
            // Dropping it closes the folder a moment later, on its own thread. This waits until it is closed.
            let _ = watcher.unwatch(&exact_path(Path::new(&self.path)));
        }
    }

    /// Watches the folder again if it wasn't let go once more since the `turn`th time, and has its list read again for
    /// what changed until now.
    fn watch_again(&self, turn: u64) {
        let _dialogs = NoDiskDialogs::on_this_thread();
        {
            let mut held = self.held();
            if held.turn != turn || held.drive.is_gone() || held.watcher.is_some() {
                return;
            }
            held.drive.stays();
            // One that can't be watched, its card taken out, counts as gone: it is watched anew when it is shown next.
            held.watcher = watch(&self.window, &self.path).ok();
            if held.watcher.is_none() {
                held.drive.hear(Removal::Gone);
            }
        }
        self.window.emit(Event::DirChanged(self.path.clone()));
    }
}

/// Why a folder can't be watched.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The OS refused to watch the folder.
    #[error(transparent)]
    Watch(#[from] notify::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Watches exactly `paths`: folders no longer listed stop being watched, the rest keep their
/// watcher. Each emits "dir-changed" with its path, at most every 200 ms.
///
/// # Errors
///
/// When a folder can't be watched; the others are still watched.
pub async fn watch_dirs(window: Window, state: State<'_, FolderWatcher>, paths: Vec<String>) -> Result<(), Error> {
    let watched = state.0.clone();
    spawn_blocking(move || {
        let _dialogs = NoDiskDialogs::on_this_thread();
        let shared = watched;
        let mut watched = shared.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        // Of their drives is told whatever they are: a disk in a Thunderbolt case may say that it is one in the PC, and one
        // plugged in just now isn't on the list yet.
        let roots: HashSet<String> = paths.iter().filter_map(|path| root_of(path)).collect();
        watched
            .folders
            .retain(|key, entry| wanted.contains(key) && !entry.folder.held().drive.is_gone());
        let mut failed = Ok(());
        for path in paths {
            if watched.folders.contains_key(&path_key(&path)) {
                continue;
            }
            match watch_folder(&window, &path) {
                Ok(Some(entry)) => {
                    watched.folders.insert(path_key(&path), entry);
                }
                Ok(None) => {}
                Err(e) => failed = Err(e.into()),
            }
        }
        drop(watched);
        mind_all(&window, &shared, roots);
        failed
    })
    .await?
}

/// Watches the folder at `path`, and lets it go when Windows wants its drive back. None for one on a stick or card that
/// Windows wouldn't tell of: the open folder would keep it from being ejected.
///
/// # Errors
///
/// When the folder can't be watched.
fn watch_folder(window: &Window, path: &str) -> notify::Result<Option<Entry>> {
    let folder = Arc::new(Folder {
        window: window.clone(),
        path: path.to_string(),
        held: Mutex::default(),
    });
    let weak = Arc::downgrade(&folder);
    // Before it is watched, so that no question about its drive falls in between.
    let notice = RemovalNotice::of(&exact_path(Path::new(path)), move |removal| {
        if let Some(folder) = weak.upgrade() {
            folder.heard(removal);
        }
    })
    .ok();
    if notice.is_none() && removable(path) {
        return Ok(None);
    }
    folder.watch()?;
    Ok(Some(Entry {
        folder,
        _notice: notice,
    }))
}

/// Has `take_away` take the drive with this `root` (`Z:\`) away while no watched folder is open on it. Windows tells
/// nothing of a mapped share, so this does. Where it fails, the folders are watched again a second later.
///
/// # Errors
///
/// The one of `take_away`.
pub(crate) fn without<T, E>(
    watcher: &FolderWatcher,
    root: &str,
    take_away: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let on_it: Vec<Arc<Folder>> = {
        let watched = watcher.0.lock().unwrap_or_else(PoisonError::into_inner);
        let folders = watched.folders.values().map(|entry| &entry.folder);
        folders
            .filter(|folder| root_of(&folder.path).as_deref() == Some(root))
            .cloned()
            .collect()
    };
    let tell = |removal| on_it.iter().for_each(|folder| folder.heard(removal));
    tell(Removal::Asked);
    let taken = take_away();
    tell(if taken.is_ok() { Removal::Gone } else { Removal::Refused });
    taken
}

/// Whether `path` is on a USB stick or memory card.
fn removable(path: &str) -> bool {
    root_of(path).is_some_and(|root| drive_type(Path::new(&root)) == DriveType::Removable)
}

/// The root of the drive that `path` is on, as the list of drives has it (`E:\`). None for one without a letter.
fn root_of(path: &str) -> Option<String> {
    let letter = path.get(..2)?.strip_suffix(':')?;
    letter
        .chars()
        .all(|letter| letter.is_ascii_alphabetic())
        .then(|| format!("{}:\\", letter.to_ascii_uppercase()))
}

/// Windows' word about a drive.
struct Going {
    gone: Arc<AtomicBool>,
    _notice: RemovalNotice,
}

/// Has `window` told when one of the drives with these `roots` goes ([`Event::DriveGone`]). Of the others, only those
/// with a watched folder and those that are `silent` are still told of, if they were: the latter are there and didn't say
/// in time what they are. Nothing is kept open for it.
///
/// # Errors
///
/// When the task that does it panics or is stopped.
pub async fn mind_drives(
    window: Window,
    state: State<'_, FolderWatcher>,
    roots: Vec<String>,
    silent: Vec<String>,
) -> Result<(), JoinError> {
    let watched = state.0.clone();
    spawn_blocking(move || {
        let _dialogs = NoDiskDialogs::on_this_thread();
        {
            let mut watched = watched.lock().unwrap_or_else(PoisonError::into_inner);
            let shown: HashSet<String> = watched.folders.keys().filter_map(|folder| root_of(folder)).collect();
            watched
                .drives
                .retain(|root, _| roots.contains(root) || silent.contains(root) || shown.contains(root));
        }
        mind_all(&window, &watched, roots);
    })
    .await
}

/// Has `window` told when one of the drives with these `roots` goes, besides those it is told of already.
fn mind_all(window: &Window, watched: &Mutex<Watched>, roots: impl IntoIterator<Item = String>) {
    let lock = || watched.lock().unwrap_or_else(PoisonError::into_inner);
    let new: Vec<String> = {
        let mut watched = lock();
        watched.drives.retain(|_, going| !going.gone.load(Ordering::SeqCst));
        roots
            .into_iter()
            .filter(|root| !watched.drives.contains_key(root))
            .collect()
    };
    for root in new {
        // A drive may have to wake up for it, and no folder waits for that. A reader without a card has nothing to tell
        // of.
        if let Some(going) = mind(window, &root) {
            lock().drives.entry(root).or_insert(going);
        }
    }
}

/// Has `window` told when the drive with this `root` goes. None when Windows doesn't tell.
fn mind(window: &Window, root: &str) -> Option<Going> {
    let gone = Arc::new(AtomicBool::new(false));
    let asked = AtomicBool::new(false);
    let (window, its, name) = (window.clone(), gone.clone(), root.to_string());
    let notice = RemovalNotice::of(Path::new(root), move |removal| match removal {
        Removal::Asked => asked.store(true, Ordering::SeqCst),
        Removal::Refused => asked.store(false, Ordering::SeqCst),
        Removal::Gone if !its.swap(true, Ordering::SeqCst) => window.emit(Event::DriveGone {
            root: name.clone(),
            ejected: asked.load(Ordering::SeqCst),
        }),
        Removal::Gone | Removal::LockAsked | Removal::LockOver => {}
    })
    .ok()?;
    Some(Going { gone, _notice: notice })
}

/// A watcher of `path` that tells `window` when it changes.
///
/// # Errors
///
/// When the watcher can't be made or the folder can't be watched.
fn watch(window: &Window, path: &str) -> notify::Result<RecommendedWatcher> {
    let pending = Arc::new(AtomicBool::new(false));
    let (window, changed) = (window.clone(), path.to_string());
    let folder = PathBuf::from(path);
    let exact = exact_path(&folder).into_owned();
    let root = exact.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // A build writing thousands of files becomes one refresh, not thousands.
        if let Ok(mut ev) = event {
            // Named by the folder's own path, without the prefix it may be watched by.
            for path in &mut ev.paths {
                if let Ok(below) = path.strip_prefix(&root) {
                    *path = folder.join(below);
                }
            }
            crate::timeline::record_notify_event(&ev);
            if !pending.swap(true, Ordering::SeqCst) {
                let (window, path, pending) = (window.clone(), changed.clone(), pending.clone());
                // A timer on core's runtime, not a thread for each 200 ms of a long run of changes.
                crate::host::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    pending.store(false, Ordering::SeqCst);
                    window.emit(Event::DirChanged(path));
                });
            }
        }
    })?;
    watcher.watch(&exact, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests;
