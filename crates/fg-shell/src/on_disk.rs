//! The column for what files and folders take up on the drive. It is a property like those of Windows
//! (`glint_core::props::also`).
//!
//! Windows says it of a file at once. A folder has to be gone through, which takes as long as there is much in it, so
//! that is done on threads of its own: the row says "…" until then. What was measured is kept, and measured again once
//! something in the folder itself changed, when its parent is opened again, and with F5. A folder on another computer
//! isn't gone through: that would keep the network busy for long, and nobody asked for it.

use fg_properties::Totals;
use glint_core::props::{self, Known, Own, Said};
use glint_explorer::explorer::{self, Tab};
use glint_kit::kit::prelude::App;
use glint_kit::t;
use glint_model::columns::ColumnId;
use glint_model::entries::attr::{DIRECTORY, REPARSE_POINT};
use glint_model::location::Location;
use glint_model::merged;
use glint_model::props::{ON_DISK, PropId, PropOrder, PropValue};
use glint_views::components::row_facts;
use glint_win::volumes::{DriveType, drive_type};
use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// How many folders are gone through at once.
const AT_ONCE: usize = 2;

/// A folder that was measured waits this many times as long as that took before it is measured again, so that one in which
/// something changes all the time doesn't keep the drive busy.
const REST: u32 = 10;
const LONGEST_REST: Duration = Duration::from_mins(1);

/// The rows hear of what was measured this often at most.
const TELL_EVERY: Duration = Duration::from_millis(250);

/// Stands for every folder there is.
const ANYWHERE: &str = "*";

/// How many folders are remembered.
const KEPT_MOST: usize = 20_000;

/// What a folder takes up, as it was measured.
#[derive(Clone, Copy)]
struct Measured {
    bytes: u64,
    /// When the folder itself was last changed then, as Windows counts.
    changed: u64,
    /// It is measured again once the rows ask for it.
    stale: bool,
    /// When it may be, if something in it changes.
    rested: Instant,
}

#[derive(Default)]
struct Line {
    known: HashMap<PathBuf, Measured>,
    /// The folders to go through: when each may be, and which of them came first.
    waiting: HashMap<PathBuf, (Instant, u64)>,
    came: u64,
    under_way: HashMap<PathBuf, Arc<AtomicBool>>,
    threads: usize,
    /// The folders on screen whose rows say it, or go by it.
    shown: HashSet<PathBuf>,
    /// The folders that were measured, or left, since the rows were told.
    untold: HashSet<PathBuf>,
}

static LINE: LazyLock<Mutex<Line>> = LazyLock::new(Mutex::default);

/// Hears of each folder that was measured.
static TELL: OnceLock<async_channel::Sender<()>> = OnceLock::new();

fn line() -> MutexGuard<'static, Line> {
    LINE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds the column, once for the whole run, and tells the rows when a folder was measured.
pub(crate) fn init(cx: &mut App) {
    props::also(Own {
        prefix: ON_DISK,
        known: || {
            vec![Known {
                name: ON_DISK.into(),
                label: t!("Size on disk").to_string(),
                width: 100.,
                time: false,
            }]
        },
        here: |_| true,
        everywhere: true,
        read,
    });
    let (tell, heard) = async_channel::bounded(1);
    if TELL.set(tell).is_err() {
        return;
    }
    cx.spawn(async move |cx| {
        while heard.recv().await.is_ok() {
            let untold = std::mem::take(&mut line().untold);
            cx.update(|cx| tell_rows(Some(&untold), cx));
            cx.background_executor().timer(TELL_EVERY).await;
        }
    })
    .detach();
}

/// Has the rows ask again: those of these folders, or all.
fn tell_rows(only: Option<&HashSet<PathBuf>>, cx: &mut App) {
    if let Some(id) = PropId::new(ON_DISK) {
        row_facts::shared(cx).update(cx, |facts, cx| facts.refresh_prop(id, only, cx));
    }
}

/// Goes by what is on screen now: what nobody sees any more isn't measured to its end, and what comes on screen is
/// measured again.
pub(crate) fn follow(cx: &mut App) {
    let shown = {
        let explorer = explorer::explorer(cx).read(cx);
        let wanted = PropId::new(ON_DISK);
        let tabs = (0..explorer.panes().len()).filter_map(|pane| explorer.pane_tab(pane));
        let says = tabs.filter(|tab| {
            wanted.is_some_and(|id| {
                tab.columns.contains(&ColumnId::Property(id)) || explorer.wants_row_props(tab.id).contains(&id)
            })
        });
        says.flat_map(folders_of).collect()
    };
    if line().show(shown) {
        tell_rows(None, cx);
    }
}

