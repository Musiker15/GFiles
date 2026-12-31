//! What a drive's menu and the palette do with a drive: format it and clean it up.

use super::menu::{choose, opened};
use super::pairs::act;
use super::*;
use crate::drives::Unlocks;
use fg_views::connections::{self, Shown, State};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::{ListKind, Wider};
use glint_explorer::persistence;
use glint_views::components::palette;
use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::sync::Mutex;

const FORMAT: &str = "Format the drive…";
const CLEAN: &str = "Clean up the drive";

/// The drive Windows is on: "C:\\".
fn windows_drive() -> String {
    format!("{}\\", std::env::var("SystemDrive").expect("Windows says so"))
}

/// Windows' own drive, a drive for data, one of another computer and a Linux.
fn drives() -> FakeDisk {
    let disk = disk();
    let drive = |path: &str, kind| Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: String::new(),
        total: 100,
        free: 40,
        usb: false,
        locked: false,
    };
    let own = windows_drive();
    disk.folder(&own, Vec::new());
    disk.folder("Q:\\", vec![folder("Q:\\", "music")]);
    disk.folder("Q:\\music", vec![file("Q:\\music", "song.mp3", 1, 0)]);
    disk.folder("R:\\", Vec::new());
    disk.set_drives(vec![
        drive(&own, DriveKind::Fixed),
        drive("Q:\\", DriveKind::Fixed),
        drive("R:\\", DriveKind::Network),
        drive("\\\\wsl.localhost\\Ubuntu", DriveKind::Wsl),
    ]);
    disk
}

fn open_at(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> VisualTestContext {
    let mut visual = open(cx, disk, path);
    act(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    visual
}

/// Opens the menu of the place at `path`, as the sidebar and the home page do.
fn place_menu(visual: &mut VisualTestContext, path: &str) {
    let files = WINDOW.with_borrow(|files| files.as_ref().and_then(WeakEntity::upgrade));
    let files = files.expect("the window is open");
    visual.update(|window, cx| {
        files.update(cx, |files, cx| {
            files.place_menu(&Location::parse(path), point(px(300.), px(200.)), window, cx);
        });
    });
    opened(visual);
}

/// Whether the menu of the place at `path` has a row to format it, and one to clean it up.
fn offered(visual: &mut VisualTestContext, path: &str) -> [bool; 2] {
    place_menu(visual, path);
    assert!(testing::has(visual, "Open in new tab"), "{path} has a menu");
    let rows = [FORMAT, CLEAN].map(|row| testing::has(visual, row));
    press(visual, "escape");
    rows
}

#[gpui_kit::test]
fn a_data_drive_can_be_formatted_and_windows_own_cant(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = windows_drive();
    let mut visual = open_at(cx, &drives(), "C:\\x");
    assert_eq!(offered(&mut visual, "Q:\\"), [true, true]);
    assert_eq!(offered(&mut visual, &own), [false, true]);
    assert_eq!(offered(&mut visual, "Q:\\music"), [false, false], "a folder on it");
}

/// Someone who has lost the password can only format it.
#[gpui_kit::test]
fn a_locked_drive_can_be_formatted_and_not_cleaned_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_disk, mut visual, _close) = locked(cx);
    assert_eq!(offered(&mut visual, "Q:\\"), [true, false]);
}

#[gpui_kit::test]
fn a_network_drive_has_neither(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_at(cx, &drives(), "C:\\x");
    assert_eq!(offered(&mut visual, "R:\\"), [false, false]);
    assert_eq!(offered(&mut visual, "\\\\wsl.localhost\\Ubuntu"), [false, false]);
}

#[gpui_kit::test]
fn the_palette_offers_them_for_the_drive_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let own = windows_drive();
    let mut visual = open_at(cx, &drives(), "C:\\x");
    for (place, wanted) in [
        ("Q:\\music", [true, true]),
        (own.as_str(), [false, true]),
        ("R:\\", [false, false]),
    ] {
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse(place), NavOptions::default(), cx);
        });
        frame(&mut visual);
        let offered = [FORMAT, CLEAN].map(|command| {
            press(&mut visual, "ctrl-shift-p");
            visual.update(|window, cx| palette::type_query(command, window, cx));
            frame(&mut visual);
            let there = testing::has(&mut visual, command);
            press(&mut visual, "escape");
            press(&mut visual, "escape");
            there
        });
        assert_eq!(offered, wanted, "{place}");
    }
}

