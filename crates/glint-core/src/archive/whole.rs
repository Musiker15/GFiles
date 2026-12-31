//! The files that one archive is made of, for what is done with it as a whole.

use super::open::{read_stamp, spot, stamp_of};
use super::parts::part_files;
use crate::recycle::is_taken;
use glint_model::archives::split_name;
use glint_model::paths::into_text;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};

/// Every file of the archive that the file at `path` belongs to: that one alone for most, all parts of a split zip or
/// 7z, and all volumes of a RAR up to the first that is missing. They are named as the folder has them.
#[must_use]
pub fn files_of(path: &Path) -> Vec<PathBuf> {
    let split = part_files(path);
    if split.len() > 1 {
        return split;
    }
    let volumes = volumes(path);
    if volumes.iter().any(|volume| is_same(volume, path)) {
        volumes
    } else {
        vec![path.to_path_buf()]
    }
}

/// `paths` without those that belong to the archive of one before them, as the volumes of a RAR do that are all chosen.
#[must_use]
pub fn one_each(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut each = Vec::new();
    for path in paths {
        if seen.iter().any(|file| is_same(file, &path)) {
            continue;
        }
        seen.extend(files_of(&path));
        each.push(path);
    }
    each
}

/// [`files_of`] the archive at `path`, when all of them can go to the Recycle Bin without a question. `None` where there
/// is no bin or too little room in it, and when a program has one of them open or the user may not delete it.
#[must_use]
pub fn for_the_bin(path: &Path) -> Option<Vec<PathBuf>> {
    if was_replaced(path) {
        return None;
    }
    let files = files_read(path)?;
    let size = files
        .iter()
        .map(|file| Some(file.metadata().ok()?.len()))
        .sum::<Option<u64>>()?;
    // The bin on a drive must have room for all of them together.
    files
        .iter()
        .all(|file| is_taken(file, size) && may_go(file))
        .then_some(files)
}

/// [`files_of`] the archive at `path`, without volumes that only have a name like its own: a RAR says itself which is its
/// last. `None` when it can't be read any more.
pub(super) fn files_read(path: &Path) -> Option<Vec<PathBuf>> {
    let mut files = files_of(path);
    let names_volume = |file: &PathBuf| {
        file.file_name()
            .and_then(|name| name.to_str())
            .and_then(place)
            .is_some()
    };
    if files.len() > 1 && files.iter().all(names_volume) {
        let spot = spot(path.to_str()?)?.ok()?;
        files.truncate(spot.archive.source.volumes());
    }
    if let Some(end) = files.first().and_then(|first| end_of_7z(first)) {
        let mut begins = 0;
        files.retain(|file| {
            let is_in_it = begins < end;
            begins += file.metadata().map_or(0, |found| found.len());
            is_in_it
        });
    }
    Some(files)
}

/// How long the 7z is that begins in the file at `first`, as it says itself.
fn end_of_7z(first: &Path) -> Option<u64> {
    let mut head = [0; 32];
    File::open(first).ok()?.read_exact(&mut head).ok()?;
    if !head.starts_with(b"7z\xBC\xAF\x27\x1C") {
        return None;
    }
    let number = |at| Some(u64::from_le_bytes(head.get(at..at + 8)?.try_into().ok()?));
    number(12)?.checked_add(number(20)?)?.checked_add(32)
}

/// Whether the archive at `path` isn't the one any more that was read last.
pub(super) fn was_replaced(path: &Path) -> bool {
    let path = into_text(path);
    let read = read_stamp(&path);
    read.is_some_and(|read| stamp_of(&path).ok() != Some(read))
}

/// Whether the file at `path` is by its name a later part of the archive that begins with the one at `first`, or another
/// volume of the same set.
#[must_use]
pub fn goes_with(path: &Path, first: &Path) -> bool {
    let name = |path: &Path| path.file_name().and_then(|name| name.to_str()).map(str::to_lowercase);
    let (Some(own), Some(other)) = (name(path), name(first)) else {
        return false;
    };
    let split = split_name(&other).is_some_and(|archive| {
        own.strip_prefix(archive)
            .and_then(|rest| rest.strip_prefix('.'))
            .is_some_and(|part| part.len() >= 3 && part.bytes().all(|byte| byte.is_ascii_digit()))
    });
    let set = |name: &str| place(name).map(|(set, numbering, _)| (set, numbering));
    path.parent() == first.parent() && (split || set(&own).is_some_and(|own| set(&other) == Some(own)))
}

/// Whether Windows lets the file at `path` be deleted now.
fn may_go(path: &Path) -> bool {
    OpenOptions::new()
        .access_mode(DELETE.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .open(path)
        .is_ok()
}

fn is_same(one: &Path, other: &Path) -> bool {
    let key = |path: &Path| into_text(path).to_lowercase();
    one == other || key(one) == key(other)
}

/// How the volumes of a RAR are numbered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Numbering {
    /// `set.part1.rar`, `set.part2.rar`…
    Part,
    /// `set.rar`, `set.r00`… `set.r99`, `set.s00`…
    Ending,
}

