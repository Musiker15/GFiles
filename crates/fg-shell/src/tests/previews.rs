//! The windows for single previews: when one opens, and that it stays with its file.

use super::pairs::act;
use super::*;
use crate::previews;
use glint_explorer::core_bridge::entry_at;
use glint_model::entries::FileEntry;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const IN_QUICK_LOOK: &str = "quick-look-apart";
const COMMENT: &str = "preview-window-marks-add-comment";

/// A window at a folder of the real disk, which the made up one lists too.
struct Rig {
    root: PathBuf,
    visual: VisualTestContext,
}

impl Drop for Rig {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

impl Rig {
    fn new(cx: &mut TestAppContext, name: &str) -> Self {
        cx.executor().allow_parking();
        // Followed, a file has its long path, which that of the user's folder may not be.
        let long = fs::canonicalize(std::env::temp_dir()).unwrap();
        let temp = PathBuf::from(long.to_str().unwrap().trim_start_matches(r"\\?\"));
        let root = temp.join(format!("fg-shell-previews-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(root.join("deeper")).unwrap();
        for name in ["one.txt", "two.txt"] {
            fs::write(root.join(name), name).unwrap();
        }
        let at = root.to_str().unwrap().to_owned();
        let disk = FakeDisk::new();
        let entries = ["deeper", "one.txt", "two.txt"].map(|name| entry_at(&root.join(name)).unwrap());
        disk.folder(&at, entries.to_vec());
        let visual = open(cx, &disk, &at);
        Self { root, visual }
    }

    fn select(&mut self, name: &str) {
        let path = self.root.join(name);
        act(&mut self.visual, |e, cx| e.select_only(Some(&path), cx));
        self.visual.run_until_parked();
        frame(&mut self.visual);
    }

    /// Opens the window for the file called `name`, as the button and the row do.
    fn open(&mut self, name: &str) {
        let entry: FileEntry = entry_at(&self.root.join(name)).unwrap();
        self.visual.update(|window, cx| previews::open(&entry, window, cx));
        frame(&mut self.visual);
    }

    fn shown(&mut self) -> Vec<PathBuf> {
        self.visual.update(|_, cx| previews::shown(cx))
    }

    /// The window for the file called `name`.
    fn window(&mut self, name: &str) -> VisualTestContext {
        let path = self.root.join(name);
        let window = self.visual.update(|_, cx| previews::window_of(&path, cx));
        let mut window = VisualTestContext::from_window(window.expect("it has one"), &self.visual);
        frame(&mut window);
        window
    }

    /// The disk is looked at twice more.
    fn later(&mut self) {
        for _ in 0..2 {
            self.visual.executor().advance_clock(Duration::from_secs(1));
            self.visual.run_until_parked();
        }
    }
}

fn title(window: &mut VisualTestContext) -> String {
    let label = testing::by_id(window, "fg-preview-title").label().map(str::to_owned);
    label.expect("it has a name")
}

#[gpui_kit::test]
fn quick_look_hands_its_file_to_a_window_that_stays_with_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "stays");
    rig.select("one.txt");
    press(&mut rig.visual, "space");
    assert!(testing::has_id(&mut rig.visual, "quick-look"));
    rig.visual.update(|window, cx| window.click(IN_QUICK_LOOK, cx));
    frame(&mut rig.visual);
    assert!(!testing::has_id(&mut rig.visual, "quick-look"), "the window has it now");
    let one = rig.root.join("one.txt");
    assert_eq!(rig.shown(), std::slice::from_ref(&one));
    rig.select("two.txt");
    assert_eq!(title(&mut rig.window("one.txt")), "one.txt");
    // Another one, and the first again, which has a window.
    rig.open("two.txt");
    rig.open("one.txt");
    rig.open("ONE.TXT");
    assert_eq!(rig.shown(), [one, rig.root.join("two.txt")]);
    // The frame after the key would be one of a window that is gone.
    rig.window("one.txt").update(|window, cx| window.press("escape", cx));
    rig.visual.run_until_parked();
    assert_eq!(rig.shown(), [rig.root.join("two.txt")]);
    rig.visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0, "they go with the main window");
}

#[gpui_kit::test]
fn a_folder_is_offered_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "folder");
    rig.select("deeper");
    press(&mut rig.visual, "space");
    assert!(testing::has_id(&mut rig.visual, "quick-look"));
    assert!(!testing::has_id(&mut rig.visual, IN_QUICK_LOOK));
}

