//! Phones, cameras and players in the window: where they are, and which commands reach what is on them.

use super::pairs::act;
use super::*;
use crate::commands::fitting;
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::NewKind;
use glint_model::entries::{FileEntry, attr};
use glint_model::paths::into_text;
use glint_views::components::menus::{self, MenuEvent};
use std::path::PathBuf;

const PHONE: &str = r"shell:Devices\Pixel 8";
const STORAGE: &str = r"shell:Devices\Pixel 8\Storage";
const DCIM: &str = r"shell:Devices\Pixel 8\Storage\DCIM";

/// `entry` as the lists of a phone have it.
fn on_phone(mut entry: FileEntry) -> FileEntry {
    entry.attrs |= attr::ON_DEVICE;
    entry
}

/// The window with a drive and a phone in it, at `path`.
fn with_a_phone(cx: &mut TestAppContext, path: &str) -> (VisualTestContext, FakeDisk) {
    let disk = disk();
    let drive = |path: &str, label: &str, kind| Drive {
        path: path.into(),
        label: label.into(),
        kind,
        fs: String::new(),
        total: 0,
        free: 0,
        usb: false,
        locked: false,
    };
    disk.folder(PHONE, vec![on_phone(folder(PHONE, "Storage"))]);
    disk.folder(STORAGE, vec![on_phone(folder(STORAGE, "DCIM"))]);
    let shown = ["photo.jpg", "pack.zip"].map(|name| on_phone(file(DCIM, name, 10, 1)));
    let trip = on_phone(folder(DCIM, "Trip"));
    disk.folder(DCIM, [vec![trip], shown.into()].concat());
    disk.set_drives(vec![
        drive("C:\\", "", DriveKind::Fixed),
        drive(PHONE, "Pixel 8", DriveKind::Device),
    ]);
    let mut visual = open(cx, &disk, path);
    act(&mut visual, |e, cx| e.refresh_drives(cx).detach());
    (visual, disk)
}

fn select(visual: &mut VisualTestContext, name: &str) {
    let path = format!("{DCIM}\\{name}");
    act(visual, |e, cx| e.select_only(Some(Path::new(&path)), cx));
}

#[gpui_kit::test]
fn a_phone_is_beside_the_drives_and_opens_like_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _disk) = with_a_phone(cx, "C:\\x");
    let phone = testing::element(&mut visual, "Pixel 8").expect("it is in the sidebar");
    testing::press_at(&mut visual, phone.bounds().center(), 1);
    frame(&mut visual);
    assert_eq!(read(&mut visual, |e| e.current_location().text().into_owned()), PHONE);
    assert!(testing::has_id(&mut visual, ("file-row", 0_usize)));
}

/// Whatever needs a file on a disk finds none on a phone: it isn't offered there, instead of failing.
#[gpui_kit::test]
fn on_a_phone_only_what_works_there_is_offered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _disk) = with_a_phone(cx, DCIM);
    let fits = |visual: &mut VisualTestContext| visual.update(|_, cx| fitting(cx));
    let never = [
        "AddItem",
        "CreateFile",
        "CreateShortcutFromDialog",
        "CreateFoldersFromList",
        "NewDatabase",
        "NewLockedFolder",
        "PasteItemAsShortcut",
        "OpenTerminal",
        "OpenTerminalAsAdmin",
        "FolderRules",
        "GitInit",
        "GitClone",
        "CompressIntoZip",
        "CompressIntoArchive",
        "DecompressArchiveHere",
        "DuplicateItem",
        "CreateShortcut",
        "CreateFolderWithSelection",
        "FlattenFolder",
        "WhoHoldsFile",
        "ProtectFolder",
        "CreateAlternateDataStream",
        "ConvertFiles",
        "RotateLeft",
        "SetAsWallpaperBackground",
        "SetAsLockscreenBackground",
        "ShareItem",
        "RestoreRecycleBin",
        "PinFolderToSidebar",
        "RemoveTags",
        "EditTags",
        "EditComment",
        "ComparePanes",
    ];
    let with = |visual: &mut VisualTestContext, name: Option<&str>, wanted: &[&str]| {
        if let Some(name) = name {
            select(visual, name);
        }
        let fits = fits(visual);
        let wrong: Vec<_> = never.iter().filter(|code| fits.contains(code)).collect();
        assert!(wrong.is_empty(), "{name:?}: {wrong:?}");
        let missing: Vec<_> = wanted.iter().filter(|code| !fits.contains(code)).collect();
        assert!(missing.is_empty(), "{name:?}: {missing:?}");
    };
    with(&mut visual, None, &["CreateFolder", "PasteItem", "OpenInNewWindow"]);
    let of_items = [
        "CutItem",
        "CopyItem",
        "Rename",
        "DeleteItem",
        "OpenItem",
        "OpenProperties",
    ];
    with(&mut visual, Some("photo.jpg"), &of_items);
    with(&mut visual, Some("pack.zip"), &of_items);
    with(
        &mut visual,
        Some("Trip"),
        &[&of_items[..], &["PasteItemToSelection", "OpenInOtherPane"]].concat(),
    );
}