/// What set a volume called `name` belongs to, in lower case, and its place in it from 0.
fn place(name: &str) -> Option<(String, Numbering, usize)> {
    let name = name.to_lowercase();
    let (stem, ending) = name.rsplit_once('.')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if ending == "rar" {
        let part = stem.rsplit_once(".part").filter(|(_, number)| digits(number));
        return Some(match part {
            Some((set, number)) => (
                set.to_owned(),
                Numbering::Part,
                number.parse::<usize>().ok()?.checked_sub(1)?,
            ),
            None => (stem.to_owned(), Numbering::Ending, 0),
        });
    }
    let letter = ending.bytes().next().filter(|letter| (b'r'..=b'z').contains(letter))?;
    let number = ending.get(1..).filter(|number| number.len() == 2 && digits(number))?;
    let place = usize::from(letter - b'r') * 100 + number.parse::<usize>().ok()? + 1;
    Some((stem.to_owned(), Numbering::Ending, place))
}

/// The volumes of the RAR that the file at `path` belongs to, in order and up to the first missing. Empty for other
/// files, and when the first isn't there.
fn volumes(path: &Path) -> Vec<PathBuf> {
    let own = path.file_name().and_then(|name| name.to_str()).and_then(place);
    let (Some((set, numbering, _)), Some(folder)) = (own, path.parent()) else {
        return Vec::new();
    };
    let mut found: Vec<(usize, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let (its_set, its_numbering, at) = place(entry.file_name().to_str()?)?;
            (its_set == set && its_numbering == numbering && entry.path().is_file()).then(|| (at, entry.path()))
        })
        .collect();
    found.sort();
    let in_turn = found.into_iter().enumerate();
    in_turn
        .map_while(|(turn, (at, path))| (turn == at).then_some(path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;

    fn names(files: &[PathBuf]) -> Vec<String> {
        files
            .iter()
            .filter_map(|file| file.file_name().map(into_text))
            .collect()
    }

    fn with(test: &str, files: &[&str]) -> Scratch {
        let dir = Scratch::new(test);
        for file in files {
            std::fs::write(dir.join(file), b"x").expect("a file");
        }
        dir
    }

    #[test]
    fn an_archive_in_several_files_is_all_of_them() {
        let dir = with(
            "whole-files",
            &[
                "a.zip",
                "a.zip.bak",
                "s.7z.001",
                "s.7z.002",
                "s.7z.004",
                "Set.PART01.rar",
                "set.part02.rar",
                "set.part03.rar",
                "set.part05.rar",
                "set.rar",
                "set2.part04.rar",
                "old.rar",
                "old.r00",
                "old.r01",
                "old.s00",
                "older.r02",
            ],
        );
        let of = |name: &str| names(&files_of(&dir.join(name)));
        assert_eq!(of("a.zip"), ["a.zip"]);
        assert_eq!(
            of("s.7z.001"),
            ["s.7z.001", "s.7z.002"],
            "up to the first that is missing"
        );
        let set = ["Set.PART01.rar", "set.part02.rar", "set.part03.rar"];
        assert_eq!(of("set.part01.rar"), set, "as the folder names them");
        assert_eq!(of("set.part03.rar"), set, "from any of them");
        assert_eq!(
            of("set.part05.rar"),
            ["set.part05.rar"],
            "one that doesn't go on from them"
        );
        assert_eq!(of("set.rar"), ["set.rar"]);
        assert_eq!(of("old.rar"), ["old.rar", "old.r00", "old.r01"]);
    }

    #[test]
    fn a_hundred_volumes_go_on_with_the_next_letter() {
        assert_eq!(place("a.r99").map(|(.., at)| at), Some(100));
        assert_eq!(place("A.S00"), Some(("a".into(), Numbering::Ending, 101)));
        assert_eq!(place("a.part0.rar"), None);
        for other in ["a.r0", "a.r000", "a.rx1", "a.q00", "a.txt", "rar"] {
            assert_eq!(place(other), None, "{other}");
        }
    }

    #[test]
    fn volumes_that_are_all_chosen_are_one_archive() {
        let dir = with("whole-each", &["b.zip", "set.part1.rar", "set.part2.rar"]);
        let chosen = ["set.part2.rar", "b.zip", "set.part1.rar"].map(|name| dir.join(name));
        assert_eq!(names(&one_each(chosen.to_vec())), ["set.part2.rar", "b.zip"]);
    }

    #[test]
    fn the_files_of_one_archive_are_told_by_their_names() {
        let goes = |one: &str, first: &str| goes_with(Path::new(one), Path::new(first));
        assert!(goes("C:\\a\\S.7z.002", "C:\\a\\s.7z.001") && goes("C:\\a\\s.zip.1000", "C:\\a\\s.zip.001"));
        assert!(goes("C:\\a\\set.r00", "C:\\a\\set.rar") && goes("C:\\a\\b.part2.rar", "C:\\a\\b.part1.rar"));
        for (one, first) in [
            ("C:\\b\\s.7z.002", "C:\\a\\s.7z.001"),
            ("C:\\a\\t.7z.002", "C:\\a\\s.7z.001"),
            ("C:\\a\\s.7z.txt", "C:\\a\\s.7z.001"),
            ("C:\\a\\s.7z.002", "C:\\a\\s.7z.003"),
            ("C:\\a\\b.part2.rar", "C:\\a\\b.rar"),
            ("C:\\a\\a.zip", "C:\\a\\b.zip"),
        ] {
            assert!(!goes(one, first), "{one} {first}");
        }
    }

    #[test]
    fn a_file_that_is_open_or_gone_may_not_go() {
        let dir = with("whole-open", &["a.zip"]);
        let file = dir.join("a.zip");
        assert!(may_go(&file));
        let held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&file)
            .expect("the file opens");
        assert!(!may_go(&file) && for_the_bin(&file).is_none());
        drop(held);
        assert!(!may_go(&dir.join("b.zip")) && for_the_bin(&dir.join("b.zip")).is_none());
    }
}