#[gpui_kit::test]
fn the_window_goes_along_with_its_file_and_says_when_it_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "along");
    rig.open("one.txt");
    // It is known at once, and followed if it goes right away.
    let there = rig.root.join("deeper").join("three.txt");
    fs::rename(rig.root.join("one.txt"), &there).unwrap();
    rig.later();
    assert_eq!(rig.shown(), std::slice::from_ref(&there));
    let mut window = rig.window(r"deeper\three.txt");
    testing::settle(&mut window, "it has the new name", |window| {
        frame(window);
        title(window) == "three.txt"
    });
    assert!(!testing::has_id(&mut window, "fg-preview-gone"));
    fs::remove_file(&there).unwrap();
    rig.later();
    frame(&mut window);
    assert!(testing::has_id(&mut window, "fg-preview-gone"));
    assert_eq!(title(&mut window), "three.txt", "it shows how it was");
    fs::write(&there, "back").unwrap();
    rig.later();
    frame(&mut window);
    assert!(!testing::has_id(&mut window, "fg-preview-gone"));
}

/// What is in a folder with a password isn't seen any more once that is locked.
#[gpui_kit::test]
fn locking_the_folder_of_the_file_closes_its_window(cx: &mut TestAppContext) {
    use fg_views::locked::{Open, show};
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "locked");
    let place = Location::from_path(rig.root.join("deeper"));
    fs::write(rig.root.join("deeper").join("secret.txt"), "secret").unwrap();
    let open = Open {
        folder: rig.root.join("Safe"),
        name: "Safe".into(),
        place,
    };
    rig.visual.update(|_, cx| show(vec![open], cx));
    rig.open("one.txt");
    rig.open(r"deeper\secret.txt");
    assert_eq!(rig.shown().len(), 2);
    rig.visual.update(|_, cx| show(Vec::new(), cx));
    rig.visual.run_until_parked();
    assert_eq!(rig.shown(), [rig.root.join("one.txt")]);
}

/// The block that saves it lets go only once its window is gone, or its file has another name.
#[gpui_kit::test]
fn a_comment_typed_is_saved_as_the_window_closes(cx: &mut TestAppContext) {
    enum Ends {
        Renamed,
        Closed,
        WithTheMainWindow,
    }
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "comment");
    fs::write(rig.root.join("three.txt"), "three").unwrap();
    let ways = [
        ("three.txt", Ends::Renamed),
        ("one.txt", Ends::Closed),
        ("two.txt", Ends::WithTheMainWindow),
    ];
    for (name, ends) in ways {
        rig.open(name);
        let mut window = rig.window(name);
        testing::settle(&mut window, "its marks are known", |window| {
            frame(window);
            testing::has_id(window, COMMENT)
        });
        testing::click(&mut window, COMMENT);
        frame(&mut window);
        window.simulate_input("typed");
        let mut there = rig.root.join(name);
        match ends {
            Ends::Renamed => {
                let new = rig.root.join("four.txt");
                fs::rename(&there, &new).unwrap();
                there = new;
                rig.later();
            }
            Ends::Closed => window.update(|window, cx| window.press("ctrl-w", cx)),
            Ends::WithTheMainWindow => rig.visual.update(|window, _| window.remove_window()),
        }
        let kept = format!("{}:glint.comment", there.display());
        testing::settle(&mut window, "the comment is saved", |_| {
            fs::read_to_string(&kept).is_ok_and(|kept| kept.contains("typed"))
        });
    }
}

#[gpui_kit::test]
fn there_are_twelve_at_most(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, "most");
    for at in 0..13 {
        let name = format!("{at}.txt");
        fs::write(rig.root.join(&name), "x").unwrap();
        rig.open(&name);
    }
    assert_eq!(rig.shown().len(), 12);
    assert_eq!(testing::notices(&mut rig.visual), 1);
}
