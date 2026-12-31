//! What the actions of Files do in the window: which job each gives Windows, and what is on the disk and can be taken back
//! after it. A fake does the jobs.

use super::commands::choose_in_palette;
use super::pairs::act;
use super::*;
use crate::file_actions::extract::Dropped;
use crate::file_actions::{Job, System, Uses, rows};
use fg_actions::{Failure, Plan, Setup};
use fg_views::sidebar::FilesSidebarEvent;
use fg_views::sources::Marked;
use glint_explorer::explorer::{ExtractTo, OPENED_UNASKED, UndoAction, UndoWhat};
use glint_model::entries::attr;
use glint_views::components::menus::Run;
use glint_views::components::sidebar::tag_search;
use glint_views::dialogs::held;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

/// Does nothing to the PC: it writes down what it is asked. What it says it made has to be on the fake disk already.
struct Fake {
    jobs: Mutex<Vec<Job>>,
    /// How the next job fails.
    fails: Mutex<Option<Failure>>,
    plan: Mutex<Plan>,
    /// The codes of the packages that are installed.
    installed: Mutex<Vec<String>>,
    /// How often a package was read.
    packages_read: Mutex<usize>,
    /// The next read of a package fails so.
    package_fails: Mutex<Option<io::Error>>,
}

impl System for Fake {
    fn run(&self, _: isize, job: Job) -> Result<Vec<PathBuf>, Failure> {
        self.jobs.lock().unwrap().push(job.clone());
        if let Some(failure) = self.fails.lock().unwrap().take() {
            return Err(failure);
        }
        Ok(match job {
            Job::Shortcuts { items, folder, .. } => items
                .iter()
                .map(|item| {
                    let name = item.file_name().unwrap().to_str().unwrap();
                    let folder = folder.as_deref().or_else(|| item.parent()).unwrap();
                    folder.join(format!("{name}.lnk"))
                })
                .collect(),
            _ => Vec::new(),
        })
    }

    fn plan(&self, _: &Path) -> io::Result<Plan> {
        Ok(self.plan.lock().unwrap().clone())
    }

    fn product_code(&self, path: &Path) -> io::Result<Option<String>> {
        *self.packages_read.lock().unwrap() += 1;
        if let Some(why) = self.package_fails.lock().unwrap().take() {
            return Err(why);
        }
        Ok(path.file_stem().and_then(|stem| Some(stem.to_str()?.to_owned())))
    }

    fn is_installed(&self, product: &str) -> bool {
        self.installed.lock().unwrap().iter().any(|code| code == product)
    }

    fn free_folder(&self, folder: &Path, name: &str) -> PathBuf {
        folder.join(name)
    }
}

struct Rig {
    visual: VisualTestContext,
    disk: FakeDisk,
    fake: Arc<Fake>,
}

impl Rig {
    /// `C:\x` with files of these names, and a folder `sub` with one more in it.
    fn new(cx: &mut TestAppContext, names: &[&str]) -> Self {
        let disk = FakeDisk::new();
        let files = names.iter().map(|name| file("C:\\x", name, 1, 0));
        disk.folder("C:\\x", files.chain([folder("C:\\x", "sub")]).collect());
        disk.set_known(vec![explorer::KnownFolder {
            id: explorer::KnownId::Desktop,
            name: "Desktop",
            path: "C:\\Desk".into(),
        }]);
        disk.folder("C:\\x\\sub", vec![file("C:\\x\\sub", "deep.txt", 1, 0)]);
        let fake = Arc::new(Fake {
            jobs: Mutex::default(),
            fails: Mutex::default(),
            plan: Mutex::default(),
            installed: Mutex::default(),
            packages_read: Mutex::default(),
            package_fails: Mutex::default(),
        });
        let mut visual = open(cx, &disk, "C:\\x");
        visual.update(|_, cx| cx.set_global(Uses(fake.clone())));
        Self { visual, disk, fake }
    }

