//! Folders let go when their drive is wanted, and watched again when it stays.

use super::*;
use crate::host::{AppHandle, Manager};
use glint_win::removal::testing::TestDisk;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

/// Long enough for a second watch to have begun, on a PC that is busy with other tests.
const PATIENCE: Duration = Duration::from_secs(20);

/// An app that keeps what it is told, and its window.
fn app() -> (AppHandle, Window, Receiver<Event>) {
    let (tell, told) = channel();
    let app = AppHandle::new(
        move |event| {
            let _ = tell.send(event);
        },
        |task| task(),
        |_| {},
    );
    app.manage(FolderWatcher::default());
    let window = Window::new(app.clone(), "test", 0, || 1.);
    (app, window, told)
}

/// A folder in a folder of its own. While one of them is open, neither its parent nor the parent's name can change.
struct Nested(PathBuf);

impl Nested {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().join(format!("glint-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("parent").join("child")).unwrap();
        Self(base)
    }

    fn child(&self) -> String {
        self.0.join("parent").join("child").to_str().unwrap().into()
    }

    /// Whether the child is open.
    fn is_open(&self) -> bool {
        let (parent, other) = (self.0.join("parent"), self.0.join("other"));
        if std::fs::rename(&parent, &other).is_err() {
            return true;
        }
        std::fs::rename(&other, &parent).unwrap();
        false
    }
}

impl Drop for Nested {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn watch_now(app: &AppHandle, window: &Window, paths: &[&str]) {
    let paths = paths.iter().map(ToString::to_string).collect();
    let watching = watch_dirs(window.clone(), app.state::<FolderWatcher>(), paths);
    crate::host::async_runtime::block_on(watching).unwrap();
}

/// The one folder that `app` watches.
fn only(app: &AppHandle) -> Arc<Folder> {
    let state = app.state::<FolderWatcher>();
    let watched = state.0.lock().unwrap();
    let mut folders = watched.folders.values();
    let only = folders.next().unwrap().folder.clone();
    assert!(folders.next().is_none());
    only
}

#[test]
fn a_folder_is_closed_when_the_answer_is_given_and_watched_again_when_its_drive_stays() {
    let nested = Nested::new("stays");
    let (app, window, told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    assert!(nested.is_open(), "the test wouldn't see it closed");
    let folder = only(&app);
    for (wanted, over) in [
        (Removal::Asked, Removal::Refused),
        (Removal::LockAsked, Removal::LockOver),
    ] {
        folder.heard(wanted);
        assert!(!nested.is_open(), "{wanted:?}");
        // What changes until it is watched again is on its list too.
        std::fs::write(nested.0.join("parent").join("child").join("missed.txt"), "").unwrap();
        folder.heard(over);
        match told.recv_timeout(PATIENCE).unwrap() {
            Event::DirChanged(path) => assert_eq!(path, nested.child()),
            other => panic!("{other:?}"),
        }
        assert!(nested.is_open(), "{over:?}");
    }
    std::fs::write(nested.0.join("parent").join("child").join("seen.txt"), "").unwrap();
    assert!(matches!(told.recv_timeout(PATIENCE), Ok(Event::DirChanged(_))));
}

#[test]
fn a_folder_asked_for_again_stays_closed() {
    let nested = Nested::new("again");
    let (app, window, _told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    let folder = only(&app);
    folder.heard(Removal::Asked);
    folder.heard(Removal::Refused);
    folder.heard(Removal::Asked);
    std::thread::sleep(LEFT_ALONE + Duration::from_millis(500));
    assert!(!nested.is_open());
    // The same folders asked for meanwhile, as when the window comes to the front, don't open it either.
    watch_now(&app, &window, &[&nested.child()]);
    assert!(!nested.is_open());
}

/// A program that ejects a disk may lock it first, and gives the lock back while Windows still asks.
#[test]
fn a_folder_stays_closed_until_both_questions_are_over() {
    let nested = Nested::new("both");
    let (app, window, told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    let folder = only(&app);
    for removal in [Removal::LockAsked, Removal::Asked, Removal::LockOver] {
        folder.heard(removal);
    }
    std::thread::sleep(LEFT_ALONE + Duration::from_millis(500));
    assert!(!nested.is_open());
    folder.heard(Removal::Refused);
    assert!(matches!(told.recv_timeout(PATIENCE), Ok(Event::DirChanged(_))));
    assert!(nested.is_open());
}

/// Windows refuses to remove the drive, and nobody says that the lock is over.
#[test]
fn a_lock_that_nobody_ends_doesnt_last() {
    let nested = Nested::new("lock-lasts");
    let (app, window, told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    let folder = only(&app);
    for removal in [Removal::LockAsked, Removal::Asked, Removal::Refused] {
        folder.heard(removal);
    }
    std::thread::sleep(LEFT_ALONE + Duration::from_millis(500));
    assert!(!nested.is_open(), "the program may be at work yet");
    assert!(matches!(told.recv_timeout(PATIENCE), Ok(Event::DirChanged(_))));
    assert!(nested.is_open());
}

/// Any drive with a folder on screen is told of, and stays so when the drives are listed.
#[test]
fn the_drive_of_a_watched_folder_is_told_of() {
    let nested = Nested::new("told-of");
    let (app, window, _told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    let minded = || {
        let state = app.state::<FolderWatcher>();
        let watched = state.0.lock().unwrap();
        watched.drives.keys().cloned().collect::<Vec<_>>()
    };
    let root = root_of(&nested.child()).unwrap();
    assert_eq!(minded(), std::slice::from_ref(&root));
    let list = || {
        let listing = mind_drives(window.clone(), app.state::<FolderWatcher>(), Vec::new(), Vec::new());
        crate::host::async_runtime::block_on(listing).unwrap();
    };
    list();
    assert_eq!(minded(), [root]);
    watch_now(&app, &window, &[]);
    list();
    assert_eq!(minded(), Vec::<String>::new());
}

#[test]
fn a_drive_that_doesnt_say_what_it_is_is_still_told_of() {
    let root = root_of(&std::env::var("SystemRoot").unwrap()).unwrap();
    let (app, window, _told) = app();
    let mind = |roots: &[&String], silent: &[&String]| {
        let list = |roots: &[&String]| roots.iter().map(ToString::to_string).collect();
        let minding = mind_drives(window.clone(), app.state::<FolderWatcher>(), list(roots), list(silent));
        crate::host::async_runtime::block_on(minding).unwrap();
        let state = app.state::<FolderWatcher>();
        let watched = state.0.lock().unwrap();
        watched.drives.get(&root).map(|going| going.gone.clone())
    };
    assert!(mind(&[], &[&root]).is_none(), "one that doesn't answer isn't opened");
    let first = mind(&[&root], &[]).unwrap();
    assert!(mind(&[], &[&root]).is_some_and(|same| Arc::ptr_eq(&same, &first)));
    // After it went, one with the same letter is another.
    first.store(true, Ordering::SeqCst);
    assert!(mind(&[&root], &[]).is_some_and(|other| !Arc::ptr_eq(&other, &first)));
    assert!(mind(&[], &[]).is_none());
}

#[test]
fn a_root_is_that_of_a_letter() {
    for (path, root) in [
        (r"e:\a\b", Some(r"E:\")),
        ("E:", Some(r"E:\")),
        (r"\\server\share", None),
        ("é:", None),
        ("", None),
    ] {
        assert_eq!(root_of(path).as_deref(), root, "{path}");
    }
}

#[test]
fn a_folder_whose_drive_was_gone_is_watched_anew() {
    let nested = Nested::new("anew");
    let (app, window, _told) = app();
    watch_now(&app, &window, &[&nested.child()]);
    let before = only(&app);
    before.heard(Removal::Gone);
    assert!(!nested.is_open());
    watch_now(&app, &window, &[&nested.child()]);
    assert!(nested.is_open());
    assert!(!Arc::ptr_eq(&before, &only(&app)));
    watch_now(&app, &window, &[]);
    let until = Instant::now() + PATIENCE;
    while nested.is_open() {
        assert!(Instant::now() < until, "one no longer listed is closed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_drive_whose_folders_are_watched_can_be_ejected() {
    let Some(disk) = TestDisk::new() else { return };
    let folders = ["one", "two"].map(|name| disk.root().join(name).to_str().unwrap().to_string());
    for folder in &folders {
        std::fs::create_dir(folder).unwrap();
    }
    let (app, window, told) = app();
    watch_now(&app, &window, &[&folders[0], &folders[1]]);
    let root = disk.root().to_str().unwrap().to_string();
    let minding = mind_drives(window, app.state::<FolderWatcher>(), vec![root.clone()], Vec::new());
    crate::host::async_runtime::block_on(minding).unwrap();

    // Kept by something else, it stays, and is watched again.
    let open = std::fs::File::create(disk.root().join("open.txt")).unwrap();
    assert_eq!(disk.remove().unwrap_err().kind(), std::io::ErrorKind::ResourceBusy);
    for _ in &folders {
        assert!(matches!(told.recv_timeout(PATIENCE), Ok(Event::DirChanged(_))));
    }
    drop(open);
    while told.recv_timeout(Duration::from_millis(500)).is_ok() {}
    std::fs::write(Path::new(&folders[1]).join("new.txt"), "").unwrap();
    assert!(matches!(told.recv_timeout(PATIENCE), Ok(Event::DirChanged(path)) if path == folders[1]));

    disk.remove_once_free().unwrap();
    assert!(!disk.is_there());
    let gone = std::iter::from_fn(|| told.recv_timeout(PATIENCE).ok()).find_map(|event| match event {
        Event::DriveGone { root, ejected } => Some((root, ejected)),
        _ => None,
    });
    assert_eq!(gone, Some((root, true)));
}