/// Windows' window empties the drive while a tab shows a folder of it.
#[gpui_kit::test]
fn a_formatted_drive_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = drives();
    let mut visual = open_at(cx, &disk, "Q:\\music");
    disk.folder("Q:\\", Vec::new());
    disk.remove("Q:\\music");
    place_menu(&mut visual, "Q:\\");
    choose(&mut visual, FORMAT);
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "Q:\\");
}

/// What the window says when it closes: that the drive stays locked, unless there is something here.
static ANSWER: Mutex<Option<io::Result<bool>>> = Mutex::new(None);

fn answer(with: Option<io::Result<bool>>) {
    *ANSWER.lock().unwrap() = with;
}

thread_local! {
    /// How often Windows was asked to unlock which drive, and what its window waits for.
    static ASKED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    static CLOSES: RefCell<Option<async_channel::Receiver<()>>> = const { RefCell::new(None) };
}

/// The disks with Q: locked, and a window of Windows' that stays open until the sender goes.
fn locked(cx: &mut TestAppContext) -> (FakeDisk, VisualTestContext, async_channel::Sender<()>) {
    let disk = drives();
    lock(&disk);
    let visual = open_at(cx, &disk, "C:\\x");
    let (close, closes) = async_channel::bounded(1);
    ASKED.with_borrow_mut(Vec::clear);
    answer(None);
    CLOSES.set(Some(closes));
    visual.cx.update(|cx| {
        cx.set_global(Unlocks(|root, cx| {
            ASKED.with_borrow_mut(|asked| asked.push(root));
            let closes = CLOSES.with_borrow(Clone::clone).expect("it was opened");
            cx.background_spawn(async move {
                closes.recv().await.ok();
                ANSWER.lock().unwrap().take().unwrap_or(Ok(false))
            })
        }));
    });
    (disk, visual, close)
}

/// The drives, with Q: locked or not.
fn with_q(locked: bool) -> Vec<Drive> {
    let drive = |path: &str, locked| Drive {
        path: path.into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: String::new(),
        total: if locked { 0 } else { 100 },
        free: if locked { 0 } else { 40 },
        usb: false,
        locked,
    };
    vec![drive("C:\\", false), drive("Q:\\", locked)]
}

fn lock(disk: &FakeDisk) {
    disk.set_drives(with_q(true));
    disk.fail_listing("Q:\\", ListKind::DriveLocked, "It is locked.");
    disk.fail_listing("Q:\\music", ListKind::DriveLocked, "It is locked.");
}

/// Windows gets the right password.
fn unlock(disk: &FakeDisk) {
    disk.set_drives(with_q(false));
    disk.folder("Q:\\", vec![folder("Q:\\", "music")]);
    disk.folder("Q:\\music", vec![file("Q:\\music", "song.mp3", 1, 0)]);
    answer(Some(Ok(true)));
}

/// Windows' window closes.
fn closed(visual: &mut VisualTestContext, close: async_channel::Sender<()>) {
    drop(close);
    visual.run_until_parked();
    frame(visual);
}

fn asked() -> Vec<PathBuf> {
    ASKED.with_borrow(Clone::clone)
}

#[gpui_kit::test]
fn a_locked_drive_opens_once_windows_has_its_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    let go = |visual: &mut VisualTestContext| {
        act(visual, |e, cx| {
            e.navigate(Location::parse("Q:\\music"), NavOptions::default(), cx);
        });
        frame(visual);
    };
    go(&mut visual);
    assert_eq!(asked(), [PathBuf::from("Q:\\")]);
    assert_eq!(testing::notices(&mut visual), 0, "Windows asks, and nothing failed");
    assert_eq!(shown(&mut visual), "C:\\x", "the tab waits where it is");
    // Its window is open already.
    go(&mut visual);
    assert_eq!(asked().len(), 1);

    unlock(&disk);
    drop(close);
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "Q:\\music");
    assert_eq!(asked().len(), 1);
}

#[gpui_kit::test]
fn a_drive_that_stays_locked_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_disk, mut visual, close) = locked(cx);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("Q:\\"), NavOptions::default(), cx);
    });
    drop(close);
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "C:\\x");
    assert_eq!(asked().len(), 1, "it isn't asked for again by itself");
    // Someone tries once more.
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("Q:\\"), NavOptions::default(), cx);
    });
    frame(&mut visual);
    assert_eq!(asked().len(), 2);
}

