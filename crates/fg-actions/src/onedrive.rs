//! `OneDrive`: where its folders are, whether it runs, and starting it. The sign-in is its own; nothing of an account but
//! the folder is read here.

use crate::Failure;
use glint_win::files::provider_is_connected;
use glint_win::process::{running, session_of};
use glint_win::shell_windows::start_by_explorer;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

/// Its program's file.
const PROGRAM: &str = "OneDrive.exe";
/// Where it keeps an account each, under `HKEY_CURRENT_USER`: `Personal`, `Business1` and so on.
const ACCOUNTS: &str = r"Software\Microsoft\OneDrive\Accounts";
/// Where a company says what it may do, under `HKEY_LOCAL_MACHINE`.
const POLICY: &str = r"SOFTWARE\Policies\Microsoft\Windows\OneDrive";

/// Its program, once it is installed and may be used. `None` where a company turned it off for this PC.
#[must_use]
pub fn one_drive() -> Option<PathBuf> {
    if is_forbidden(|name| LOCAL_MACHINE.open(POLICY)?.get_u32(name)) {
        return None;
    }
    program_in(|name| std::env::var_os(name).map(PathBuf::from))
}

/// Whether the policy whose values `value` has keeps it from running.
fn is_forbidden<E>(value: impl Fn(&str) -> Result<u32, E>) -> bool {
    value("DisableFileSyncNGSC").is_ok_and(|off| off == 1)
}

/// The program in the folders it is installed to: for everyone, or for one person, by the environment `var`.
fn program_in(var: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    [
        ("ProgramW6432", "Microsoft OneDrive"),
        ("ProgramFiles", "Microsoft OneDrive"),
        ("ProgramFiles(x86)", "Microsoft OneDrive"),
        ("LOCALAPPDATA", r"Microsoft\OneDrive"),
    ]
    .into_iter()
    .filter_map(|(name, folder)| Some(var(name).filter(|root| root.is_absolute())?.join(folder).join(PROGRAM)))
    .find(|program| program.is_file())
}

/// The folder of the personal account, once someone signed in.
#[must_use]
pub fn personal_folder() -> Option<PathBuf> {
    folder_of(&format!(r"{ACCOUNTS}\Personal"))
}

/// Whether it says where its accounts' folders are. A version that doesn't leaves that to the environment, which stays as it
/// was when this app started.
#[must_use]
pub fn says_folders() -> bool {
    CURRENT_USER.open(ACCOUNTS).is_ok()
}

/// The folder that the account at `key` says.
fn folder_of(key: &str) -> Option<PathBuf> {
    let folder = CURRENT_USER.open(key).ok()?.get_string("UserFolder").ok()?;
    Some(PathBuf::from(folder)).filter(|folder| folder.is_absolute())
}

/// Whether `OneDrive` takes care of the account whose folder is at `folder`. Each account has its own answer. It may wait
/// for the disk.
#[must_use]
pub fn takes_care_of(folder: &Path) -> bool {
    is_taken_care_of(provider_is_connected(folder), runs)
}

/// The same by whether Windows says that its provider is `connected`, and by whether it `runs`.
fn is_taken_care_of(connected: Option<bool>, runs: impl FnOnce() -> bool) -> bool {
    // Without files that are only online, Windows doesn't know of the folder.
    connected.unwrap_or_else(runs)
}

/// Whether it runs for the person who is signed in here.
fn runs() -> bool {
    let here = session_of(std::process::id());
    let processes = running().unwrap_or_default();
    is_among(
        processes
            .iter()
            .map(|process| (&*process.exe_file, session_of(process.id))),
        here,
    )
}

/// Whether it is among `processes`, each by its file and its session, in the session `here`: another person's isn't ours.
fn is_among<'a>(mut processes: impl Iterator<Item = (&'a OsStr, Option<u32>)>, here: Option<u32>) -> bool {
    processes.any(|(file, session)| file.eq_ignore_ascii_case(PROGRAM) && session == here)
}

