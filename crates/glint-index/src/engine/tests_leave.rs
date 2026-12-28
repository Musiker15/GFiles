//! An indexed drive that is ejected, or nearly: on a disk made for the test, where there may be one.

use super::*;
use glint_win::removal::testing::TestDisk;
use std::io;
use std::path::Path;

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

/// How many files and folders the index has of the disk, or None while it has none.
fn holds(engine: &Engine, name: &str) -> Option<bool> {
    let slot = engine.slots.read().unwrap().first()?.clone();
    if !slot.ready.load(Ordering::SeqCst) {
        return None;
    }
    let tree = slot.tree.read().unwrap();
    Some(tree.resolve_wtf8(name.as_bytes()).is_some())
}

/// The snapshots in the folder `data`.
fn snapshots(data: &Path) -> usize {
    fs::read_dir(data)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "idx")
        })
        .count()
}

#[test]
fn an_indexed_drive_can_be_ejected_and_its_index_is_saved_first() {
    let Some(disk) = TestDisk::new() else { return };
    let data = std::env::temp_dir().join(format!("glint-index-leave-{}", std::process::id()));
    let _ = fs::remove_dir_all(&data);
    let engine = Engine::start(data.clone(), Some(vec![disk.letter()]), false);
    let ready = || holds(&engine, "nothing").is_some();
    assert!(wait(ready), "{:?}", engine.status());

    // Refused because of another program, it is followed again.
    let open = fs::File::create(disk.root().join("open.txt")).unwrap();
    assert!(wait(|| holds(&engine, "open.txt") == Some(true)));
    assert_eq!(disk.remove().unwrap_err().kind(), io::ErrorKind::ResourceBusy);
    assert!(ready(), "searches go on meanwhile");
    fs::write(disk.root().join("later.txt"), "x").unwrap();
    assert!(
        wait(|| holds(&engine, "later.txt") == Some(true)),
        "{:?}",
        engine.status()
    );

    // Nothing else is open: it goes, with all it held saved.
    drop(open);
    let before = fs::read_dir(&data).unwrap().count();
    fs::write(disk.root().join("last.txt"), "x").unwrap();
    assert!(wait(|| holds(&engine, "last.txt") == Some(true)));
    disk.remove().unwrap();
    assert!(!disk.is_there());
    assert!(
        wait(|| engine.slots.read().unwrap().is_empty()),
        "it is no longer listed"
    );
    assert!(before > 0 && snapshots(&data) == 1);
    let saved = fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "idx"))
        .unwrap();
    let (tree, _) = crate::snapshot::load(&saved).unwrap();
    assert!(tree.resolve_wtf8(b"last.txt").is_some());
    engine.stop();
    let _ = fs::remove_dir_all(&data);
}
