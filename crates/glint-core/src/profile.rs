//! Profiles of an app that embeds Glint: a process can keep everything it saves in a folder of its own, under the app's.
//! It then also has a name of its own among this user's copies, so that several profiles run side by side. Without one,
//! as in Glint, nothing changes.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The command line's first argument in a process of a profile, with the profile's id after it.
const OPTION: &str = "--profile=";
/// The folder in the app's data folder that has the profiles' own.
pub const FOLDER: &str = "profiles";
/// The longest id.
const LONGEST: usize = 32;

/// This process's profile, fixed by the first [`choose`].
static CHOSEN: OnceLock<Option<String>> = OnceLock::new();

/// Whether `id` can name a profile. It is a folder's name and part of other names, so it is letters and digits alone.
#[must_use]
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= LONGEST
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// Has this process be of the profile `id`, or of none. Call it before anything reads a data folder. False, and nothing
/// changes, for what is no id and once one was chosen.
pub fn choose(id: Option<String>) -> bool {
    id.as_deref().is_none_or(is_id) && CHOSEN.set(id).is_ok()
}

/// This process's profile. None for the first one, which has the app's own folder.
#[must_use]
pub fn id() -> Option<&'static str> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(id) = testing::current() {
        return Some(id);
    }
    CHOSEN.get()?.as_deref()
}

/// The profile that a command line names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Named {
    /// The first one, by `--profile=` alone or with what is no id.
    First,
    /// The one with this id.
    Other(String),
}

/// The profile that the argument `first` names, if it names one.
#[must_use]
pub fn named_by(first: Option<&OsStr>) -> Option<Named> {
    let id = first?.to_str()?.strip_prefix(OPTION)?;
    Some(if is_id(id) {
        Named::Other(id.to_owned())
    } else {
        Named::First
    })
}

/// The program's arguments, without the one for the profile.
pub fn arguments() -> impl Iterator<Item = OsString> {
    without(std::env::args_os().skip(1))
}

/// `args` without the one for the profile, which is the first.
fn without(args: impl Iterator<Item = OsString>) -> impl Iterator<Item = OsString> {
    let mut args = args.peekable();
    let _ = args.next_if(|first| named_by(Some(first)).is_some());
    args
}

/// The argument that starts this program in the profile `id`, before all others.
#[must_use]
pub fn argument(id: Option<&str>) -> String {
    format!("{OPTION}{}", id.unwrap_or_default())
}

/// The argument that starts this program in this process's profile. None where the app has none, whose command line
/// stays as it was.
#[must_use]
pub fn own_argument() -> Option<String> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(id) = testing::current() {
        return Some(argument(Some(id)));
    }
    CHOSEN.get().map(|id| argument(id.as_deref()))
}

/// `name` for this process's profile, so that no two profiles have the same.
#[must_use]
pub(crate) fn own(name: &str) -> String {
    name_in(name, id())
}

/// `name` for the profile `id`.
pub(crate) fn name_in(name: &str, id: Option<&str>) -> String {
    match id {
        Some(id) => format!("{name} profile-{id}"),
        None => name.to_owned(),
    }
}

/// Deletes the passwords of the connections of the profile `id`, which is deleted.
///
/// # Errors
///
/// When Credential Manager can't list or delete them.
pub fn forget_secrets(id: &str) -> std::io::Result<()> {
    crate::remote::secrets::forget(id).map_err(std::io::Error::other)
}

/// The data folder of the profile `id` in the app's data folder `data`.
#[must_use]
pub fn folder_in(data: &Path, id: Option<&str>) -> PathBuf {
    match id {
        Some(id) => data.join(FOLDER).join(id),
        None => data.to_path_buf(),
    }
}

/// A profile for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::cell::Cell;

    thread_local! {
        static AS: Cell<Option<&'static str>> = const { Cell::new(None) };
    }

    pub(super) fn current() -> Option<&'static str> {
        AS.with(Cell::get)
    }

    /// Ends the profile when it goes.
    #[derive(Debug)]
    pub struct Pretended(());

    /// The calling thread is of the profile `id` until the guard drops.
    #[must_use]
    pub fn as_profile(id: &'static str) -> Pretended {
        AS.with(|now| now.set(Some(id)));
        Pretended(())
    }

    impl Drop for Pretended {
        fn drop(&mut self) {
            AS.with(|now| now.set(None));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::PathResolver;

    fn args(all: &[&str]) -> Vec<OsString> {
        all.iter().map(OsString::from).collect()
    }

    #[test]
    fn an_id_is_nothing_that_leads_out_of_the_folder() {
        for good in ["a", "7f3c", "0123456789abcdef0123456789abcdef"] {
            assert!(is_id(good), "{good}");
        }
        for bad in [
            "",
            "..",
            "a\\b",
            "a/b",
            "a b",
            "C:",
            "Work",
            "0123456789abcdef0123456789abcdef0",
            "ä",
        ] {
            assert!(!is_id(bad), "{bad}");
            assert_eq!(
                named_by(Some(OsStr::new(&format!("{OPTION}{bad}")))),
                Some(Named::First),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_profile_is_the_first_argument_and_no_folder_to_open() {
        let line = args(&["--profile=ab1", "C:\\x"]);
        assert_eq!(
            named_by(line.first().map(OsString::as_os_str)),
            Some(Named::Other("ab1".into()))
        );
        assert_eq!(without(line.into_iter()).collect::<Vec<_>>(), args(&["C:\\x"]));
        let line = args(&["C:\\x", "--profile=ab1"]);
        assert_eq!(named_by(line.first().map(OsString::as_os_str)), None);
        assert_eq!(without(line.clone().into_iter()).collect::<Vec<_>>(), line);
        assert_eq!(argument(Some("ab1")), "--profile=ab1");
        assert_eq!(named_by(Some(OsStr::new(&argument(None)))), Some(Named::First));
    }

    #[test]
    fn a_profile_keeps_everything_but_the_tools_in_a_folder_of_its_own() {
        let first = (
            PathResolver.app_data_dir().unwrap(),
            PathResolver.app_local_data_dir().unwrap(),
        );
        let temp = PathResolver.temp_dir();
        let profile = testing::as_profile("ab1");
        assert_eq!(
            PathResolver.app_data_dir().unwrap(),
            first.0.join("profiles").join("ab1")
        );
        assert_eq!(
            PathResolver.app_local_data_dir().unwrap(),
            first.1.join("profiles").join("ab1")
        );
        assert_eq!(PathResolver.shared_data_dir().unwrap(), first.0);
        assert_eq!(PathResolver.shared_local_data_dir().unwrap(), first.1);
        assert_ne!(
            PathResolver.temp_dir(),
            temp,
            "one would clear away what the other unpacked"
        );
        drop(profile);
        assert_eq!(PathResolver.app_data_dir().unwrap(), first.0);
    }
}
