use super::Dir;
use crate::{Icon, Picked, PictureError, icons_in, picture_to_ico, read_link, set_folder_icon, set_link_icon};
use glint_model::entries::attr;
use glint_win::shell::Shortcut;
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use std::cell::RefCell;
use std::io;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const RED: [u8; 4] = [255, 0, 0, 255];
const CLEAR: [u8; 4] = [0; 4];

fn shell32() -> PathBuf {
    Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\SHELL32.dll")
}

fn all(file: &Path, size: u16) -> Vec<(i32, Icon)> {
    let found = RefCell::new(Vec::new());
    let each = |at, icon| found.borrow_mut().push((at, icon));
    icons_in(file, size, &AtomicBool::new(false), &each).unwrap();
    found.into_inner()
}

/// The pixel of `icon` at `x` and `y`.
fn pixel(icon: &Icon, x: u32, y: u32) -> [u8; 4] {
    let picture = RgbaImage::from_raw(icon.width, icon.height, icon.rgba.clone()).unwrap();
    picture.get_pixel(x, y).0
}

#[test]
fn shell32_has_icons() {
    let found = all(&shell32(), 32);
    assert!(found.len() > 100);
    assert_eq!(
        found.iter().map(|(at, _)| *at).take(40).collect::<Vec<_>>(),
        (0..40).collect::<Vec<_>>()
    );
    assert!(found.iter().all(|(_, icon)| (icon.width, icon.height) == (32, 32)));
    // The folder is yellow: more red than blue.
    let [red, _, blue, alpha] = pixel(&found[3].1, 16, 20);
    assert!(red > blue && alpha == 255);
}

#[test]
fn reading_icons_stops_when_it_is_told_to() {
    let stop = AtomicBool::new(false);
    let seen = RefCell::new(0);
    let each = |_, _| {
        *seen.borrow_mut() += 1;
        stop.store(true, Ordering::Relaxed);
    };
    icons_in(&shell32(), 32, &stop, &each).unwrap();
    assert_eq!(seen.into_inner(), 1);
}

#[test]
fn a_file_without_icons_has_none_and_a_missing_one_is_told() {
    let dir = Dir::new("no-icons");
    assert_eq!(all(&dir.file("a.txt", "abc"), 32).len(), 0);
    let gone = icons_in(&dir.join("gone.dll"), 32, &AtomicBool::new(false), &|_, _| {});
    assert_eq!(gone.unwrap_err().kind(), io::ErrorKind::NotFound);
}

/// What is in the `desktop.ini` of `folder`, without the space at its ends.
fn settings(folder: &Path) -> String {
    let bytes = std::fs::read(folder.join("desktop.ini")).unwrap_or_default();
    let text = match &*bytes {
        [0xFF, 0xFE, units @ ..] => {
            let units: Vec<u16> = units
                .as_chunks::<2>()
                .0
                .iter()
                .map(|unit| u16::from_le_bytes(*unit))
                .collect();
            String::from_utf16(&units).unwrap()
        }
        plain => String::from_utf8(plain.to_vec()).unwrap(),
    };
    text.replace("\r\n", "\n").trim().to_owned()
}

fn fourth() -> Picked {
    Picked {
        file: shell32(),
        index: 4,
    }
}

#[test]
fn a_folder_gets_an_icon_and_loses_it_again() {
    let dir = Dir::new("folder-icon");
    let folder = dir.folder("Größe");
    set_folder_icon(&folder, Some(&fourth())).unwrap();
    let shown = settings(&folder).to_lowercase();
    assert!(shown.contains(r"system32\shell32.dll,4"), "{shown}");
    // Such a mark is what has a folder's `desktop.ini` read.
    let marks = std::fs::metadata(&folder).unwrap().file_attributes();
    assert_ne!(marks & (attr::READONLY | attr::SYSTEM), 0);
    set_folder_icon(&folder, None).unwrap();
    let shown = settings(&folder).to_lowercase();
    assert!(!shown.contains("shell32"), "{shown}");
    let gone = set_folder_icon(&dir.join("gone"), Some(&fourth()));
    assert_eq!(gone.unwrap_err().kind(), io::ErrorKind::NotFound);
    assert!(!dir.join("gone").exists());
}

#[test]
fn the_rest_of_desktop_ini_stays() {
    let dir = Dir::new("folder-rest");
    let folder = dir.folder("a");
    let before = "[.ShellClassInfo]\r\nInfoTip=My things\r\n[Mine]\r\nKey=Value\r\n";
    dir.file(r"a\desktop.ini", before);
    for icon in [Some(fourth()), None] {
        set_folder_icon(&folder, icon.as_ref()).unwrap();
        let after = settings(&folder);
        assert_eq!(after.to_lowercase().contains("shell32"), icon.is_some(), "{after}");
        for line in ["[.ShellClassInfo]", "InfoTip=My things", "[Mine]", "Key=Value"] {
            assert!(after.lines().any(|one| one == line), "{line} is gone from {after}");
        }
    }
}

