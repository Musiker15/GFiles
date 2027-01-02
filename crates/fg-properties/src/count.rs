//! What is in folders: how many files and folders, and how big they are together.

use glint_model::entries::attr;
use glint_win::files::{SizedScan, on_disk};
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often the count says how far it is.
const EVERY: Duration = Duration::from_millis(100);

/// What was counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// How many files.
    pub files: u64,
    /// How many folders. Of several items those among them count too, a single folder doesn't count itself.
    pub folders: u64,
    /// The files' bytes.
    pub size: u64,
    /// The bytes they take on the drive. A file with several names takes them once.
    pub on_disk: u64,
    /// How many folders couldn't be read, or not to their end.
    pub unread: u64,
}

/// Counts the files at `paths` and everything in the folders there. Links to other places aren't followed, except one
/// that is itself in `paths`. What is in a folder of `paths` and in `paths` itself counts once. `progress` hears of it now and then. `None` once `stop` is set.
pub fn count(paths: &[PathBuf], stop: &AtomicBool, progress: &dyn Fn(Totals)) -> Option<Totals> {
    let mut totals = Totals::default();
    let mut waiting = Vec::new();
    let mut asked = HashSet::with_capacity(paths.len());
    asked.extend(paths.iter().map(PathBuf::as_path));
    let apart = |path: &&PathBuf| !path.ancestors().skip(1).any(|above| asked.contains(above));
    for path in paths.iter().filter(apart) {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match std::fs::symlink_metadata(exact_path(path)) {
            Ok(found) if found.file_attributes() & attr::DIRECTORY != 0 => {
                totals.folders += u64::from(paths.len() > 1);
                waiting.push(path.clone());
            }
            Ok(found) => {
                totals.files += 1;
                totals.size += found.file_size();
                totals.on_disk += on_disk(path).unwrap_or(0);
            }
            Err(_) => totals.unread += 1,
        }
    }
    let mut said = Instant::now();
    // The files seen that their drive numbers, by that number, which all names of one have.
    let mut numbered = HashSet::new();
    while let Some(folder) = waiting.pop() {
        let Ok(mut scan) = SizedScan::open(&folder) else {
            totals.unread += 1;
            continue;
        };
        while let Some(entry) = scan.next_entry() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let Ok(entry) = entry else {
                totals.unread += 1;
                break;
            };
            // What a link leads to is counted there, or goes round in circles.
            if entry.is_dot() || entry.is_link() {
                continue;
            }
            if entry.is_folder() {
                totals.folders += 1;
                waiting.push(folder.join(entry.name()));
                continue;
            }
            totals.files += 1;
            totals.size += entry.size();
            let taken = entry.on_disk();
            if taken > 0 && entry.number().is_none_or(|number| numbered.insert(number)) {
                totals.on_disk += taken;
            }
        }
        if said.elapsed() >= EVERY {
            said = Instant::now();
            progress(totals);
        }
    }
    Some(totals)
}