/// F5: what was measured in the folders on screen is measured again.
pub(crate) fn refresh(cx: &mut App) {
    let any = {
        let mut line = line();
        let shown = line.shown.clone();
        line.look_again(&shown, true);
        !shown.is_empty()
    };
    if any {
        tell_rows(None, cx);
    }
}

/// The folder of `tab`, and [`ANYWHERE`] if its rows can be from other folders too: what was found, a library and places
/// that aren't folders, such as Recent.
fn folders_of(tab: &Tab) -> Vec<PathBuf> {
    let (place, folder) = (&tab.location, tab.location.to_path_buf());
    let scattered = tab.find.is_some() || merged::is_at(place) || matches!(place, Location::Place(_));
    if scattered {
        vec![folder, ANYWHERE.into()]
    } else {
        vec![folder]
    }
}

/// Whether the item at `path` can be in one of `folders`, at any depth.
fn holds(folders: &HashSet<PathBuf>, path: &Path) -> bool {
    folders.contains(Path::new(ANYWHERE)) || path.ancestors().any(|above| folders.contains(above))
}

impl Line {
    /// The folders on screen are `shown` now. True when another one came.
    fn show(&mut self, shown: HashSet<PathBuf>) -> bool {
        if self.shown == shown {
            return false;
        }
        let new: HashSet<PathBuf> = shown.difference(&self.shown).cloned().collect();
        self.shown = shown;
        self.waiting.retain(|folder, _| holds(&self.shown, folder));
        for (folder, stop) in &self.under_way {
            if !holds(&self.shown, folder) {
                stop.store(true, Ordering::Relaxed);
            }
        }
        self.look_again(&new, false);
        !new.is_empty()
    }

    /// What was measured under `folders` no longer counts, at once when it was `asked` for.
    fn look_again(&mut self, folders: &HashSet<PathBuf>, asked: bool) {
        let now = Instant::now();
        for (folder, measured) in &mut self.known {
            if holds(folders, folder) {
                measured.stale = true;
                if asked {
                    measured.rested = now;
                }
            }
        }
        if asked {
            for (folder, (due, _)) in &mut self.waiting {
                if holds(folders, folder) {
                    *due = now.min(*due);
                }
            }
        }
    }

    /// What the folder at `path`, last changed at `changed`, takes up as far as it is known. It is put in line where that
    /// no longer counts.
    fn ask(&mut self, path: &Path, changed: u64) -> Option<u64> {
        let known = self.known.get(path).copied();
        if known.is_none_or(|known| known.stale || known.changed != changed)
            && !self.under_way.contains_key(path)
            && !self.waiting.contains_key(path)
        {
            let due = known.map_or_else(Instant::now, |known| known.rested);
            self.came += 1;
            self.waiting.insert(path.to_path_buf(), (due, self.came));
        }
        known.map(|known| known.bytes)
    }

    /// Whether another thread is to go through what is in line. It counts from here on.
    fn hires(&mut self) -> bool {
        let hires = self.threads < AT_ONCE && self.threads < self.waiting.len();
        self.threads += usize::from(hires);
        hires
    }

    /// The next folder that is due, or how long until one is. None when there are none.
    fn next(&mut self) -> Option<Result<(PathBuf, Arc<AtomicBool>), Duration>> {
        let now = Instant::now();
        let first = self.waiting.values().map(|(due, _)| *due).min()?;
        let due = self.waiting.iter().filter(|(_, (due, _))| *due <= now);
        let Some(folder) = due.min_by_key(|(_, (_, came))| *came).map(|(folder, _)| folder.clone()) else {
            return Some(Err(first.saturating_duration_since(now)));
        };
        self.waiting.remove(&folder);
        let stop = Arc::new(AtomicBool::new(false));
        self.under_way.insert(folder.clone(), stop.clone());
        Some(Ok((folder, stop)))
    }

    /// `folder` was gone through, which `took` so long. None when it was told to stop.
    fn done(&mut self, folder: PathBuf, changed: u64, totals: Option<Totals>, took: Duration) {
        self.under_way.remove(&folder);
        self.untold.insert(folder.clone());
        let Some(totals) = totals else { return };
        if self.known.len() >= KEPT_MOST {
            let shown = &self.shown;
            self.known.retain(|known, _| holds(shown, known));
        }
        self.known.insert(
            folder,
            Measured {
                bytes: totals.on_disk,
                changed,
                stale: false,
                rested: Instant::now() + took.saturating_mul(REST).min(LONGEST_REST),
            },
        );
    }
}