    fn select(&mut self, names: &[&str]) {
        let paths: Vec<PathBuf> = names.iter().map(|name| Path::new("C:\\x").join(name)).collect();
        act(&mut self.visual, |e, cx| {
            let first = paths.first().map(PathBuf::as_path);
            e.set_selection(&paths, first, first, cx);
        });
    }

    /// Chooses the command called `words`, and lets it do its work.
    fn choose(&mut self, words: &str) {
        choose_in_palette(&mut self.visual, words);
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.visual.executor().advance_clock(Duration::from_millis(100));
            frame(&mut self.visual);
        }
    }

    fn jobs(&self) -> Vec<Job> {
        std::mem::take(&mut *self.fake.jobs.lock().unwrap())
    }

    fn selected(&mut self) -> Vec<String> {
        read(&mut self.visual, Explorer::selected_paths)
            .iter()
            .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
            .collect()
    }

    fn there(&self, path: &str) -> bool {
        self.disk.exists(path)
    }
}

#[gpui_kit::test]
fn a_package_can_be_repaired_and_uninstalled_once_it_is_installed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["tool.msi", "other.msi"]);
    let offered = |rig: &mut Rig| {
        let labels = rig.visual.update(|_, cx| rows::labels(cx));
        ["Install package", "Repair package", "Uninstall package"].map(|word| labels.iter().any(|label| label == word))
    };
    rig.select(&["tool.msi"]);
    assert_eq!(offered(&mut rig), [true, false, false]);
    // It is read once, and asked about each time.
    assert_eq!(*rig.fake.packages_read.lock().unwrap(), 1);
    rig.fake.installed.lock().unwrap().push("tool".into());
    assert_eq!(offered(&mut rig), [true, true, true]);
    rig.fake.installed.lock().unwrap().clear();
    assert_eq!(offered(&mut rig), [true, false, false]);
    assert_eq!(*rig.fake.packages_read.lock().unwrap(), 1);
    rig.fake.installed.lock().unwrap().push("tool".into());
    for (without, wanted) in [(true, false), (false, true)] {
        rig.visual.update(|_, cx| {
            choices::change(cx, |choices| {
                choices.menu_left_out = without.then(|| "packages".into()).into_iter().collect();
            });
        });
        assert_eq!(offered(&mut rig), [wanted; 3]);
    }
    rig.select(&["tool.msi", "other.msi"]);
    assert_eq!(offered(&mut rig), [false; 3], "one at a time");

    rig.select(&["other.msi"]);
    let package = |what| Job::Package(what, "C:\\x\\other.msi".into());
    for (words, what) in [
        ("Install package", Setup::Install),
        ("Repair package", Setup::Repair),
        ("Uninstall package", Setup::Uninstall),
    ] {
        rig.choose(words);
        assert_eq!(rig.jobs(), [package(what)], "{words}");
    }
}

#[gpui_kit::test]
fn a_package_that_couldnt_be_read_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["tool.msi"]);
    rig.fake.installed.lock().unwrap().push("tool".into());
    let has_repair = |rig: &mut Rig| {
        let labels = rig.visual.update(|_, cx| rows::labels(cx));
        labels.iter().any(|label| label == "Repair package")
    };
    *rig.fake.package_fails.lock().unwrap() = Some(io::ErrorKind::PermissionDenied.into());
    rig.select(&["tool.msi"]);
    assert!(!has_repair(&mut rig));
    assert!(has_repair(&mut rig), "nothing is known of it from the time before");
}

/// Reading it would download it.
#[gpui_kit::test]
fn a_package_kept_online_only_isnt_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["tool.msi"]);
    let entry = FileEntry {
        attrs: attr::RECALL_ON_DATA_ACCESS,
        ..file("C:\\x", "tool.msi", 9, 1)
    };
    rig.disk.folder("C:\\x", vec![entry]);
    act(&mut rig.visual, |e, cx| e.reload_folder("C:\\x", cx));
    rig.select(&["tool.msi"]);
    let labels = rig.visual.update(|_, cx| rows::labels(cx));
    assert!(labels.iter().any(|label| label == "Install package"), "{labels:?}");
    assert_eq!(*rig.fake.packages_read.lock().unwrap(), 0);
}