/// Its command line for a start that is `quiet` or not, while it `runs` already or not.
fn command_line(quiet: bool, runs: impl FnOnce() -> bool) -> &'static str {
    if quiet && !runs() { "/background" } else { "" }
}

/// Starts it at `program`. With `quiet` it only goes to the notification area and takes care of its folders, as when
/// Windows starts it at sign-in. Without, it shows itself, and asks for the sign-in if there is no account. One that runs
/// already and leaves a folder alone has something to say, so it shows itself too.
///
/// File Explorer starts it: it won't run as an administrator, and its settings aren't ones of this app's package.
///
/// # Errors
///
/// When it can't be started.
pub fn start_one_drive(program: &Path, quiet: bool) -> Result<(), Failure> {
    start_by_explorer(program, command_line(quiet, runs).as_ref()).map_err(|error| io::Error::other(error).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_for_everyone_goes_before_the_one_for_one_person() {
        let root = std::env::temp_dir().join(format!("fg-actions-onedrive-{}", std::process::id()));
        let (all, one) = (
            root.join(r"programs\Microsoft OneDrive"),
            root.join(r"local\Microsoft\OneDrive"),
        );
        for folder in [&all, &one] {
            std::fs::create_dir_all(folder).expect("a test folder");
        }
        let var = |name: &str| match name {
            "ProgramFiles" => Some(root.join("programs")),
            "LOCALAPPDATA" => Some(root.join("local")),
            // Nothing is looked for in whatever folder is current.
            "ProgramFiles(x86)" => Some(PathBuf::new()),
            _ => None,
        };
        assert_eq!(program_in(var), None, "folders alone are no program");
        std::fs::write(one.join(PROGRAM), "").expect("a test file");
        assert_eq!(program_in(var), Some(one.join(PROGRAM)));
        std::fs::write(all.join(PROGRAM), "").expect("a test file");
        assert_eq!(program_in(var), Some(all.join(PROGRAM)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_company_can_forbid_it() {
        let policy = |value: Option<u32>| move |name: &str| value.filter(|_| name == "DisableFileSyncNGSC").ok_or(());
        assert!(is_forbidden(policy(Some(1))));
        assert!(!is_forbidden(policy(Some(0))) && !is_forbidden(policy(None)));
    }

    #[test]
    fn windows_answer_for_a_folder_goes_before_whether_it_runs() {
        assert!(is_taken_care_of(Some(true), || false));
        assert!(
            !is_taken_care_of(Some(false), || true),
            "it runs, but not for this account"
        );
        assert!(is_taken_care_of(None, || true) && !is_taken_care_of(None, || false));
    }

    #[test]
    fn only_that_of_the_same_person_counts() {
        let all = [("explorer.exe", Some(1)), ("onedrive.EXE", Some(2))];
        let among = |here| is_among(all.iter().map(|&(file, session)| (OsStr::new(file), session)), here);
        assert!(among(Some(2)));
        assert!(!among(Some(1)));
    }

    #[test]
    fn it_starts_quietly_unless_it_has_something_to_say() {
        assert_eq!(command_line(true, || false), "/background");
        assert_eq!(command_line(true, || true), "");
        assert_eq!(command_line(false, || false), "");
    }

    #[test]
    fn an_account_says_its_folder_only_while_it_has_one() {
        let key = format!(r"Software\GFiles tests\onedrive {}", std::process::id());
        assert_eq!(folder_of(&key), None);
        let account = CURRENT_USER.create(&key).expect("a test key");
        assert_eq!(folder_of(&key), None);
        for (said, folder) in [("", None), (r"C:\Users\me\OneDrive", Some(r"C:\Users\me\OneDrive"))] {
            account.set_string("UserFolder", said).expect("a value");
            assert_eq!(folder_of(&key), folder.map(PathBuf::from));
        }
        drop(account);
        CURRENT_USER.remove_tree(&key).expect("the test key goes");
    }
}