#[gpui_kit::test]
fn a_tab_that_went_elsewhere_meanwhile_stays_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("Q:\\"), NavOptions::default(), cx);
    });
    frame(&mut visual);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("R:\\"), NavOptions::default(), cx);
    });
    frame(&mut visual);
    unlock(&disk);
    drop(close);
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(shown(&mut visual), "R:\\");
}

/// As for a volume in a folder of a drive that isn't locked itself: there is no window for it, or that of another drive.
#[gpui_kit::test]
fn a_folder_that_stays_locked_is_asked_for_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for says in [Ok(true), Err(io::ErrorKind::Unsupported.into())] {
        let (_disk, mut visual, close) = locked(cx);
        answer(Some(says));
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse("Q:\\music"), NavOptions::default(), cx);
        });
        closed(&mut visual, close);
        assert_eq!(asked().len(), 1);
        assert_eq!(testing::notices(&mut visual), 1, "it says why");
        assert_eq!(shown(&mut visual), "C:\\x");
        // Someone asks once more.
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse("Q:\\music"), NavOptions::default(), cx);
        });
        frame(&mut visual);
        assert_eq!(asked().len(), 2);
    }
}

#[gpui_kit::test]
fn a_new_tab_on_a_locked_drive_asks_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for path in ["Q:\\", "Q:\\music"] {
        let (disk, mut visual, close) = locked(cx);
        act(&mut visual, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
        frame(&mut visual);
        assert_eq!(asked(), [PathBuf::from("Q:\\")], "{path}");
        assert_eq!(testing::notices(&mut visual), 0);
        assert_eq!(shown(&mut visual), "", "it waits on the home page");
        unlock(&disk);
        closed(&mut visual, close);
        assert_eq!(shown(&mut visual), path);
    }
}

#[gpui_kit::test]
fn the_last_place_asked_for_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    for path in ["Q:\\", "Q:\\music"] {
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        frame(&mut visual);
    }
    unlock(&disk);
    closed(&mut visual, close);
    assert_eq!((shown(&mut visual).as_str(), asked().len()), ("Q:\\music", 1));
}

#[gpui_kit::test]
fn each_tab_that_asked_opens_its_own_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    for path in ["Q:\\", "Q:\\music", "Q:\\music"] {
        act(&mut visual, |e, cx| e.new_tab(Some(Location::parse(path)), cx));
        visual.run_until_parked();
        frame(&mut visual);
    }
    // One of them is closed meanwhile, the last that asked.
    let last = read(&mut visual, Explorer::active_tab_id);
    act(&mut visual, |e, cx| e.close_tab(Some(last), cx));
    assert_eq!(asked().len(), 1);
    unlock(&disk);
    closed(&mut visual, close);
    let mut shown = read(&mut visual, |e| {
        e.tabs().map(|tab| tab.location.text().into_owned()).collect::<Vec<_>>()
    });
    shown.sort();
    assert_eq!(shown, ["C:\\x", "Q:\\", "Q:\\music"]);
}

/// What was found is still shown while Windows asks, which isn't somewhere else.
#[gpui_kit::test]
fn a_tab_with_results_goes_there_too_unless_it_searched_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for searches_again in [false, true] {
        let (disk, mut visual, close) = locked(cx);
        act(&mut visual, |e, cx| e.run_find("alpha", &Wider::default(), cx).detach());
        visual.run_until_parked();
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse("Q:\\music"), NavOptions::default(), cx);
        });
        frame(&mut visual);
        assert_eq!(asked().len(), 1);
        assert!(read(&mut visual, |e| e
            .active_tab()
            .is_some_and(|tab| tab.find.is_some())));
        if searches_again {
            act(&mut visual, |e, cx| e.run_find("beta", &Wider::default(), cx).detach());
            visual.run_until_parked();
        }
        unlock(&disk);
        closed(&mut visual, close);
        let wanted = if searches_again { "C:\\x" } else { "Q:\\music" };
        assert_eq!(shown(&mut visual), wanted);
    }
}

