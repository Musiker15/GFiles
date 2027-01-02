//! Drives that aren't connected, searched as they were: in the index saved for each when it was last followed.
//!
//! A drive is away when an index of it is in the data folder and nothing has its letter now. Its index is loaded when a
//! search asks for the drives that are away, and given back once none has for a while. What is found is as old as that
//! index, which the answer says ([`AwayDrive`]).

use super::marks::put_marks;
use super::{Engine, Slot};
use crate::growth::Growth;
use crate::proto::{AwayDrive, VolumeState, VolumeStatus};
use crate::snapshot;
use glint_win::volumes::DriveLetters;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// How long an index that no search asked for stays loaded.
const KEPT_FOR: Duration = Duration::from_mins(10);

/// An index saved in the data folder, by what its file is called.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Saved {
    path: PathBuf,
    /// When the file was written.
    written: SystemTime,
    serial: u64,
    letter: char,
}

impl Saved {
    /// The index in the file at `path`, named as `Engine::snapshot_path` names one: `0123456789ABCDEF-E.idx`.
    fn of(path: PathBuf, written: SystemTime) -> Option<Saved> {
        let (serial, letter) = path.file_name()?.to_str()?.strip_suffix(".idx")?.split_once('-')?;
        let letter = letter.parse().ok().filter(char::is_ascii_uppercase)?;
        let serial = u64::from_str_radix(serial, 16).ok()?;
        Some(Saved {
            path,
            written,
            serial,
            letter,
        })
    }
}

/// An index of a drive that is away, loaded for a search.
pub(super) struct Loaded {
    saved: Saved,
    /// The index and when it was saved (Unix ms). None when the file can't be used, which isn't tried again.
    index: Option<(Arc<Slot>, i64)>,
    used: Instant,
}

/// The saved indexes that stand for a drive each, of `all`: those of letters and drives that `is_there` has are left
/// out, and of several with one letter, or of one drive under several, the last one written is taken.
fn newest(mut all: Vec<Saved>, is_there: impl Fn(&Saved) -> bool) -> Vec<Saved> {
    all.retain(|saved| !is_there(saved));
    all.sort_by_key(|saved| std::cmp::Reverse(saved.written));
    let (mut letters, mut serials) = (HashSet::new(), HashSet::new());
    all.retain(|saved| {
        // Both are looked at: an index that is passed over stands for nothing, so its drive is still to be had.
        let is_new = !letters.contains(&saved.letter) && !serials.contains(&saved.serial);
        if is_new {
            letters.insert(saved.letter);
            serials.insert(saved.serial);
        }
        is_new
    });
    all.sort_by_key(|saved| saved.letter);
    all
}

/// The indexes saved in the folder `data`.
fn saved_in(data: &Path) -> Vec<Saved> {
    let Ok(entries) = fs::read_dir(data) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| Saved::of(entry.path(), entry.metadata().ok()?.modified().ok()?))
        .collect()
}

impl Engine {
    /// The drives that are away, each with its index as it was saved, by letter: those that `is_wanted`. `taken` has the
    /// letters that whoever asks has drives under. None once `gone` says that nobody waits for it any more.
    pub(super) fn away(
        &self,
        taken: u32,
        is_wanted: &dyn Fn(char) -> bool,
        gone: &dyn Fn() -> bool,
    ) -> Option<Vec<(Arc<Slot>, AwayDrive)>> {
        let taken = DriveLetters::from_bits(taken);
        let now = DriveLetters::now();
        self.away_but(
            &|letter| now.contains(letter) || taken.contains(letter),
            is_wanted,
            gone,
        )
    }