#[gpui_kit::test]
fn each_command_asks_windows_for_the_right_thing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let names = ["a.exe", "a.ttf", "b.ttf", "a.cer", "a.inf", "a.ps1", "a.jpg", "b.jpg"];
    let mut rig = Rig::new(cx, &names);
    let at = |name: &str| Path::new("C:\\x").join(name);
    let verb = |verb, names: &[&str]| Job::Verb {
        verb,
        paths: names.iter().map(|name| at(name)).collect(),
    };
    for (chosen, words, job) in [
        (vec!["a.exe"], "Run as another user", verb("runasuser", &["a.exe"])),
        (vec!["a.exe"], "Pin to Start", verb("pintostartscreen", &["a.exe"])),
        (
            vec!["a.ttf", "b.ttf"],
            "Install font",
            Job::Fonts(vec![at("a.ttf"), at("b.ttf")]),
        ),
        (
            vec!["a.cer"],
            "Install certificate",
            Job::Certificates(vec![at("a.cer")]),
        ),
        (vec!["a.inf"], "Install driver", Job::Driver(at("a.inf"))),
        (vec!["a.ps1"], "Run with PowerShell", Job::PowerShell(at("a.ps1"))),
        (
            vec!["a.jpg"],
            "Set as lock screen picture",
            Job::LockScreen(at("a.jpg")),
        ),
        (
            vec!["a.jpg", "b.jpg"],
            "Set as desktop slideshow",
            Job::Slideshow(vec![at("a.jpg"), at("b.jpg")]),
        ),
        (vec!["a.ps1"], "Edit in Notepad", Job::Notepad(vec![at("a.ps1")])),
        (
            vec!["a.ps1"],
            "Open in Terminal as administrator",
            Job::TerminalAsAdmin("C:\\x".into()),
        ),
    ] {
        rig.select(&chosen);
        rig.choose(words);
        assert_eq!(rig.jobs(), [job], "{words}");
    }
}

#[gpui_kit::test]
fn what_doesnt_fit_isnt_offered_and_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.select(&["a.txt"]);
    press(&mut rig.visual, "ctrl-shift-p");
    for words in ["Install font", "Run with PowerShell", "Flatten folder", "Play all"] {
        rig.visual
            .update(|window, cx| glint_views::components::palette::type_query(words, window, cx));
        frame(&mut rig.visual);
        assert!(!testing::has(&mut rig.visual, words), "{words}");
    }
    press(&mut rig.visual, "escape");
    rig.visual.update(|window, cx| {
        crate::file_actions::run(crate::file_actions::FileAction::InstallFont, window, cx);
    });
    rig.settle();
    assert_eq!(rig.jobs(), []);
}

#[gpui_kit::test]
fn shortcuts_stand_beside_their_items_and_go_with_one_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt", "b.txt", "a.txt.lnk", "b.txt.lnk"]);
    rig.select(&["a.txt", "b.txt"]);
    rig.choose("Create shortcut");
    assert_eq!(rig.selected(), ["a.txt.lnk", "b.txt.lnk"]);
    press(&mut rig.visual, "ctrl-z");
    assert!(!rig.there("C:\\x\\a.txt.lnk") && !rig.there("C:\\x\\b.txt.lnk"));
    assert!(rig.there("C:\\x\\a.txt"));
}

#[gpui_kit::test]
fn a_folder_that_takes_no_shortcut_offers_the_desktop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    let denied = || Failure::Windows(io::ErrorKind::PermissionDenied.into());
    rig.select(&["a.txt"]);
    *rig.fake.fails.lock().unwrap() = Some(denied());
    rig.choose("Create shortcut");
    let desktop = read(&mut rig.visual, |e| {
        let desktop = e
            .known_folders()
            .iter()
            .find(|known| known.id == explorer::KnownId::Desktop);
        desktop.map(|known| known.path.clone())
    });
    let desktop = desktop.expect("the fake PC has a desktop");
    rig.jobs();
    testing::click(&mut rig.visual, "confirm-ok");
    rig.settle();
    assert!(matches!(&rig.jobs()[..], [Job::Shortcuts { folder: Some(folder), .. }] if *folder == desktop));
}

