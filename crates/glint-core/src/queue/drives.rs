//! What a copy has to know of the drives it is between: how many files at once suit each, and which are one drive, so
//! that two copies don't slow each other down.

use glint_model::paths::into_text;
use glint_win::volumes::{self, DriveType};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::hash::Hash;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf, Prefix};

const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

/// A drive, as far as copying is concerned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drive {
    /// What two paths on the same drive have in common: the number of their disk, or the server.
    pub(crate) id: String,
    /// How many files it copies at once without getting slower.
    pub(crate) at_once: usize,
}

/// How many files at once suit a hard disk, which has to seek between them, and a USB stick.
const ONE: usize = 1;
/// How many suit a server, and a drive that doesn't say what it is.
const FEW: usize = 2;
/// How many suit an SSD on a SATA cable or in a USB case.
const MANY: usize = 8;
/// How many suit an SSD on the PCI Express bus.
const MOST: usize = 16;

impl Drive {
    /// The drive that `path` is on.
    pub(crate) fn of(path: &Path) -> Drive {
        let server = |name: &OsStr| Drive {
            id: format!(r"\\{}", into_text(name).to_lowercase()),
            at_once: FEW,
        };
        match path.components().next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Drive::at(char::from(letter)),
                Prefix::UNC(name, _) | Prefix::VerbatimUNC(name, _) => server(name),
                _ => Drive {
                    id: into_text(prefix.as_os_str()).to_lowercase(),
                    at_once: FEW,
                },
            },
            _ => Drive {
                id: String::new(),
                at_once: FEW,
            },
        }
    }

    /// The drive with a letter.
    fn at(letter: char) -> Drive {
        let root = PathBuf::from(format!(r"{letter}:\"));
        let kind = volumes::drive_type(&root);
        if kind == DriveType::Remote
            && let Some(share) = glint_win::network::mapped_share(letter)
        {
            return Drive::of(Path::new(&share));
        }
        // Discs are numbered apart from the disks.
        let disk = (kind != DriveType::CdRom)
            .then(|| volumes::disk_number(&root).ok())
            .flatten();
        let id = disk.map_or_else(|| letter.to_lowercase().collect(), |disk| format!("disk {disk}"));
        Drive {
            id,
            at_once: at_once(
                kind,
                volumes::seeks(&root).ok(),
                volumes::is_nvme(&root).unwrap_or(false),
            ),
        }
    }
}

/// How many files at once suit a drive of `kind` that `seeks`, when it says so, and may be an `nvme` SSD.
fn at_once(kind: DriveType, seeks: Option<bool>, nvme: bool) -> usize {
    match (kind, seeks) {
        (DriveType::RamDisk, _) => MOST,
        (DriveType::Remote, _) | (DriveType::Fixed, None) => FEW,
        (DriveType::Fixed, Some(false)) => {
            if nvme {
                MOST
            } else {
                MANY
            }
        }
        _ => ONE,
    }
}

/// The drives that `paths` are on, each once.
pub(crate) fn drives_of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Drive> {
    let mut seen = HashSet::new();
    let mut drives: Vec<Drive> = Vec::new();
    for path in paths {
        // Thousands of paths of one drive are asked about once.
        if seen.insert(path.components().next()) {
            let drive = Drive::of(path);
            if !drives.iter().any(|known| known.id == drive.id) {
                drives.push(drive);
            }
        }
    }
    drives
}

/// Keeps the drives of this PC that `paths` are on in it, as long as what it gives lives: Windows ejects none on which
/// something is open, and between two files a copy has nothing open there.
pub(crate) fn keep_in<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<File> {
    let letters: HashSet<u8> = paths
        .into_iter()
        .filter_map(|path| match path.components().next()? {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(letter.to_ascii_uppercase()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    letters
        .into_iter()
        .filter_map(|letter| {
            // A folder is opened for its attributes only, and stays free to be changed.
            OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(format!(r"{}:\", char::from(letter)))
                .ok()
        })
        .collect()
}

/// How many files at once suit the slowest of `drives`.
pub(crate) fn slowest(drives: &[Drive]) -> usize {
    drives.iter().map(|drive| drive.at_once).min().unwrap_or(ONE)
}

/// `items` with one of each `group` in turn, each group's in their order: threads that copy into one folder wait for
/// each other, and those that copy into different ones don't.
pub(crate) fn in_turn<T, K: Eq + Hash>(items: Vec<T>, group: impl Fn(&T) -> K) -> Vec<T> {
    let mut places: HashMap<K, usize> = HashMap::new();
    let mut lists: Vec<Vec<T>> = Vec::new();
    let mut mixed = Vec::with_capacity(items.len());
    for item in items {
        let at = *places.entry(group(&item)).or_insert_with(|| {
            lists.push(Vec::new());
            lists.len() - 1
        });
        lists[at].push(item);
    }
    let mut groups: Vec<std::vec::IntoIter<T>> = lists.into_iter().map(Vec::into_iter).collect();
    while !groups.is_empty() {
        groups.retain_mut(|group| group.next().map(|item| mixed.push(item)).is_some());
    }
    mixed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_drive_gets_the_threads_that_suit_it() {
        use DriveType::{CdRom, Fixed, RamDisk, Remote, Removable, Unknown};
        for (kind, seeks, nvme, expected) in [
            (Fixed, Some(false), true, 16),
            (Fixed, Some(false), false, 8),
            (Fixed, Some(true), false, 1),
            (Fixed, None, false, 2),
            // A stick, whatever it says of itself.
            (Removable, Some(false), false, 1),
            (Removable, None, false, 1),
            (Remote, None, false, 2),
            (RamDisk, None, false, 16),
            (CdRom, None, false, 1),
            (Unknown, None, false, 1),
        ] {
            assert_eq!(at_once(kind, seeks, nvme), expected, "{kind:?} {seeks:?} {nvme}");
        }
        let drive = |id: &str, at_once| Drive { id: id.into(), at_once };
        assert_eq!(slowest(&[drive("a", 16), drive("b", 1), drive("c", 8)]), 1);
    }

    #[test]
    fn paths_of_one_server_or_disk_are_on_one_drive() {
        let paths = [r"\\NAS\films\a", r"\\?\UNC\nas\music\b", r"\\other\films"].map(Path::new);
        let ids: Vec<String> = drives_of(paths).into_iter().map(|drive| drive.id).collect();
        assert_eq!(ids, [r"\\nas", r"\\other"]);
        let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let plain = PathBuf::from(temp.to_str().unwrap().trim_start_matches(r"\\?\"));
        assert_eq!(drives_of([temp.as_path(), plain.as_path()]).len(), 1);
    }

    #[test]
    fn files_are_taken_from_every_folder_in_turn() {
        let files = ["a1", "a2", "a3", "b1", "c1", "c2"].to_vec();
        let mixed = in_turn(files, |file| file.chars().next());
        assert_eq!(mixed, ["a1", "b1", "c1", "a2", "c2", "a3"]);
    }
}