    /// [`Engine::away`], with `in_use` saying which letters have a drive now.
    fn away_but(
        &self,
        in_use: &dyn Fn(char) -> bool,
        is_wanted: &dyn Fn(char) -> bool,
        gone: &dyn Fn() -> bool,
    ) -> Option<Vec<(Arc<Slot>, AwayDrive)>> {
        if !self.keeps() {
            return Some(Vec::new());
        }
        let (letters, serials): (HashSet<char>, HashSet<u64>) = {
            let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner);
            let serial = |slot: &Arc<Slot>| *slot.history_of.lock().unwrap_or_else(PoisonError::into_inner);
            (
                slots.iter().map(|slot| slot.letter).collect(),
                slots.iter().filter_map(serial).collect(),
            )
        };
        let all = saved_in(&self.data);
        let is_there = |saved: &Saved| {
            // A letter that has another drive now would lead to that one's files.
            letters.contains(&saved.letter)
                || in_use(saved.letter)
                // The drive is back under another letter.
                || serials.contains(&saved.serial)
                || self.only.as_ref().is_some_and(|only| !only.contains(&saved.letter))
        };
        let mut loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner);
        loaded.retain(|one| all.contains(&one.saved) && !is_there(&one.saved));
        loop {
            // One that can't be used leaves its letter and its drive to the next.
            let is_broken = |saved: &Saved| loaded.iter().any(|one| one.index.is_none() && one.saved == *saved);
            let away = newest(all.clone(), |saved| is_there(saved) || is_broken(saved));
            let away: Vec<Saved> = away.into_iter().filter(|saved| is_wanted(saved.letter)).collect();
            if let Some(next) = away.iter().find(|saved| !loaded.iter().any(|one| one.saved == **saved)) {
                if gone() {
                    return None;
                }
                loaded.push(Loaded {
                    index: self.load_away(next),
                    saved: next.clone(),
                    used: Instant::now(),
                });
                continue;
            }
            let drives = loaded
                .iter_mut()
                .filter(|one| away.contains(&one.saved))
                .filter_map(|one| {
                    one.used = Instant::now();
                    let (slot, saved_at) = one.index.as_ref()?;
                    let drive = AwayDrive {
                        volume: format!("{}:", slot.letter),
                        saved_at: *saved_at,
                    };
                    Some((slot.clone(), drive))
                });
            let mut drives: Vec<_> = drives.collect();
            drives.sort_by_key(|(slot, _)| slot.letter);
            return Some(drives);
        }
    }

    /// Loads the index `saved`. None when it can't be used, which the log says.
    fn load_away(&self, saved: &Saved) -> Option<(Arc<Slot>, i64)> {
        let started = Instant::now();
        let (mut tree, meta) = match snapshot::load(&saved.path) {
            Ok(loaded) => loaded,
            Err(e) => {
                self.log.line(&format!(
                    "{}: the index of the drive that isn't connected can't be used ({e})",
                    saved.letter
                ));
                return None;
            }
        };
        if meta.volume_serial != saved.serial {
            return None;
        }
        // Its names are found all the same.
        if let Err(e) = put_marks(&mut tree, &saved.path, &meta) {
            self.log.line(&format!(
                "{}: the marks of the drive that isn't connected can't be used ({e})",
                saved.letter
            ));
        }
        tree.growth = Growth::default();
        let status = VolumeStatus {
            volume: format!("{}:", saved.letter),
            state: VolumeState::Ready,
            ..Default::default()
        };
        self.log.line(&format!(
            "{}: loaded the index of the drive, which isn't connected, in {:.0} ms",
            saved.letter,
            super::ms(started)
        ));
        Some((Arc::new(Slot::new(saved.letter, tree, true, status)), meta.saved_at))
    }

    /// Gives back the indexes of drives that are away which no search asked for in a while.
    pub(super) fn give_back_away(&self) {
        self.give_back_after(KEPT_FOR);
    }

    fn give_back_after(&self, time: Duration) {
        self.loaded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|one| one.used.elapsed() < time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Rights;
    use crate::proto::{FRAME_HITS, Message, SearchAnswer, SearchMatching, SearchRequest};
    use crate::snapshot::Meta;
    use crate::tree::{Builder, ROOT, ROOT_SEQ, Tree, make_ref};
    use crate::wtf8::Wtf8Buf;

    /// An index with the one file `name`.
    fn tree_with(name: &str) -> Tree {
        let mut builder = Builder::new(0);
        builder.make_room(40);
        builder.record(40, 1, false, 0x20, 0);
        builder.size(40, 7);
        builder.name(40, make_ref(ROOT, ROOT_SEQ), &Wtf8Buf::from(name));
        builder.finish()
    }

    /// A folder of saved indexes, deleted at the end.
    struct Data(PathBuf);

    impl Data {
        fn new(tag: &str) -> Data {
            let data = std::env::temp_dir().join(format!("glint-index-away-{tag}-{}", std::process::id()));
            crate::remove_test_files(&data);
            fs::create_dir_all(&data).unwrap();
            Data(data)
        }

        /// Saves an index with the one file `name`, written `age` seconds ago.
        fn save(&self, serial: u64, letter: char, name: &str, age: u64) {
            let path = self.0.join(format!("{serial:016X}-{letter}.idx"));
            let meta = Meta {
                volume_serial: serial,
                saved_at: 1_000 + i64::try_from(serial).unwrap(),
                ..Default::default()
            };
            snapshot::save(&path, &tree_with(name), &meta).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }

        /// An engine with this folder, following a drive C: with the file `here.txt`.
        fn engine(&self, rights: Rights) -> Engine {
            Engine {
                data: self.0.clone(),
                rights,
                ..Arc::into_inner(Engine::with_tree('C', tree_with("here.txt"))).unwrap()
            }
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            crate::remove_test_files(&self.0);
        }
    }

    /// The letter and file of each drive that is away, with the letters `in_use` taken.
    fn away(engine: &Engine, in_use: &str) -> Vec<(String, i64)> {
        let drives = engine
            .away_but(&|letter| in_use.contains(letter), &|_| true, &|| false)
            .unwrap();
        drives
            .into_iter()
            .map(|(_, drive)| (drive.volume, drive.saved_at))
            .collect()
    }

    #[test]
    fn a_drive_is_away_while_nothing_has_its_letter() {
        let data = Data::new("letters");
        data.save(1, 'X', "x.txt", 0);
        data.save(2, 'Y', "y.txt", 0);
        data.save(3, 'C', "c.txt", 0);
        fs::write(data.0.join("service.log"), "").unwrap();
        fs::write(data.0.join("0000000000000004.idx"), "of an older service").unwrap();
        let engine = data.engine(Rights::Service);
        assert_eq!(away(&engine, "C"), [("X:".into(), 1_001), ("Y:".into(), 1_002)]);
        assert_eq!(
            away(&engine, "CX"),
            [("Y:".into(), 1_002)],
            "another drive has the letter"
        );
        // The drive is followed under another letter.
        *engine.slots.read().unwrap()[0].history_of.lock().unwrap() = Some(2);
        assert_eq!(away(&engine, ""), [("X:".into(), 1_001)]);
        // C: is followed here, whatever Windows says of its letter.
        *engine.slots.read().unwrap()[0].history_of.lock().unwrap() = None;
        assert!(!away(&engine, "").iter().any(|(volume, _)| volume == "C:"));
    }

    #[test]
    fn the_last_index_of_a_letter_and_of_a_drive_stands() {
        let data = Data::new("newest");
        data.save(1, 'X', "old.txt", 500);
        data.save(2, 'X', "new.txt", 10);
        // Drive 2 had another letter before, and drive 1 another one still.
        data.save(2, 'Y', "older.txt", 900);
        data.save(1, 'W', "oldest.txt", 1_000);
        let engine = data.engine(Rights::Service);
        assert_eq!(away(&engine, "C"), [("W:".into(), 1_001), ("X:".into(), 1_002)]);
    }

    #[test]
    fn an_index_that_keeps_nothing_has_no_drive_that_is_away() {
        let data = Data::new("keeps");
        data.save(1, 'X', "x.txt", 0);
        assert_eq!(away(&data.engine(Rights::Own { keep: false }), "C"), []);
        let engine = data.engine(Rights::Own { keep: true });
        assert_eq!(away(&engine, "C").len(), 1);
        engine.keep_nothing();
        assert_eq!(away(&engine, "C"), []);
    }

    #[test]
    fn an_index_is_of_the_drive_and_letter_it_is_named_after_and_only_of_the_letters_followed() {
        let data = Data::new("named");
        data.save(1, 'X', "x.txt", 0);
        data.save(3, 'W', "w.txt", 0);
        fs::copy(
            data.0.join("0000000000000001-X.idx"),
            data.0.join("0000000000000002-Y.idx"),
        )
        .unwrap();
        let engine = data.engine(Rights::Service);
        assert_eq!(away(&engine, "C"), [("W:".into(), 1_003), ("X:".into(), 1_001)]);
        let engine = Engine {
            only: Some(vec!['C', 'W']),
            ..data.engine(Rights::Service)
        };
        assert_eq!(away(&engine, "C"), [("W:".into(), 1_003)]);
    }

    #[test]
    fn a_damaged_index_is_passed_over_and_one_written_anew_is_read_again() {
        let data = Data::new("damaged");
        data.save(1, 'X', "x.txt", 0);
        let path = data.0.join("0000000000000001-X.idx");
        let whole = fs::read(&path).unwrap();
        fs::write(&path, &whole[..whole.len() / 2]).unwrap();
        let engine = data.engine(Rights::Service);
        assert!(away(&engine, "C").is_empty() && away(&engine, "C").is_empty());
        data.save(1, 'X', "x.txt", 30);
        assert_eq!(away(&engine, "C").len(), 1);
    }

    /// The drives that are away, with every letter `in_use` or none.
    fn all(engine: &Engine, in_use: bool) -> Vec<(Arc<Slot>, AwayDrive)> {
        engine.away_but(&|_| in_use, &|_| true, &|| false).unwrap()
    }

    #[test]
    fn a_damaged_index_leaves_the_letter_to_the_one_before_it() {
        let data = Data::new("before");
        data.save(1, 'X', "x.txt", 50);
        data.save(2, 'X', "broken.txt", 0);
        fs::write(data.0.join("0000000000000002-X.idx"), "broken").unwrap();
        assert_eq!(away(&data.engine(Rights::Service), "C"), [("X:".into(), 1_001)]);
    }

    #[test]
    fn only_the_drives_that_are_wanted_are_loaded_and_none_for_nobody() {
        let data = Data::new("wanted");
        data.save(1, 'X', "x.txt", 0);
        data.save(2, 'Y', "y.txt", 0);
        let engine = data.engine(Rights::Service);
        assert!(engine.away_but(&|_| false, &|_| true, &|| true).is_none());
        assert!(engine.loaded.lock().unwrap().is_empty());
        let drives = engine.away_but(&|_| false, &|letter| letter == 'Y', &|| false).unwrap();
        assert_eq!((drives.len(), drives[0].0.letter), (1, 'Y'));
        assert_eq!(engine.loaded.lock().unwrap().len(), 1);
        // The letters that whoever asks has.
        let bits = (1 << 23) | (1 << 24);
        assert!(engine.away(bits, &|_| true, &|| false).unwrap().is_empty());
    }

    #[test]
    fn an_index_stays_loaded_between_searches_and_is_given_back_later() {
        let data = Data::new("loaded");
        data.save(1, 'X', "x.txt", 0);
        let engine = data.engine(Rights::Service);
        let first = all(&engine, false);
        engine.give_back_away();
        assert!(Arc::ptr_eq(&first[0].0, &all(&engine, false)[0].0));
        engine.give_back_after(Duration::ZERO);
        assert!(engine.loaded.lock().unwrap().is_empty());
        // One that is connected again isn't held either.
        all(&engine, false);
        all(&engine, true);
        assert!(engine.loaded.lock().unwrap().is_empty());
    }

    /// What a search of C: finds, and the drives that its plan says are away.
    fn search(engine: &Engine, query: &str, away: bool) -> (Vec<String>, Vec<AwayDrive>) {
        let request = SearchRequest {
            query: query.into(),
            roots: vec![r"C:\".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: SearchMatching {
                rank: true,
                fuzzy: false,
            },
            answer: SearchAnswer {
                away,
                ..Default::default()
            },
        };
        let mut wire = Vec::new();
        engine.search_until(&request, false, &mut wire, &|| false).unwrap();
        let (mut found, mut drives) = (Vec::new(), Vec::new());
        let mut reader = wire.as_slice();
        while let Some((kind, payload)) = crate::proto::read_frame(&mut reader, crate::proto::MAX_FRAME).unwrap() {
            if kind == FRAME_HITS {
                found.extend(
                    crate::proto::decode_hits(&payload)
                        .unwrap()
                        .into_iter()
                        .map(|hit| hit.path),
                );
            } else if let Ok(Message::Plan { away, .. }) = serde_json::from_slice(&payload) {
                drives = away;
            }
        }
        found.sort();
        (found, drives)
    }

    #[test]
    fn a_search_that_asks_finds_what_was_on_the_drive_and_says_how_old_it_is() {
        // A letter that no drive of this PC has: the search asks Windows.
        let letters = DriveLetters::now();
        let Some(free) = ('D'..='Z').rev().find(|&letter| !letters.contains(letter)) else {
            return;
        };
        let data = Data::new("search");
        data.save(5, free, "there.txt", 0);
        let engine = data.engine(Rights::Service);
        let drive = AwayDrive {
            volume: format!("{free}:"),
            saved_at: 1_005,
        };
        let there = format!(r"{free}:\there.txt");
        assert_eq!(search(&engine, "here", false), (vec![r"C:\here.txt".into()], vec![]));
        assert_eq!(
            search(&engine, "here", true),
            (vec![r"C:\here.txt".into(), there.clone()], vec![drive.clone()])
        );
        assert_eq!(search(&engine, &format!(r"path:{free}:\ here"), true).0, [there]);
        // A drive that the query doesn't name isn't said to be away.
        assert_eq!(
            search(&engine, r"path:C:\ here", true),
            (vec![r"C:\here.txt".into()], vec![])
        );
        // Marks an own index can't know are left to whoever asks, who can't read them from there.
        let own = data.engine(Rights::Own { keep: true });
        assert_eq!(search(&own, "here", true).1, [drive]);
        assert_eq!(search(&own, "tag:x", true).1, []);
    }
}