/// An app's "Show in folder", for a file on a drive that is locked.
#[gpui_kit::test]
fn the_file_asked_for_is_selected_once_the_drive_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    let song = PathBuf::from("Q:\\music\\song.mp3");
    act(&mut visual, |e, cx| {
        e.open_selecting(Location::parse("Q:\\music"), std::slice::from_ref(&song), cx);
    });
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(asked().len(), 1);
    unlock(&disk);
    closed(&mut visual, close);
    assert_eq!(shown(&mut visual), "Q:\\music");
    assert_eq!(read(&mut visual, Explorer::selected_paths), [song]);
}

/// Pulled out and put back in, it is locked again.
#[gpui_kit::test]
fn going_back_to_a_drive_that_is_locked_now_asks_and_keeps_the_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, close) = locked(cx);
    unlock(&disk);
    answer(None);
    for path in ["Q:\\music", "C:\\x"] {
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        frame(&mut visual);
    }
    lock(&disk);
    act(&mut visual, |e, cx| e.go_through_history(true, 1, cx).detach());
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(asked().len(), 1);
    assert_eq!(testing::notices(&mut visual), 0, "it isn't gone");
    assert!(read(&mut visual, |e| {
        let back = e
            .active_tab()
            .map(|tab| tab.back.iter().any(|visit| visit.location.text() == "Q:\\music"));
        back.unwrap_or_default()
    }));
    unlock(&disk);
    closed(&mut visual, close);
    assert_eq!(shown(&mut visual), "Q:\\music");
}

/// Locked while it is shown: a change on it, or coming back to its tab, reads it again.
#[gpui_kit::test]
fn a_folder_that_is_read_again_by_itself_asks_for_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, _close) = locked(cx);
    unlock(&disk);
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("Q:\\music"), NavOptions::default(), cx);
    });
    lock(&disk);
    act(&mut visual, |e, cx| e.reload_folder("Q:\\music", cx));
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(asked(), [] as [PathBuf; 0]);
    assert_eq!(testing::notices(&mut visual), 1, "it says why it can't be read");
}

#[gpui_kit::test]
fn only_a_locked_drive_can_be_unlocked_from_its_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (_disk, mut visual, _close) = locked(cx);
    place_menu(&mut visual, "C:\\");
    assert!(!testing::has(&mut visual, "Unlock…"));
    press(&mut visual, "escape");
    place_menu(&mut visual, "Q:\\");
    choose(&mut visual, "Unlock…");
    assert_eq!(asked(), [PathBuf::from("Q:\\")]);
}

/// Unlocked in File Explorer, where nobody tells GFiles.
#[gpui_kit::test]
fn a_drive_that_opens_isnt_shown_as_locked_any_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, mut visual, _close) = locked(cx);
    disk.set_drives(with_q(false));
    disk.folder("Q:\\", Vec::new());
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse("Q:\\"), NavOptions::default(), cx);
    });
    visual.run_until_parked();
    frame(&mut visual);
    assert!(read(&mut visual, |e| e.drives().iter().all(|drive| !drive.locked)));
    assert_eq!(asked(), [] as [PathBuf; 0]);
}

#[gpui_kit::test]
fn a_usb_hard_disk_is_ejected_from_its_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = drives();
    let mut all = vec![Drive {
        path: "U:\\".into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: String::new(),
        total: 100,
        free: 40,
        usb: true,
        locked: false,
    }];
    all.push(Drive {
        path: "Q:\\".into(),
        usb: false,
        ..all[0].clone()
    });
    disk.folder("U:\\", Vec::new());
    disk.set_drives(all);
    let mut visual = open_at(cx, &disk, "C:\\x");
    place_menu(&mut visual, "Q:\\");
    assert!(!testing::has(&mut visual, "Eject"), "one in the PC");
    press(&mut visual, "escape");
    // A video that plays would keep the drive.
    for folder in ["U:\\films", "C:\\x"] {
        visual.update(|window, cx| crate::previews::open(&file(folder, "a.mp4", 1, 0), window, cx));
    }
    place_menu(&mut visual, "U:\\");
    choose(&mut visual, "Eject");
    visual.run_until_parked();
    assert_eq!(disk.ejected(), ["U:\\"]);
    let previews = visual.update(|_, cx| crate::previews::shown(cx));
    assert_eq!(previews, [PathBuf::from("C:\\x\\a.mp4")]);
}