/// Goes through the folders in line until there are none.
fn work() {
    loop {
        let next = {
            let mut line = line();
            let next = line.next();
            if next.is_none() {
                line.threads -= 1;
                return;
            }
            next
        };
        match next {
            Some(Ok((folder, stop))) => {
                let started = Instant::now();
                let changed = metadata(&folder).map_or(0, |found| found.last_write_time());
                let totals = fg_properties::count(std::slice::from_ref(&folder), &stop, &|_| {});
                // A stick that was pulled out meanwhile said too little.
                let totals = totals.filter(|_| metadata(&folder).is_some());
                line().done(folder, changed, totals, started.elapsed());
                if let Some(tell) = TELL.get() {
                    // Full: the rows are about to be told anyway.
                    let _ = tell.try_send(());
                }
            }
            // It may be let go meanwhile, or another one come that is due before.
            Some(Err(wait)) => std::thread::sleep(wait.min(Duration::from_millis(200))),
            None => return,
        }
    }
}

fn metadata(path: &Path) -> Option<Metadata> {
    std::fs::symlink_metadata(glint_win::text::exact_path(path)).ok()
}

/// What each of `paths` takes up.
fn read(paths: &[PathBuf], wanted: &[PropId], stop: &AtomicBool) -> Vec<Said> {
    let mut drives: HashMap<PathBuf, bool> = HashMap::new();
    let paths = paths.iter().take_while(|_| !stop.load(Ordering::Relaxed));
    paths.map(|path| vec![says(path, &mut drives); wanted.len()]).collect()
}

/// What the item at `path` takes up. `drives` are those that were looked at, and whether they are in this PC.
fn says(path: &Path, drives: &mut HashMap<PathBuf, bool>) -> Option<PropValue> {
    let found = metadata(path)?;
    let attributes = found.file_attributes();
    if attributes & DIRECTORY == 0 {
        return glint_win::files::on_disk(path).ok().map(bytes);
    }
    // What a link leads to is counted there.
    if attributes & REPARSE_POINT != 0 && std::fs::read_link(path).is_ok() {
        return None;
    }
    let root = root_of(path)?;
    let here = *drives.entry(root).or_insert_with_key(|root| is_here(root));
    if !here {
        return None;
    }
    let (known, hires) = {
        let mut line = line();
        (line.ask(path, found.last_write_time()), line.hires())
    };
    if hires {
        let started = std::thread::Builder::new().name("fg-size-on-disk".into()).spawn(work);
        if let Err(error) = started {
            line().threads -= 1;
            glint_core::crash::note(format_args!("couldn't start a thread that measures folders: {error}"));
        }
    }
    Some(known.map_or_else(
        || PropValue {
            text: "…".into(),
            // Behind what is known.
            order: PropOrder::Number(f64::NAN),
        },
        bytes,
    ))
}

fn bytes(bytes: u64) -> PropValue {
    PropValue {
        text: "".into(),
        order: PropOrder::Bytes(bytes),
    }
}

/// The root of the drive that `path` is on.
fn root_of(path: &Path) -> Option<PathBuf> {
    let root = path.ancestors().last().filter(|_| path.is_absolute())?;
    Some(root.to_path_buf())
}