#[gpui_kit::test]
fn a_folder_with_the_selection_is_one_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt", "b.txt", "c.txt"]);
    rig.select(&["a.txt", "b.txt"]);
    rig.choose("Create folder with selection");
    assert!(rig.there("C:\\x\\New folder\\a.txt") && rig.there("C:\\x\\New folder\\b.txt"));
    assert!(!rig.there("C:\\x\\a.txt") && rig.there("C:\\x\\c.txt"));
    assert_eq!(rig.selected(), ["New folder"]);
    let renaming = read(&mut rig.visual, |e| e.active_tab().and_then(|tab| tab.renaming.clone()));
    assert!(renaming.is_some(), "its name can be typed at once");
    press(&mut rig.visual, "escape");
    press(&mut rig.visual, "ctrl-z");
    rig.settle();
    assert!(rig.there("C:\\x\\a.txt") && rig.there("C:\\x\\b.txt"));
    assert!(!rig.there("C:\\x\\New folder"));
    press(&mut rig.visual, "ctrl-y");
    rig.settle();
    assert!(rig.there("C:\\x\\New folder\\a.txt") && !rig.there("C:\\x\\a.txt"));
}

#[gpui_kit::test]
fn flattening_asks_first_and_is_one_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    // The root is the folder above, as its subfolder is the one that is emptied.
    rig.disk.folder("C:\\", vec![folder("C:\\", "x")]);
    act(&mut rig.visual, |e, cx| {
        e.navigate(Location::parse("C:\\"), NavOptions::default(), cx);
    });
    rig.settle();
    act(&mut rig.visual, |e, cx| e.select_only(Some("C:\\x".as_ref()), cx));
    *rig.fake.plan.lock().unwrap() = Plan {
        moves: vec!["C:\\x\\sub\\deep.txt".into()],
        left: vec!["C:\\x\\sub\\a.txt".into()],
        closed: Vec::new(),
        folders: vec!["C:\\x\\sub".into()],
    };
    // What was done before stays a step of its own.
    let earlier = UndoWhat::Link("earlier".into());
    act(&mut rig.visual, |e, cx| {
        e.remember_undo(earlier.clone(), UndoAction::RemoveLinks(Vec::new()), cx);
    });
    rig.choose("Flatten folder");
    assert!(
        rig.there("C:\\x\\sub\\deep.txt"),
        "nothing happens before someone agrees"
    );
    testing::click(&mut rig.visual, "confirm-ok");
    rig.settle();
    assert!(rig.there("C:\\x\\deep.txt") && !rig.there("C:\\x\\sub"));
    act(&mut rig.visual, |e, cx| e.undo(None, cx).detach());
    rig.settle();
    assert!(rig.there("C:\\x\\sub\\deep.txt") && !rig.there("C:\\x\\deep.txt"));
    let left = read(&mut rig.visual, |e| e.next_undo().map(|(_, what)| what.clone()));
    assert_eq!(left, Some(earlier));
}

#[gpui_kit::test]
fn what_couldnt_move_is_said_and_no_empty_folder_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.select(&["a.txt"]);
    // Another program was quicker, and the list doesn't know yet.
    rig.disk.folder("C:\\x", Vec::new());
    let before = testing::notices(&mut rig.visual);
    rig.visual.update(|window, cx| {
        crate::file_actions::run(crate::file_actions::FileAction::FolderWithSelection, window, cx);
    });
    rig.settle();
    assert_eq!(testing::notices(&mut rig.visual), before + 1);
    assert!(!rig.there("C:\\x\\New folder"));
}