#[gpui_kit::test]
fn a_network_drive_can_be_disconnected_and_tabs_on_it_leave(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = drives();
    let mut visual = open_at(cx, &disk, "R:\\");
    place_menu(&mut visual, "Q:\\");
    assert!(!testing::has(&mut visual, "Disconnect"), "it is in this PC");
    press(&mut visual, "escape");
    // Something on it is open.
    disk.fail_next("Files on it are still open.");
    place_menu(&mut visual, "R:\\");
    choose(&mut visual, "Disconnect");
    assert_eq!(disk.unmapped(), ["R:\\"]);
    let there = |visual: &mut VisualTestContext| read(visual, |e| *e.current_location() == Location::parse("R:\\"));
    assert!(there(&mut visual), "it is still connected");
    assert_eq!(testing::notices(&mut visual), 1);
    place_menu(&mut visual, "R:\\");
    choose(&mut visual, "Disconnect");
    assert!(!there(&mut visual));
}

#[gpui_kit::test]
fn a_share_gets_a_drive_letter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = drives();
    let mut visual = open_at(cx, &disk, "C:\\x");
    visual.update(crate::network_drive::open);
    frame(&mut visual);
    // Not enough yet.
    testing::click(&mut visual, "fg-map-go");
    assert_eq!(disk.mapped(), [] as [glint_win::network::Mapping; 0]);
    visual.simulate_input("\\\\nas\\files");
    testing::click(&mut visual, "fg-map-other");
    disk.fail_next("The network name cannot be found.");
    testing::click(&mut visual, "fg-map-go");
    frame(&mut visual);
    assert!(
        testing::has_id(&mut visual, "fg-map-failed"),
        "the dialog stays and says why"
    );
    testing::click(&mut visual, "fg-map-go");
    frame(&mut visual);
    assert!(!testing::has_id(&mut visual, "fg-map-drive"), "it is done");
    let mapped = disk.mapped();
    assert_eq!(mapped.len(), 2);
    let last = mapped.last().expect("two");
    assert_eq!(last.share, "\\\\nas\\files");
    assert!(last.remembered && last.other_account && last.letter.is_ascii_uppercase());
}

/// The dialog can be closed while a slow server is asked. The share may have its letter then, and nobody was told.
#[gpui_kit::test]
fn a_share_that_connects_after_the_dialog_was_closed_is_told_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for failure in [None, Some("The network name cannot be found.")] {
        let disk = drives();
        let mut visual = open_at(cx, &disk, "C:\\x");
        visual.update(crate::network_drive::open);
        frame(&mut visual);
        visual.simulate_input("\\\\nas\\files");
        let gate = disk.hold_mapping();
        if let Some(why) = failure {
            disk.fail_next(why);
        }
        testing::click(&mut visual, "fg-map-go");
        press(&mut visual, "escape");
        assert!(!testing::has_id(&mut visual, "fg-map-drive"), "it is closed");
        assert_eq!(testing::notices(&mut visual), 0);
        drop(gate);
        visual.run_until_parked();
        frame(&mut visual);
        assert_eq!(testing::notices(&mut visual), 1, "{failure:?}");
    }
}

/// Windows would take the drive away under the connection, which may still have files to send.
#[gpui_kit::test]
fn the_drive_of_a_connection_has_no_disconnect_of_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_at(cx, &drives(), "C:\\x");
    let connection = Shown {
        id: "one".into(),
        name: "Server".into(),
        cloud: false,
        state: State::On(Location::parse("R:\\")),
    };
    for (all, has) in [(Vec::new(), true), (vec![connection], false)] {
        visual.update(|_, cx| connections::show(all, cx));
        place_menu(&mut visual, "R:\\");
        assert_eq!(testing::has(&mut visual, "Disconnect"), has);
        press(&mut visual, "escape");
    }
}

#[gpui_kit::test]
fn only_a_pinned_folder_can_go_into_a_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_at(cx, &drives(), "C:\\x");
    let groups = "Group in the sidebar";
    place_menu(&mut visual, "Q:\\music");
    assert!(!testing::has(&mut visual, groups), "it isn't pinned");
    press(&mut visual, "escape");
    visual.update(|_, cx| {
        persistence::update_app(cx, |app| app.pinned = vec![Location::parse("Q:\\music")]);
    });
    place_menu(&mut visual, "Q:\\music");
    assert!(testing::has(&mut visual, groups));
}