/// Bug: "Open with…" gave the app the path that the phone's file has in GFiles only.
#[gpui_kit::test]
fn open_with_takes_a_copy_of_a_file_on_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = with_a_phone(cx, DCIM);
    select(&mut visual, "photo.jpg");
    let path = PathBuf::from(format!("{DCIM}\\photo.jpg"));
    visual.update(|_, cx| menus::run(MenuEvent::OpenWithPicker { path: path.clone() }, cx));
    frame(&mut visual);
    assert_eq!(disk.extracted_files(), [into_text(path.clone())]);
    assert!(disk.opened().iter().all(|(opened, _)| *opened != path));
}

/// The kinds of files that programs make are in the menu New of the command bar where a new file can be made.
#[gpui_kit::test]
fn the_new_menu_offers_no_files_on_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = with_a_phone(cx, "C:\\x");
    disk.set_new_kinds(vec![NewKind {
        ext: ".rtf".into(),
        name: "Rich Text Document".into(),
        icon: None,
        by_app: false,
    }]);
    act(&mut visual, |e, cx| {
        e.new_kinds(cx);
    });
    for (path, offered) in [("C:\\x", true), (DCIM, false)] {
        act(&mut visual, |e, cx| {
            e.navigate(Location::parse(path), NavOptions::default(), cx);
        });
        testing::click(&mut visual, "fg-tool-NewItem");
        frame(&mut visual);
        assert!(testing::has(&mut visual, "New folder"), "{path}");
        assert_eq!(testing::has(&mut visual, "Rich Text Document"), offered, "{path}");
        press(&mut visual, "escape");
    }
}

#[gpui_kit::test]
fn panes_are_compared_unless_one_shows_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _disk) = with_a_phone(cx, "C:\\x");
    act(&mut visual, Explorer::toggle_dual);
    let offered = |visual: &mut VisualTestContext| visual.update(|_, cx| fitting(cx).contains(&"ComparePanes"));
    assert!(offered(&mut visual));
    act(&mut visual, |e, cx| {
        e.navigate(Location::parse(DCIM), NavOptions::default(), cx);
    });
    assert!(!offered(&mut visual));
}

/// What needs a path on a disk isn't offered for a Shelf that holds something of a phone.
#[gpui_kit::test]
fn the_shelf_offers_for_a_phone_what_works_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _disk) = with_a_phone(cx, "C:\\x");
    let photo = format!("{DCIM}\\photo.jpg");
    press(&mut visual, "alt-b");
    for (held, offered) in [
        (["C:\\x\\alpha.txt", "C:\\x\\beta.md"], true),
        (["C:\\x\\alpha.txt", &photo], false),
    ] {
        act(&mut visual, Explorer::empty_basket);
        act(&mut visual, |e, cx| {
            e.add_to_basket(held.map(String::from).to_vec(), cx);
        });
        frame(&mut visual);
        testing::click(&mut visual, "fg-shelf-more");
        frame(&mut visual);
        assert!(testing::has(&mut visual, "Copy everything here"));
        for row in ["Rename everything together…", "Compress everything", "Compare the two"] {
            assert_eq!(testing::has(&mut visual, row), offered, "{row}");
        }
        press(&mut visual, "escape");
    }
}
