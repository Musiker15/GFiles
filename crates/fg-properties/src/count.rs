//! What is in folders: how many files and folders, and how big they are together.

use glint_model::entries::attr;
use glint_win::files::{SizedScan, on_disk};
use glint_win::text::exact_path;
use glint_win::volumes::volume_of;
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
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

/// What is numbered by one file system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Drive {
    /// By its serial number.
    Serial(u32),
    /// The one of the folder that was given at this place, where Windows doesn't say.
    Nth(usize),
}

/// The drive of the folder at `path`, which was given at the place `at`. All that is in it is there too: another drive
/// that is mounted in a folder is a link.
fn drive_of(path: &Path, at: usize) -> Drive {
    let found = crate::overview::open(path).and_then(|folder| volume_of(&folder));
    found.map_or(Drive::Nth(at), |volume| Drive::Serial(volume.serial))
}

/// The files seen so far, by the number that all names of one have. Another drive gives the same numbers to its own.
#[derive(Default)]
struct Numbered(HashSet<(Drive, u128)>);

impl Numbered {
    fn is_new(&mut self, drive: Drive, number: u128) -> bool {
        self.0.insert((drive, number))
    }
}

/// Counts the files at `paths` and everything in the folders there. Links to other places aren't followed, except one
/// that is itself in `paths`. What is in a folder of `paths` and in `paths` itself counts once. `progress` hears of it now and then. `None` once `stop` is set.
pub fn count(paths: &[PathBuf], stop: &AtomicBool, progress: &dyn Fn(Totals)) -> Option<Totals> {
    let mut totals = Totals::default();
    let mut waiting = Vec::new();
    let mut asked = HashSet::with_capacity(paths.len());
    asked.extend(paths.iter().map(PathBuf::as_path));
    let apart = |path: &&PathBuf| !path.ancestors().skip(1).any(|above| asked.contains(above));
    for (at, path) in paths.iter().filter(apart).enumerate() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match std::fs::symlink_metadata(exact_path(path)) {
            Ok(found) if found.file_attributes() & attr::DIRECTORY != 0 => {
                totals.folders += u64::from(paths.len() > 1);
                // One alone is on one drive.
                let drive = if paths.len() > 1 {
                    drive_of(path, at)
                } else {
                    Drive::Nth(0)
                };
                waiting.push((path.clone(), drive));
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
    let mut numbered = Numbered::default();
    while let Some((folder, drive)) = waiting.pop() {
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
                waiting.push((folder.join(entry.name()), drive));
                continue;
            }
            totals.files += 1;
            totals.size += entry.size();
            let taken = entry.on_disk();
            if taken > 0 && entry.number().is_none_or(|number| numbered.is_new(drive, number)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_drives_give_the_same_numbers_to_files_of_their_own() {
        let mut seen = Numbered::default();
        assert!(seen.is_new(Drive::Serial(1), 42));
        assert!(!seen.is_new(Drive::Serial(1), 42), "another name of it");
        assert!(seen.is_new(Drive::Serial(2), 42));
        assert!(seen.is_new(Drive::Nth(0), 42) && seen.is_new(Drive::Nth(1), 42));
        let windows = std::env::var("SystemRoot").unwrap();
        let (here, inside) = (Path::new(&windows), Path::new(&windows).join("System32"));
        assert!(matches!(drive_of(here, 0), Drive::Serial(_)));
        assert_eq!(drive_of(here, 0), drive_of(&inside, 1));
        assert_eq!(drive_of(&here.join("no such folder"), 7), Drive::Nth(7));
    }
}