#[gpui_kit::test]
fn a_failure_is_said_and_a_no_is_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.inf"]);
    rig.select(&["a.inf"]);
    let before = testing::notices(&mut rig.visual);
    *rig.fake.fails.lock().unwrap() = Some(Failure::Declined);
    rig.choose("Install driver");
    assert_eq!(testing::notices(&mut rig.visual), before);
    *rig.fake.fails.lock().unwrap() = Some(Failure::Windows(io::ErrorKind::NotFound.into()));
    rig.choose("Install driver");
    assert_eq!(testing::notices(&mut rig.visual), before + 1);
}

#[gpui_kit::test]
fn play_all_opens_the_selection_as_enter_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let names: Vec<String> = (0..12).map(|n| format!("{n:02}.mp3")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut rig = Rig::new(cx, &names);
    rig.select(&names);
    rig.choose("Play all");
    assert!(asked(&mut rig.visual), "it asks before that many");
}

fn type_in(rig: &mut Rig, words: &str) {
    for letter in words.chars() {
        rig.visual
            .update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
    }
    rig.settle();
}

/// Its key, Ctrl+Shift+I, opens GPUI's inspector in a build for tests.
#[gpui_kit::test]
fn the_dialog_for_new_items_makes_what_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.choose("New item");
    assert!(testing::has_id(&mut rig.visual, "fg-new-item"));
    // The first is a folder.
    press(&mut rig.visual, "enter");
    rig.settle();
    assert!(!testing::has_id(&mut rig.visual, "fg-new-item"));
    assert!(rig.there("C:\\x\\New folder"));
    press(&mut rig.visual, "escape");
    // The arrows go through the list while the words stay in the box.
    rig.choose("New item");
    press(&mut rig.visual, "down");
    press(&mut rig.visual, "enter");
    rig.settle();
    assert!(rig.there("C:\\x\\New Text Document.txt"));
}

#[gpui_kit::test]
fn a_copy_is_made_beside_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt", "b.txt"]);
    rig.select(&["a.txt", "sub"]);
    press(&mut rig.visual, "ctrl-alt-d");
    rig.settle();
    let copies = [
        "C:\\x\\a - Copy.txt",
        "C:\\x\\sub - Copy",
        "C:\\x\\sub - Copy\\deep.txt",
    ];
    assert!(copies.iter().all(|copy| rig.there(copy)));
    assert!(rig.there("C:\\x\\a.txt") && rig.there("C:\\x\\sub\\deep.txt"));
    let mut selected = rig.selected();
    selected.sort();
    assert_eq!(selected, ["a - Copy.txt", "sub - Copy"], "the copies are selected");
    act(&mut rig.visual, |e, cx| e.undo(None, cx).detach());
    rig.settle();
    assert!(!copies.iter().any(|copy| rig.there(copy)), "one step takes back both");
    // In a tree each has its copy beside itself.
    act(&mut rig.visual, |e, cx| {
        let paths = ["C:\\x\\b.txt", "C:\\x\\sub\\deep.txt"].map(PathBuf::from);
        e.set_selection(&paths, None, None, cx);
    });
    rig.choose("Duplicate");
    assert!(rig.there("C:\\x\\b - Copy.txt"));
}

#[gpui_kit::test]
fn folders_are_made_from_a_list_and_taken_back_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.choose("New folders from a list");
    assert!(testing::has_id(&mut rig.visual, "fg-new-folders"));
    let can = |rig: &mut Rig| {
        !testing::by_id(&mut rig.visual, "fg-new-folders-make")
            .disabled()
            .unwrap_or(false)
    };
    assert!(!can(&mut rig), "nothing is typed yet");
    type_in(&mut rig, "..\\y");
    assert!(!can(&mut rig), "that is another folder");
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "2026\\January");
    // A new line, and not the button.
    press(&mut rig.visual, "enter");
    type_in(&mut rig, "sub");
    assert!(can(&mut rig));
    let before = testing::notices(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-new-folders-make");
    rig.settle();
    assert!(rig.there("C:\\x\\2026\\January"));
    assert_eq!(rig.selected(), ["2026", "sub"]);
    assert_eq!(
        testing::notices(&mut rig.visual),
        before + 1,
        "one was there, which is said"
    );
    act(&mut rig.visual, |e, cx| e.undo(None, cx).detach());
    rig.settle();
    assert!(!rig.there("C:\\x\\2026") && rig.there("C:\\x\\sub\\deep.txt"));
}

