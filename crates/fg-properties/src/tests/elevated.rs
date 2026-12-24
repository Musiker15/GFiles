//! The start that only sets an owner. None of these is an administrator's: they give files of this user to this user.

use super::Dir;
use crate::elevated::{SET_OWNER, command_line, on_its_share};
use crate::{Sid, item_number, owner_worker, rights};
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStringExt as _;
use std::path::Path;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::UI::Shell::CommandLineToArgvW;
use windows::core::PCWSTR;

/// `ERROR_INVALID_PARAMETER`.
const WRONG: Option<i32> = Some(87);

fn me() -> String {
    glint_win::security::user_sid().unwrap()
}

fn number(path: &Path) -> String {
    item_number(path).unwrap()
}

fn started(args: &[&OsStr]) -> Option<i32> {
    owner_worker(args.iter().map(OsString::from))
}

fn owner(path: &Path) -> Option<Sid> {
    rights(path).unwrap().owner
}

#[test]
fn the_worker_takes_only_its_own_arguments() {
    let dir = Dir::new("owner-args");
    let path = dir.file("a.txt", "a");
    let (me, number) = (me(), number(&path));
    let (me, number, file) = (OsStr::new(&me), OsStr::new(&number), path.as_os_str());
    let own = OsStr::new(SET_OWNER);
    assert_eq!(started(&[]), None);
    assert_eq!(started(&[file]), None);
    assert_eq!(started(&[file, own, me, number]), None);
    assert_eq!(started(&[own]), WRONG);
    assert_eq!(started(&[own, me, number]), WRONG);
    assert_eq!(started(&[own, me, number, file, file]), WRONG);
    for broken in ["", "S-1-5-", "BA", "S-1-5-18 ", "Administrator"] {
        assert_eq!(started(&[own, broken.as_ref(), number, file]), WRONG, "{broken}");
    }
    // Which folder is the current one is nothing an administrator's start goes by.
    assert_eq!(started(&[own, me, number, "a.txt".as_ref()]), WRONG);
    assert_eq!(started(&[own, me, number, file]), Some(0));
    assert_eq!(started(&[own, me, number, dir.join("gone").as_os_str()]), Some(2));
}

/// Someone else may put another file in the place of the one that was meant, while Windows asks.
#[test]
fn the_worker_leaves_another_file_alone() {
    let dir = Dir::new("owner-other");
    let (path, other) = (dir.file("a.txt", "a"), dir.file("b.txt", "b"));
    let before = owner(&path);
    // Windows lets a user give a file to themselves, so without the check this would pass.
    let (me, number) = (me(), number(&other));
    let args = [SET_OWNER.as_ref(), me.as_ref(), number.as_ref(), path.as_os_str()];
    assert_eq!(started(&args), WRONG);
    assert_eq!(owner(&path), before);
}

#[test]
fn a_path_survives_the_command_line() {
    let args = [
        r"C:\Users\a b\Straße (1) & Söhne%PATH%^.txt",
        "C:\\",
        r"C:\a b\\",
        r"\\server\share\",
        "",
        r#"a\\"b" c\"#,
        "日本語 🙂",
    ];
    let line = command_line(&args.map(OsStr::new));
    // What stands first is read by other rules, as the name of the program.
    let mut whole: Vec<u16> = "GFiles.exe ".encode_utf16().collect();
    whole.extend(line);
    let mut count = 0;
    // SAFETY: the line ends in a zero, and Windows gives as many texts as it says, freed once below.
    let taken: Vec<OsString> = unsafe {
        let texts = CommandLineToArgvW(PCWSTR(whole.as_ptr()), &raw mut count);
        let taken = (0..usize::try_from(count).unwrap())
            .map(|at| OsString::from_wide((*texts.add(at)).as_wide()))
            .collect();
        LocalFree(Some(HLOCAL(texts.cast())));
        taken
    };
    assert_eq!(taken[1..], args.map(OsString::from));
}

#[test]
fn a_mapped_drive_goes_by_its_share() {
    let share = |letter: char| (letter == 'Z').then(|| OsString::from(r"\\server\projects"));
    for (path, wanted) in [
        (r"Z:\plans\a.txt", r"\\server\projects\plans\a.txt"),
        (r"C:\plans\a.txt", r"C:\plans\a.txt"),
        (r"\\other\share\a.txt", r"\\other\share\a.txt"),
    ] {
        assert_eq!(on_its_share(Path::new(path), share), Path::new(wanted));
    }
}