#[test]
fn a_link_keeps_its_target_when_its_icon_changes() {
    glint_win::com::mta();
    let dir = Dir::new("link-icon");
    let path = dir.join("Editor.lnk");
    let link = Shortcut::new().unwrap();
    let target = shell32().with_file_name("notepad.exe");
    link.set_target(&target).unwrap();
    link.save(&path).unwrap();
    let before = read_link(&path).unwrap();
    let icon = || {
        let link = Shortcut::new().unwrap();
        link.load(&path).unwrap();
        link.icon().filter(|(file, _)| !file.is_empty())
    };
    set_link_icon(&path, Some(&fourth())).unwrap();
    assert_eq!(icon(), Some((shell32().into_os_string(), 4)));
    assert_eq!(read_link(&path).unwrap(), before);
    set_link_icon(&path, None).unwrap();
    assert_eq!(icon(), None);
    assert_eq!(read_link(&path).unwrap(), before);
}

#[test]
fn a_wide_picture_becomes_a_square_icon_with_five_sizes() {
    let dir = Dir::new("wide");
    let (picture, ico) = (dir.join("wide.png"), dir.join("wide.ico"));
    RgbImage::from_pixel(400, 200, Rgb([255, 0, 0])).save(&picture).unwrap();
    picture_to_ico(&picture, &ico).unwrap();
    let made = std::fs::read(&ico).unwrap();
    // The head of the file: how many there are, and the width of each, 0 for 256.
    assert_eq!(made[4..6], [5, 0]);
    let widths: Vec<u8> = (0..5).map(|at| made[6 + 16 * at]).collect();
    assert_eq!(widths, [0, 64, 48, 32, 16]);
    for size in [16, 32, 48, 64, 256] {
        let found = all(&ico, size);
        let [(0, icon)] = &*found else {
            panic!("{} icons", found.len())
        };
        let side = u32::from(size);
        assert_eq!((icon.width, icon.height), (side, side));
        assert_eq!(pixel(icon, side / 2, 0), CLEAR, "above it, at {size}");
        assert_eq!(pixel(icon, 0, side / 2), RED, "at {size}");
        assert_eq!(pixel(icon, side / 2, side - 1), CLEAR, "under it, at {size}");
    }
}

#[test]
fn the_edges_of_a_clear_picture_stay_bright() {
    let dir = Dir::new("edges");
    let (picture, ico) = (dir.join("a.png"), dir.join("a.ico"));
    // A white circle's worth of an edge: white beside clear black.
    let half = |x, _| Rgba(if x < 101 { [255; 4] } else { [0; 4] });
    RgbaImage::from_fn(200, 200, half).save(&picture).unwrap();
    picture_to_ico(&picture, &ico).unwrap();
    let found = all(&ico, 32);
    let row = (0..32).map(|x| pixel(&found[0].1, x, 16));
    for [red, green, blue, alpha] in row.filter(|pixel| pixel[3] > 40) {
        assert!(red > 240 && green > 240 && blue > 240, "{red} {green} {blue} {alpha}");
    }
}

#[test]
fn a_broken_picture_makes_no_file() {
    let dir = Dir::new("broken");
    let ico = dir.join("a.ico");
    let whole = dir.join("whole.png");
    RgbImage::new(90, 90).save(&whole).unwrap();
    let bytes = std::fs::read(&whole).unwrap();
    for (name, contents) in [
        ("text.png", b"no picture".as_slice()),
        ("half.png", &bytes[..bytes.len() / 2]),
    ] {
        let made = picture_to_ico(&dir.file(name, contents), &ico);
        assert!(matches!(made, Err(PictureError::Unreadable)), "{name}: {made:?}");
    }
    assert!(matches!(
        picture_to_ico(&dir.join("gone.png"), &ico),
        Err(PictureError::Io(_))
    ));
    assert!(!ico.exists());
    // One that was there stays as it was.
    std::fs::write(&ico, "mine").unwrap();
    assert!(picture_to_ico(&dir.join("text.png"), &ico).is_err());
    assert_eq!(std::fs::read(&ico).unwrap(), b"mine");
}

#[test]
fn a_huge_picture_is_refused_before_it_is_read() {
    let dir = Dir::new("huge");
    // Only the head of a BMP of 10000 by 10000 pixels.
    let mut head = b"BM".to_vec();
    head.extend([0; 8]);
    head.extend(54_u32.to_le_bytes());
    head.extend(40_u32.to_le_bytes());
    head.extend(10_000_i32.to_le_bytes());
    head.extend(10_000_i32.to_le_bytes());
    head.extend(1_u16.to_le_bytes());
    head.extend(24_u16.to_le_bytes());
    head.extend([0; 24]);
    let made = picture_to_ico(&dir.file("a.bmp", head), &dir.join("a.ico"));
    assert!(matches!(made, Err(PictureError::TooLarge)), "{made:?}");
}