#[gpui_kit::test]
fn a_folder_that_cannot_be_made_takes_the_others_back_and_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.choose("New folders from a list");
    type_in(&mut rig, "first");
    press(&mut rig.visual, "enter");
    // There is a file of that name.
    type_in(&mut rig, "a.txt");
    let before = testing::notices(&mut rig.visual);
    testing::click(&mut rig.visual, "fg-new-folders-make");
    rig.settle();
    assert!(!rig.there("C:\\x\\first") && rig.there("C:\\x\\a.txt"));
    assert_eq!(testing::notices(&mut rig.visual), before + 1);
    act(&mut rig.visual, |e, _| assert!(e.next_undo().is_none()));
}

#[gpui_kit::test]
fn a_new_shortcut_leads_where_it_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.choose("New item");
    type_in(&mut rig, "shortc");
    press(&mut rig.visual, "enter");
    rig.settle();
    assert!(testing::has_id(&mut rig.visual, "fg-new-shortcut"));
    let can = |rig: &mut Rig| {
        !testing::by_id(&mut rig.visual, "fg-shortcut-make")
            .disabled()
            .unwrap_or(false)
    };
    assert!(!can(&mut rig), "nothing is typed yet");
    type_in(&mut rig, "no such place");
    rig.settle();
    assert!(testing::has_id(&mut rig.visual, "fg-shortcut-says") && !can(&mut rig));
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "https://example.org/a");
    rig.settle();
    assert!(!testing::has_id(&mut rig.visual, "fg-shortcut-says") && can(&mut rig));
    press(&mut rig.visual, "enter");
    rig.settle();
    let wanted = Job::Shortcut {
        target: fg_actions::Target::Web("https://example.org/a".into()),
        folder: "C:\\x".into(),
        name: "example.org".into(),
    };
    assert_eq!(rig.jobs(), [wanted]);
}

#[gpui_kit::test]
fn a_stream_gets_a_name_it_can_have(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    rig.select(&["a.txt"]);
    rig.choose("Create alternate data stream");
    type_in(&mut rig, "a:b");
    press(&mut rig.visual, "enter");
    assert!(testing::has_id(&mut rig.visual, "fg-new-stream"), "that is no name");
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "note");
    press(&mut rig.visual, "enter");
    rig.settle();
    let wanted = Job::Stream {
        files: vec!["C:\\x\\a.txt".into()],
        name: "note".into(),
    };
    assert_eq!(rig.jobs(), [wanted]);
}

#[gpui_kit::test]
fn the_menu_has_a_row_for_each_until_it_is_switched_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.ttf", "a.jpg", "b.jpg", "a.mp3"]);
    let labels = |rig: &mut Rig| rig.visual.update(|_, cx| rows::labels(cx));
    let usual = ["Duplicate", "Create folder with selection", "Create shortcut"];
    rig.select(&["a.ttf"]);
    let who = "Who has it open?";
    assert_eq!(labels(&mut rig), ["Install font", usual[0], usual[1], usual[2], who]);
    rig.select(&["a.jpg", "b.jpg"]);
    assert_eq!(
        labels(&mut rig),
        ["Convert…", "Set as desktop slideshow", usual[0], usual[1], usual[2]]
    );
    rig.select(&["a.mp3"]);
    assert_eq!(
        labels(&mut rig),
        ["Convert…", usual[0], usual[1], usual[2], who],
        "one song has Open"
    );
    rig.select(&["sub"]);
    assert_eq!(
        labels(&mut rig),
        [
            usual[0],
            usual[1],
            usual[2],
            "Protect with a password…",
            "Rules…",
            "Pin to Start",
            who
        ]
    );
    for (key, row) in [
        ("create-shortcut", "Create shortcut"),
        ("duplicate", "Duplicate"),
        ("folder-with-selection", "Create folder with selection"),
        ("pin-to-start", "Pin to Start"),
        ("protect", "Protect with a password…"),
        ("rules", "Rules…"),
    ] {
        rig.visual.update(|_, cx| {
            choices::change(cx, |choices| {
                choices.menu_left_out.insert(key.into());
            });
        });
        assert!(!labels(&mut rig).iter().any(|label| label == row), "{row}");
    }
    rig.visual
        .update(|_, cx| choices::change(cx, |choices| choices.menu_left_out.clear()));
    let all = labels(&mut rig);
    assert!(
        all.contains(&"Flatten folder…".into()),
        "it is there once someone wants it: {all:?}"
    );
}

