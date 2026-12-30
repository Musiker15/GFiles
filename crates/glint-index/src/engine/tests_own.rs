//! The index of an account's own (own.rs), on the drive with the folder for temporary files: it is told of a folder
//! made for the test, and then follows the drive's real change journal.

use super::*;
use crate::proto::{self, SearchAnswer, SearchMatching, SearchRequest};
use crate::refs::{id_of, open_dir};
use crate::tree::{Builder, ROOT, Rec, split_ref};
use crate::volume::{Journal, Volume};
use crate::wtf8::Wtf8Buf;
use glint_win::removal::testing::TestDisk;
use std::collections::{BTreeMap, HashMap};
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

/// An index that knows of one folder, and what is done in it since.
struct Followed {
    engine: Arc<Engine>,
    slot: Arc<Slot>,
    volume: Volume,
    journal: Journal,
    cursor: i64,
    base: PathBuf,
    /// The folder the index has, inside `base`.
    dir: PathBuf,
}

impl Followed {
    fn new(tag: &str) -> Followed {
        let base = std::env::temp_dir().join(format!("glint-index-own-{tag}-{}", std::process::id()));
        crate::remove_test_files(&base);
        fs::create_dir_all(base.join("seen")).unwrap();
        fs::create_dir_all(base.join("elsewhere")).unwrap();
        let base = fs::canonicalize(&base).unwrap();
        let dir = base.join("seen");
        let letter = base.to_str().unwrap().chars().nth(4).unwrap();

        let volume = Volume::open_own(letter).unwrap();
        let journal = volume.journal().unwrap().expect("a drive with a change journal");
        // `base` stands right below the root, though its name on the disk is longer. What is between them isn't in the
        // index, so what other programs do there leaves this alone.
        let mut builder = Builder::new(0);
        let mut above = id_of(&open_dir(&format!(r"\\?\{letter}:\")).unwrap()).unwrap();
        for (name, at) in [("base", &base), ("seen", &dir)] {
            let id = id_of(&open_dir(at.to_str().unwrap()).unwrap()).unwrap();
            let (n, seq) = split_ref(u64::try_from(id).unwrap());
            let n = u32::try_from(n).unwrap();
            builder.make_room(n);
            builder.record(n, seq, true, 0x10, 0);
            builder.name(n, u64::try_from(above).unwrap(), &Wtf8Buf::from(name));
            above = id;
        }
        let engine = Engine::with_trees([(letter, builder.finish())]);
        let engine = Arc::new(Engine {
            rights: Rights::Own { keep: false },
            ..Arc::into_inner(engine).unwrap()
        });
        let slot = engine.slots.read().unwrap()[0].clone();
        Followed {
            engine,
            slot,
            volume,
            cursor: journal.next_usn,
            journal,
            base,
            dir,
        }
    }

    /// Takes in what the journal has, and returns the paths below the folder with their sizes.
    fn catch_up(&mut self) -> BTreeMap<String, u64> {
        let mut page = vec![0; 1 << 16];
        loop {
            let read = self
                .engine
                .apply(
                    &self.volume,
                    &self.slot,
                    &mut self.cursor,
                    self.journal.id,
                    Some(0),
                    &mut page,
                )
                .unwrap();
            if read.records == 0 {
                break;
            }
        }
        self.paths()
    }

    fn paths(&self) -> BTreeMap<String, u64> {
        let tree = self.slot.tree.read().unwrap();
        let mut cache = HashMap::new();
        let mut paths = BTreeMap::new();
        for n in 0..u32::try_from(tree.record_count()).unwrap() {
            for id in tree.links_of(n).collect::<Vec<_>>() {
                let Some(path) = tree.path(id, &mut cache) else {
                    continue;
                };
                let path = String::from_utf8(path).unwrap();
                if let Some(path) = path.strip_prefix(r"base\seen\") {
                    let rec = tree.rec(n).unwrap();
                    paths.insert(path.to_string(), if rec.dir() { 0 } else { rec.size() });
                }
            }
        }
        paths
    }
}

impl Drop for Followed {
    fn drop(&mut self) {
        crate::remove_test_files(&self.base);
    }
}

fn map(paths: &[(&str, u64)]) -> BTreeMap<String, u64> {
    paths.iter().map(|&(path, size)| (path.to_string(), size)).collect()
}

/// Has `icacls` change who may do what with `path`.
fn permit(path: &Path, change: &[&str]) {
    let done = Command::new("icacls").arg(path).args(change).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stdout));
}

/// Denies this account `right` to `path`, or takes that back.
fn deny(path: &Path, right: Option<&str>) {
    let sid = win::current_user_sid().unwrap();
    match right {
        Some(right) => permit(path, &["/deny", &format!("*{sid}:({right})")]),
        None => permit(path, &["/remove:d", &format!("*{sid}")]),
    }
}

#[test]
fn follows_files_as_they_come_change_move_and_go() {
    let mut index = Followed::new("follows");
    let dir = index.dir.clone();
    assert_eq!(index.catch_up(), map(&[]));

    fs::create_dir_all(dir.join("a").join("b")).unwrap();
    fs::write(dir.join("a").join("b").join("one ünï.txt"), b"12345").unwrap();
    fs::write(dir.join("two.txt"), b"1").unwrap();
    assert_eq!(
        index.catch_up(),
        map(&[("a", 0), (r"a\b", 0), (r"a\b\one ünï.txt", 5), ("two.txt", 1)])
    );

    fs::write(dir.join("two.txt"), b"123").unwrap();
    fs::rename(dir.join("a"), dir.join("c")).unwrap();
    fs::hard_link(dir.join("two.txt"), dir.join("c").join("also two.txt")).unwrap();
    assert_eq!(
        index.catch_up(),
        map(&[
            ("c", 0),
            (r"c\also two.txt", 3),
            (r"c\b", 0),
            (r"c\b\one ünï.txt", 5),
            ("two.txt", 3),
        ])
    );

    // One name goes and the file stays by the other.
    fs::remove_file(dir.join("two.txt")).unwrap();
    fs::remove_dir_all(dir.join("c").join("b")).unwrap();
    assert_eq!(index.catch_up(), map(&[("c", 0), (r"c\also two.txt", 3)]));

    // Out of the folder and back in again.
    let elsewhere = index.base.join("elsewhere");
    fs::rename(dir.join("c"), elsewhere.join("c")).unwrap();
    assert_eq!(index.catch_up(), map(&[]));
    fs::rename(elsewhere.join("c"), dir.join("d")).unwrap();
    assert_eq!(index.catch_up(), map(&[("d", 0), (r"d\also two.txt", 3)]));
}

#[test]
fn a_folder_from_where_the_index_doesnt_look_comes_with_all_that_is_in_it() {
    let mut index = Followed::new("into-sight");
    let outside = index.base.join("elsewhere").join("box");
    fs::create_dir_all(outside.join("deep").join("deeper")).unwrap();
    fs::write(outside.join("deep").join("deeper").join("old.txt"), b"1234").unwrap();
    assert_eq!(index.catch_up(), map(&[]), "nothing of another folder");
    fs::rename(&outside, index.dir.join("box")).unwrap();
    assert_eq!(
        index.catch_up(),
        map(&[
            ("box", 0),
            (r"box\deep", 0),
            (r"box\deep\deeper", 0),
            (r"box\deep\deeper\old.txt", 4),
        ])
    );
}

#[test]
fn what_is_in_a_folder_the_account_may_not_open_stays_out_until_it_may() {
    let mut index = Followed::new("closed");
    let closed = index.dir.join("closed");
    fs::create_dir(&closed).unwrap();
    // Listing it is denied. A file in it can be made and opened by who knows its path.
    deny(&closed, Some("RD"));
    fs::write(closed.join("secret.txt"), b"12").unwrap();
    let seen = index.catch_up();
    fs::write(closed.join("secret.txt"), b"1234").unwrap();
    let again = index.catch_up();
    deny(&closed, None);
    assert_eq!((seen, again), (map(&[("closed", 0)]), map(&[("closed", 0)])));
    assert_eq!(index.catch_up(), map(&[("closed", 0), (r"closed\secret.txt", 4)]));
}

#[test]
fn a_file_that_cant_be_opened_is_known_from_its_folder() {
    let mut index = Followed::new("denied");
    let file = index.dir.join("shut.txt");
    fs::write(&file, b"123456").unwrap();
    deny(&file, Some("RA,RD,REA"));
    let seen = index.catch_up();
    deny(&file, None);
    assert_eq!(seen, map(&[("shut.txt", 6)]));
}

#[test]
fn a_folder_that_cant_be_opened_keeps_what_is_in_it() {
    let mut index = Followed::new("denied-folder");
    // What is made in it is this account's alone. An administrator's files could else be open to all administrators.
    let me = format!("*{}", win::current_user_sid().unwrap());
    permit(&index.dir, &["/inheritance:r", "/grant:r", &format!("{me}:(OI)(CI)F")]);
    let folder = index.dir.join("shut");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a.txt"), b"1").unwrap();
    assert_eq!(index.catch_up().len(), 2);
    // Now it can neither be listed nor asked itself. The journal names it as the folder that `b.txt` is in, not where
    // it is, so there is nothing to say about it: it isn't gone.
    let may_write = format!("{me}:(WD,AD,DC,X,S,RC,WDAC,DE)");
    permit(&folder, &["/inheritance:r", "/grant:r", &may_write]);
    index.catch_up();
    fs::write(folder.join("b.txt"), b"12").unwrap();
    let seen = index.catch_up();
    let rights = Command::new("icacls").arg(&folder).output().unwrap().stdout;
    permit(&folder, &["/reset", "/t"]);
    assert_eq!(
        seen,
        map(&[("shut", 0), (r"shut\a.txt", 1)]),
        "{}",
        String::from_utf8_lossy(&rights)
    );
    let all = map(&[("shut", 0), (r"shut\a.txt", 1), (r"shut\b.txt", 2)]);
    assert_eq!(index.catch_up(), all, "and once it is open again");
}

#[test]
fn a_record_that_went_to_another_file_holds_that_one() {
    let mut index = Followed::new("reused");
    // NTFS gives the records of deleted files to the next ones.
    for round in 0..20 {
        let file = index.dir.join(format!("{round}.txt"));
        fs::write(&file, vec![0; round + 1]).unwrap();
        if round < 19 {
            fs::remove_file(&file).unwrap();
        }
    }
    assert_eq!(index.catch_up(), map(&[("19.txt", 20)]));
}

#[test]
fn news_of_the_drive_end_the_wait_for_them() {
    let index = Followed::new("waits");
    let waiter = index.volume.waiter().unwrap();
    let now = index.volume.journal().unwrap().unwrap();
    let file = index.dir.join("news.txt");
    let writer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        fs::write(file, b"1").unwrap();
    });
    // Another program's change may come first.
    let read = waiter.wait(now.next_usn, now.id, &mut [0; 4096]).unwrap();
    assert!(read > 8, "a record came");
    writer.join().unwrap();
}

