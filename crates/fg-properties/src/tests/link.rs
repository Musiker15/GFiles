use super::Dir;
use crate::{Link, Show, read_link, read_web_link, target_path, web_address, write_link, write_web_link};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface as _, w};

/// A shortcut with a key, a comment, a picture and a variable in its target.
fn shortcut(dir: &Dir) -> PathBuf {
    glint_win::com::mta();
    let path = dir.join("Editor.lnk");
    // SAFETY: a new object, and texts that end in a zero.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(w!(r"%WINDIR%\notepad.exe")).unwrap();
        link.SetArguments(w!("old.txt")).unwrap();
        link.SetDescription(w!("My editor")).unwrap();
        link.SetHotkey(0x0645).unwrap();
        link.SetIconLocation(w!(r"%SystemRoot%\system32\shell32.dll"), 7)
            .unwrap();
        link.cast::<IPersistFile>()
            .unwrap()
            .Save(&HSTRING::from(path.as_path()), true)
            .unwrap();
    }
    path
}

/// The key, the comment and the picture.
fn rest(path: &Path) -> (u16, String, String, i32) {
    let (mut comment, mut picture, mut at) = ([0; 300], [0; 300], 0);
    // SAFETY: a new object that reads a file, and writes into locals given with their length.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        let file = link.cast::<IPersistFile>().unwrap();
        file.Load(&HSTRING::from(path), STGM_READ).unwrap();
        link.GetDescription(&mut comment).unwrap();
        link.GetIconLocation(&mut picture, &raw mut at).unwrap();
        let text = |units: &[u16]| String::from_utf16(units).unwrap().trim_end_matches('\0').to_owned();
        (link.GetHotkey().unwrap(), text(&comment), text(&picture), at)
    }
}

#[test]
fn changing_the_arguments_keeps_the_rest() {
    let dir = Dir::new("link");
    let path = shortcut(&dir);
    let before = read_link(&path).unwrap();
    assert_eq!(before.target, r"%WINDIR%\notepad.exe");
    assert_eq!(before.arguments, "old.txt");
    assert!(!before.target_fixed);
    let kept = rest(&path);
    assert_eq!((kept.0, kept.1.as_str(), kept.3), (0x0645, "My editor", 7));
    let after = Link {
        arguments: "new.txt".into(),
        show: Show::Maximized,
        ..before.clone()
    };
    write_link(&path, &before, &after).unwrap();
    assert_eq!(read_link(&path).unwrap(), after);
    assert_eq!(rest(&path), kept);
}

/// What someone else wrote meanwhile stays, where it wasn't changed here.
#[test]
fn only_what_was_changed_is_written() {
    let dir = Dir::new("link-meanwhile");
    let path = shortcut(&dir);
    let before = read_link(&path).unwrap();
    let theirs = Link {
        arguments: "theirs.txt".into(),
        ..before.clone()
    };
    write_link(&path, &before, &theirs).unwrap();
    let ours = Link {
        folder: r"C:\Windows".into(),
        ..before.clone()
    };
    write_link(&path, &before, &ours).unwrap();
    let both = read_link(&path).unwrap();
    assert_eq!(
        (both.arguments.as_str(), both.folder.as_str()),
        ("theirs.txt", r"C:\Windows")
    );
}

#[test]
fn run_as_admin_is_kept_and_taken_off() {
    let dir = Dir::new("link-admin");
    let path = shortcut(&dir);
    let plain = read_link(&path).unwrap();
    assert!(!plain.as_admin);
    assert!(plain.leads_to_program());
    let admin = Link {
        as_admin: true,
        ..plain.clone()
    };
    write_link(&path, &plain, &admin).unwrap();
    let other = Link {
        arguments: "x".into(),
        ..admin.clone()
    };
    write_link(&path, &admin, &other).unwrap();
    assert!(read_link(&path).unwrap().as_admin);
    write_link(&path, &other, &plain).unwrap();
    assert_eq!(read_link(&path).unwrap(), plain);
}