/// Has the sidebar ask for everything with a tag, which is `entries`.
fn open_all(rig: &mut Rig, entries: Vec<FileEntry>, complete: bool) {
    MARKED.set(Marked { entries, complete });
    let files = WINDOW.with_borrow(|files| files.as_ref().and_then(WeakEntity::upgrade));
    let event = FilesSidebarEvent::OpenAll(tag_search("Red"));
    rig.visual.update(|window, cx| {
        files
            .unwrap()
            .update(cx, |files, cx| files.on_sidebar(&event, window, cx));
    });
    rig.settle();
    MARKED.take();
}

#[gpui_kit::test]
fn all_the_files_of_a_tag_open_and_many_are_asked_about(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt", "b.txt"]);
    let some = |names: &[&str]| names.iter().map(|name| file("C:\\x", name, 1, 1)).collect::<Vec<_>>();
    // No app opens these here, which is said of each that is tried.
    let mut found = some(&["a.txt", "b.txt"]);
    found.push(folder("C:\\", "y"));
    let before = testing::notices(&mut rig.visual);
    open_all(&mut rig, found, true);
    assert_eq!(testing::notices(&mut rig.visual), before + 2);
    let shown = read(&mut rig.visual, |e| e.current_location().text().into_owned());
    assert_eq!(shown, "C:\\x", "folders stay closed beside files");
    open_all(&mut rig, Vec::new(), true);
    assert_eq!(
        testing::notices(&mut rig.visual),
        before + 3,
        "it says that nothing has it"
    );
    let many: Vec<String> = (0..=OPENED_UNASKED).map(|n| format!("{n}.txt")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    open_all(&mut rig, some(&many), true);
    assert!(asked(&mut rig.visual));
    assert_eq!(testing::notices(&mut rig.visual), before + 3);
}

#[gpui_kit::test]
fn extracting_files_asks_where_to_and_opens_the_folder_when_ticked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.tar.gz", "b.txt"]);
    rig.disk
        .archive_contents("C:\\x\\a.tar.gz", &[("one.txt", 1), ("two.txt", 1)]);
    rig.select(&["b.txt"]);
    press(&mut rig.visual, "ctrl-e");
    assert!(!testing::has_id(&mut rig.visual, "fg-extract"), "that is no archive");
    rig.select(&["a.tar.gz"]);
    press(&mut rig.visual, "ctrl-e");

    testing::click(&mut rig.visual, "fg-extract-open");
    press(&mut rig.visual, "enter");
    rig.settle();
    let to = ExtractTo::Into("C:\\x\\a".into());
    assert_eq!(rig.disk.extracted_to(), [(PathBuf::from("C:\\x\\a.tar.gz"), to)]);
    assert!(rig.there("C:\\x\\a\\one.txt"));
    let shown = read(&mut rig.visual, |e| e.current_location().text().into_owned());
    assert_eq!(shown, "C:\\x\\a");
}

#[gpui_kit::test]
fn a_folder_that_isnt_whole_is_not_extracted_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.zip"]);
    rig.select(&["a.zip"]);
    press(&mut rig.visual, "ctrl-e");
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "somewhere");
    press(&mut rig.visual, "enter");
    rig.settle();
    assert_eq!(rig.disk.extracted_to(), []);
    assert!(testing::has_id(&mut rig.visual, "fg-extract"), "the dialog stays");
}