#[test]
fn the_walk_counts_what_it_may_not_list_and_keeps_each_name() {
    let index = Followed::new("walk");
    let dir = &index.dir;
    fs::create_dir_all(dir.join("sub").join("closed")).unwrap();
    fs::write(dir.join("sub").join("a.txt"), b"123").unwrap();
    fs::hard_link(dir.join("sub").join("a.txt"), dir.join("b.txt")).unwrap();
    fs::write(dir.join("sub").join("closed").join("secret.txt"), b"1").unwrap();
    deny(&dir.join("sub").join("closed"), Some("RD"));
    let root = open_dir(dir.to_str().unwrap()).unwrap();
    let tree = crate::own::scan(&root, 0, &|_, _| true);
    let stopped = crate::own::scan(&root, 0, &|_, _| false);
    deny(&dir.join("sub").join("closed"), None);

    let tree = tree.unwrap();
    assert_eq!((tree.stats().files, tree.stats().folders, tree.left_out), (1, 2, 1));
    let id = u64::try_from(id_of(&open_dir(dir.join("sub").to_str().unwrap()).unwrap()).unwrap()).unwrap();
    let (sub, seq) = split_ref(id);
    let sub = tree.rec(u32::try_from(sub).unwrap()).unwrap();
    assert!(sub.used() && sub.dir() && sub.seq() == seq);
    let file = (0..u32::try_from(tree.record_count()).unwrap())
        .find(|&n| n != ROOT && tree.rec(n).is_some_and(|r| r.used() && !r.dir()))
        .unwrap();
    let mut names: Vec<_> = tree.links_of(file).map(|id| tree.name(id).into_owned()).collect();
    names.sort();
    assert_eq!(
        (names, tree.rec(file).map(Rec::size)),
        (vec!["a.txt".into(), "b.txt".into()], Some(3))
    );
    assert_eq!(fs::metadata(dir.join("b.txt")).unwrap().file_size(), 3);
    assert_eq!(stopped.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
}

#[test]
fn an_index_of_the_accounts_own_leaves_no_files() {
    let data = std::env::temp_dir().join(format!("glint-index-own-none-{}", std::process::id()));
    let engine = Engine::start_with(data.clone(), Some(vec![]), false, Rights::Own { keep: false });
    assert!(engine.is_own() && engine.status().own);
    engine.stop();
    assert!(!data.exists());
    let service = Engine::start(data.clone(), Some(vec![]), false);
    assert!(!service.is_own() && !service.status().own);
    service.stop();
    assert!(data.exists());
    crate::remove_test_files(&data);
}

#[test]
fn a_search_for_tags_leaves_the_drives_to_who_asks() {
    let covered = |rights, query: &str| {
        let engine = Engine::with_trees([('T', Builder::new(0).finish())]);
        let engine = Engine {
            rights,
            ..Arc::into_inner(engine).unwrap()
        };
        let request = SearchRequest {
            query: query.into(),
            roots: vec![r"T:\".into()],
            hidden: false,
            exclude: vec![],
            max_results: None,
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let mut wire = Vec::new();
        engine.search_until(&request, false, &mut wire, &|| false).unwrap();
        let mut reader = wire.as_slice();
        while let Some((_, payload)) = proto::read_frame(&mut reader, proto::MAX_FRAME).unwrap() {
            if let Ok(proto::Message::Plan { skipped, .. }) = serde_json::from_slice(&payload) {
                return skipped.is_empty();
            }
        }
        panic!("no plan")
    };
    let own = Rights::Own { keep: false };
    assert!(covered(own, "x") && covered(Rights::Service, "tag:x"));
    assert!(!covered(own, "tag:x"), "it knows no tags");
}

#[test]
fn an_index_that_is_told_to_keep_nothing_saves_nothing() {
    let engine = Engine {
        rights: Rights::Own { keep: true },
        ..Arc::into_inner(Engine::with_trees([])).unwrap()
    };
    assert!(engine.keeps());
    engine.keep_nothing();
    assert!(!engine.keeps());
}

#[test]
fn a_drive_that_is_read_in_vain_is_left_alone_for_longer_and_longer() {
    let pauses = [1, 2, 3, 7, 100].map(|times| follow::pause_after(times).as_secs());
    assert_eq!(pauses, [30, 60, 120, 1800, 1800]);
}

/// Waits until `there` says so, and says whether it did.
fn wait(there: impl Fn() -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(60);
    while !there() {
        if Instant::now() > until {
            return false;
        }
        thread::sleep(Duration::from_millis(50));
    }
    true
}

#[test]
fn a_whole_drive_is_read_followed_and_kept_when_asked() {
    // On a PC where a test may make a disk: with administrator rights, which this index doesn't use.
    let Some(disk) = TestDisk::new() else { return };
    let holds = |engine: &Engine, name: &str| {
        let slot = engine.slots.read().unwrap().first().cloned();
        slot.is_some_and(|slot| {
            slot.ready.load(Ordering::SeqCst) && slot.tree.read().unwrap().resolve_wtf8(name.as_bytes()).is_some()
        })
    };
    let source = |engine: &Engine| engine.status().volumes[0].source;
    let data = std::env::temp_dir().join(format!("glint-index-own-disk-{}", std::process::id()));
    crate::remove_test_files(&data);
    fs::create_dir_all(disk.root().join("old").join("deep")).unwrap();
    let start = |keep| Engine::start_with(data.clone(), Some(vec![disk.letter()]), false, Rights::Own { keep });

    // Without a change journal it can't follow the drive, nor turn one on. A new disk has none, unless Windows or
    // another program was faster.
    let off = Command::new("fsutil")
        .args(["usn", "deletejournal", "/n", &format!("{}:", disk.letter())])
        .output()
        .unwrap();
    let engine = start(false);
    assert!(
        wait(|| engine.status().volumes[0].error.is_some()),
        "{:?}, fsutil: {}",
        engine.status(),
        String::from_utf8_lossy(&off.stdout)
    );
    assert!(!holds(&engine, "old"));
    engine.stop();
    Volume::open(disk.letter()).unwrap().create_journal().unwrap();

    let engine = start(false);
    assert!(wait(|| holds(&engine, r"old\deep")), "{:?}", engine.status());
    fs::create_dir(disk.root().join("new")).unwrap();
    assert!(wait(|| holds(&engine, "new")), "{:?}", engine.status());
    engine.stop();
    assert!(!data.exists(), "nothing is kept unless it is asked for");

    let engine = start(true);
    assert!(wait(|| holds(&engine, "new")), "{:?}", engine.status());
    assert_eq!(source(&engine), proto::VolumeSource::Scan);
    fs::create_dir(disk.root().join("last")).unwrap();
    assert!(wait(|| holds(&engine, "last")), "{:?}", engine.status());
    engine.stop();
    fs::rename(disk.root().join("old"), disk.root().join("between")).unwrap();
    let engine = start(true);
    assert!(
        wait(|| holds(&engine, r"between\deep") && holds(&engine, "last")),
        "{:?}",
        engine.status()
    );
    assert_eq!(source(&engine), proto::VolumeSource::Snapshot);
    assert!(!holds(&engine, "old"));
    engine.stop();
    crate::remove_test_files(&data);
}