#[test]
fn a_target_that_is_gone_is_shown_and_kept() {
    let dir = Dir::new("link-gone");
    let path = shortcut(&dir);
    let before = read_link(&path).unwrap();
    let gone = dir.join("gone.txt").display().to_string();
    let after = Link {
        target: gone.clone(),
        ..before.clone()
    };
    write_link(&path, &before, &after).unwrap();
    let read = read_link(&path).unwrap();
    assert_eq!(read.target, gone);
    assert!(!read.leads_to_program());
    let started = Link {
        folder: r"C:\".into(),
        ..read.clone()
    };
    write_link(&path, &read, &started).unwrap();
    assert_eq!(read_link(&path).unwrap().target, gone);
}

#[test]
fn a_new_target_keeps_its_variables() {
    let dir = Dir::new("link-variables");
    let path = shortcut(&dir);
    let before = read_link(&path).unwrap();
    let after = Link {
        target: r"%SystemRoot%\explorer.exe".into(),
        ..before.clone()
    };
    write_link(&path, &before, &after).unwrap();
    assert_eq!(read_link(&path).unwrap().target, after.target);
}

#[test]
fn a_file_that_is_no_shortcut_is_an_error() {
    let dir = Dir::new("link-none");
    assert!(read_link(&dir.file("a.lnk", "not one")).is_err());
    let gone = read_link(&dir.join("gone.lnk")).unwrap_err();
    assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn a_web_link_takes_no_script() {
    let dir = Dir::new("web");
    let path = dir.file(
        "a.url",
        "[InternetShortcut]\r\nURL=https://example.org/a\r\nIconIndex=3\r\nIconFile=C:\\a.ico\r\n[Mine]\r\nKept=yes\r\n",
    );
    assert_eq!(read_web_link(&path).unwrap(), "https://example.org/a");
    for bad in [
        "javascript:alert(1)",
        "file:///C:/Windows/notepad.exe",
        "C:\\Windows",
        "example.org",
        "https://",
        "",
        "https://example.org/\nIconFile=x",
    ] {
        assert!(write_web_link(&path, bad).is_err(), "{bad}");
    }
    assert_eq!(read_web_link(&path).unwrap(), "https://example.org/a");
    write_web_link(&path, " https://example.org/größe ").unwrap();
    assert_eq!(read_web_link(&path).unwrap(), "https://example.org/größe");
    let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
    for kept in ["IconIndex=3", "IconFile=C:\\a.ico", "Kept=yes"] {
        assert!(text.contains(kept), "{text}");
    }
}

/// A game's shortcut leads to its shop's app, and may go on doing so.
#[test]
fn an_address_may_be_of_the_kind_it_was() {
    let game = "steam://rungameid/1";
    assert_eq!(web_address("steam://rungameid/2", game), Some("steam://rungameid/2"));
    assert_eq!(web_address("https://example.org", game), Some("https://example.org"));
    assert_eq!(web_address("steam://rungameid/2", "https://example.org"), None);
}

#[test]
fn the_variables_of_a_target_are_read() {
    let windows = std::env::var("windir").unwrap();
    let found = target_path("\"%WINDIR%\\notepad.exe\"");
    assert_eq!(found, Path::new(&windows).join("notepad.exe"));
    assert_eq!(target_path(r"C:\a b"), Path::new(r"C:\a b"));
}

/// As the threads are that GPUI has its background work done on.
#[test]
fn a_web_link_is_read_from_the_other_apartment_too() {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    let dir = Dir::new("link");
    let path = dir.file("Site.url", "[InternetShortcut]\r\nURL=https://example.com/\r\n");
    let read = std::thread::spawn(move || {
        // SAFETY: no pointers. The thread ends with its apartment.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
        read_web_link(&path).unwrap()
    });
    assert_eq!(read.join().unwrap(), "https://example.com/");
}