/// Whether the drive at `root` is in this PC or plugged into it.
fn is_here(root: &Path) -> bool {
    matches!(
        drive_type(root),
        DriveType::Fixed | DriveType::Removable | DriveType::RamDisk | DriveType::CdRom
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test, gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("fg-on-disk-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str, size: usize) -> PathBuf {
            let path = self.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![7; size]).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn of(path: &Path) -> Option<PropValue> {
        let id = PropId::new(ON_DISK).unwrap();
        let said = read(&[path.to_path_buf()], &[id], &AtomicBool::new(false));
        said.into_iter().next()?.into_iter().next()?
    }

    fn bytes_of(path: &Path) -> Option<u64> {
        match of(path)?.order {
            PropOrder::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// Asks for what the folder at `path` takes until `fits`.
    fn until(path: &Path, fits: impl Fn(u64) -> bool) -> u64 {
        for _ in 0..500 {
            if let Some(bytes) = bytes_of(path).filter(|bytes| fits(*bytes)) {
                return bytes;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{} never said so", path.display());
    }

    #[test]
    fn a_file_says_it_at_once_and_a_folder_once_it_was_gone_through() {
        let folder = Folder::new("says");
        let file = folder.file("a.bin", 50_000);
        let sub = folder.0.join("sub");
        folder.file(r"sub\deeper\b.bin", 80_000);
        let alone = bytes_of(&file).unwrap();
        assert!((50_000..50_000 + (2 << 20)).contains(&alone), "{alone}");
        let first = of(&sub).unwrap();
        assert!(matches!(first.order, PropOrder::Number(none) if none.is_nan()) && &*first.text == "…");
        let whole = until(&sub, |_| true);
        assert!(whole >= 80_000, "{whole}");
        // Something in the folder itself changed: it says what it said until it was gone through again.
        folder.file(r"sub\c.bin", 50_000);
        assert_eq!(bytes_of(&sub), Some(whole));
        let more = until(&sub, |bytes| bytes > whole);
        // Farther down nothing tells, so it is asked for.
        folder.file(r"sub\deeper\d.bin", 50_000);
        assert_eq!(bytes_of(&sub), Some(more));
        line().look_again(&HashSet::from([folder.0.clone()]), true);
        assert_eq!(bytes_of(&sub), Some(more));
        assert!(until(&sub, |bytes| bytes > more) >= 180_000);
        assert_eq!(of(&folder.0.join("gone")), None);
    }

    #[test]
    fn a_link_says_nothing() {
        let folder = Folder::new("links");
        folder.file(r"real\a.bin", 50_000);
        let link = folder.0.join("link");
        glint_win::files::make_junction(&link, &folder.0.join("real")).unwrap();
        let said = of(&link);
        std::fs::remove_dir(&link).unwrap();
        assert_eq!(said, None);
    }

    fn set(paths: &[&str]) -> HashSet<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn what_nobody_sees_any_more_isnt_gone_through() {
        let mut line = Line::default();
        assert!(line.show(set(&[r"C:\a", r"C:\b"])));
        for path in [r"C:\a\1", r"C:\a\2", r"C:\b\1"] {
            assert_eq!(line.ask(Path::new(path), 1), None);
            // Asking again changes nothing.
            assert_eq!(line.ask(Path::new(path), 1), None);
        }
        assert!(line.hires() && line.hires() && !line.hires(), "two at once");
        let (first, stop) = line.next().unwrap().unwrap();
        assert_eq!(first, Path::new(r"C:\a\1"), "in the order they came");
        assert!(line.show(set(&[r"C:\b", r"C:\c"])), "another one came");
        assert!(stop.load(Ordering::Relaxed));
        line.done(first, 1, None, Duration::ZERO);
        assert_eq!(line.next().unwrap().unwrap().0, Path::new(r"C:\b\1"));
        assert!(line.next().is_none());
        assert!(
            !line.show(set(&[r"C:\b"])) && !line.show(set(&[r"C:\b"])),
            "nothing new"
        );
        // It is gone through when it is back.
        assert!(line.show(set(&[r"C:\a"])));
        assert_eq!(line.ask(Path::new(r"C:\a\1"), 1), None);
        assert!(line.next().is_some_and(|next| next.is_ok()));
    }

    #[test]
    fn what_was_found_is_from_anywhere() {
        let mut line = Line::default();
        line.show(set(&[r"C:\x", ANYWHERE, r"C:\a"]));
        line.ask(Path::new(r"D:\music\1"), 1);
        line.ask(Path::new(r"D:\music\2"), 1);
        let (_, stop) = line.next().unwrap().unwrap();
        // The other pane goes somewhere else: what was found in this one goes on.
        line.show(set(&[r"C:\x", ANYWHERE]));
        assert!(!stop.load(Ordering::Relaxed) && line.waiting.len() == 1);
        line.show(set(&[r"C:\x"]));
        assert!(stop.load(Ordering::Relaxed) && line.waiting.is_empty());
    }

    #[test]
    fn a_folder_in_which_much_happens_has_its_rest() {
        let mut line = Line::default();
        line.show(set(&[r"C:\a"]));
        let path = Path::new(r"C:\a\1");
        line.ask(path, 1);
        let (folder, _) = line.next().unwrap().unwrap();
        let totals = Totals {
            on_disk: 4096,
            ..Totals::default()
        };
        line.done(folder, 1, Some(totals), Duration::from_secs(1));
        assert_eq!(line.ask(path, 1), Some(4096));
        assert!(line.next().is_none(), "nothing changed");
        assert_eq!(line.ask(path, 2), Some(4096));
        let wait = line.next().unwrap().unwrap_err();
        assert!(
            wait > Duration::from_secs(8) && wait <= Duration::from_secs(10),
            "{wait:?}"
        );
        // F5 waits for nothing.
        line.look_again(&set(&[r"C:\a"]), true);
        line.ask(path, 2);
        assert!(line.next().unwrap().is_ok());
    }

    #[test]
    fn only_drives_of_this_pc_are_gone_through() {
        assert_eq!(root_of(Path::new(r"C:\a\b")), Some(PathBuf::from(r"C:\")));
        assert_eq!(root_of(Path::new("a")), None);
        assert!(is_here(Path::new(r"C:\")));
        assert!(!is_here(&root_of(Path::new(r"\\server\share\a")).unwrap()));
    }
}