#[gpui_kit::test]
fn each_way_to_extract_goes_where_it_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.zip", "b.zip"]);
    let to = |name: &str, to: ExtractTo| (Path::new("C:\\x").join(name), to);
    rig.select(&["a.zip", "b.zip"]);
    press(&mut rig.visual, "ctrl-shift-e");
    rig.settle();
    let smart = || ExtractTo::Smart("C:\\x".into());
    assert_eq!(rig.disk.extracted_to(), [to("a.zip", smart()), to("b.zip", smart())]);
    rig.select(&["a.zip"]);
    rig.choose("Extract here");
    let here = to("a.zip", ExtractTo::Into("C:\\x".into()));
    assert_eq!(rig.disk.extracted_to().last(), Some(&here));
    rig.select(&["a.zip"]);
    rig.choose("Extract to a folder of its own");
    assert_eq!(rig.disk.extractions().len(), 1);
}

#[gpui_kit::test]
fn dropped_archives_are_extracted_where_they_were_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.zip", "b.zip"]);
    let archives = ["C:\\x\\a.zip", "C:\\x\\b.zip"].map(PathBuf::from);
    for (own, to) in [
        (false, ExtractTo::Into("C:\\x\\sub".into())),
        (true, ExtractTo::Own("C:\\x\\sub".into())),
    ] {
        let dropped = Dropped {
            archives: archives.to_vec(),
            folder: "C:\\x\\sub".into(),
            own,
        };
        rig.visual
            .update(|window, cx| rows::chose(&Run::pick(dropped), window, cx));
        rig.settle();
        let wanted = archives.clone().map(|archive| (archive, to.clone()));
        let done = rig.disk.extracted_to();
        assert_eq!(done[done.len() - 2..], wanted);
    }
}

#[gpui_kit::test]
fn who_has_an_item_open_is_a_command(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.txt"]);
    let programs = held::Programs {
        holders: Rc::new(|_| Box::pin(async { Ok(Vec::new()) })),
        open: Rc::new(|_| None),
    };
    rig.visual.update(|_, cx| cx.set_global(programs));
    rig.select(&["a.txt"]);
    rig.choose("Who has it open?");
    rig.settle();
    let said = testing::by_id(&mut rig.visual, "held-says").label().map(str::to_owned);
    assert!(said.is_some_and(|said| said.starts_with("Windows names no program")));
}

/// Every password is right.
struct AnyPassword;

impl glint_views::dialogs::password::Backend for AnyPassword {
    fn unlock(&self, _: String, _: glint_win::security::secret::Secret) -> glint_views::dialogs::password::Fut<()> {
        Box::pin(std::future::ready(Ok(())))
    }
}

#[gpui_kit::test]
fn a_password_is_asked_for_first_and_doesnt_hold_up_the_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, &["a.zip", "b.zip"]);
    rig.visual
        .update(|_, cx| glint_views::dialogs::password::init_with(cx, Arc::new(AnyPassword)));
    rig.disk.lock_archive("C:\\x\\a.zip", Some("C:\\x\\a.zip\\secret.txt"));
    rig.select(&["a.zip", "b.zip"]);
    press(&mut rig.visual, "ctrl-shift-e");
    rig.settle();
    let archives = |rig: &Rig| -> Vec<PathBuf> { rig.disk.extracted_to().into_iter().map(|(path, _)| path).collect() };
    assert_eq!(archives(&rig), [Path::new("C:\\x\\b.zip")]);
    assert!(testing::has_id(&mut rig.visual, "password-dialog"));
    type_in(&mut rig, "x");
    rig.disk.lock_archive("C:\\x\\a.zip", None);
    press(&mut rig.visual, "enter");
    rig.settle();
    assert_eq!(archives(&rig), [Path::new("C:\\x\\b.zip"), Path::new("C:\\x\\a.zip")]);
    assert!(!testing::has_id(&mut rig.visual, "password-dialog"));
}
