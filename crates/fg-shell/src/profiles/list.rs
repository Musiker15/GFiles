//! The profiles there are, in `profiles.json` in the folder that all of them share. Every process reads it again before it
//! shows or changes it, as another one may have changed it.

use glint_core::host::PathResolver;
use glint_core::profile::{self, Named};
use glint_explorer::persistence::write_atomic;
use glint_win::sync::NamedMutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const FILE: &str = "profiles.json";
/// The longest name.
pub(crate) const LONGEST: usize = 40;
/// Who changes the file holds this name, so that two at once don't undo each other's change.
const CHANGING: &str = r"Local\GFiles.Profiles";
/// How long someone else's change is waited for.
const PATIENCE: Duration = Duration::from_secs(2);

/// A profile beside the first one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Profile {
    /// Its folder's name.
    pub(crate) id: String,
    pub(crate) name: String,
}

/// All of them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct List {
    /// What the first one is called, once it was given a name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) first: Option<String>,
    /// The one whose window was in front last. None is the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last: Option<String>,
    pub(crate) profiles: Vec<Profile>,
}

/// Whose name is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Whose<'a> {
    /// One that is about to be made.
    New,
    /// The first one.
    First,
    /// The one with this id.
    Of(&'a str),
}

impl<'a> Whose<'a> {
    /// The profile `id`, where none is the first one.
    pub(crate) fn of(id: Option<&'a str>) -> Self {
        id.map_or(Self::First, Self::Of)
    }
}

/// Why a name can't be a profile's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Empty,
    Taken,
}

impl List {
    /// Whether the profile `id` is there. The first one always is.
    pub(crate) fn has(&self, id: Option<&str>) -> bool {
        id.is_none_or(|id| self.profiles.iter().any(|one| one.id == id))
    }

    /// The name of the profile `id`, with `first` for the first one while it has none.
    pub(crate) fn name(&self, id: Option<&str>, first: &str) -> String {
        match id {
            None => self.first.clone().unwrap_or_else(|| first.to_owned()),
            Some(id) => self
                .profiles
                .iter()
                .find(|one| one.id == id)
                .map_or_else(|| first.to_owned(), |one| one.name.clone()),
        }
    }

    /// Every profile with its name, the first one first.
    pub(crate) fn all(&self, first: &str) -> Vec<(Option<String>, String)> {
        let others = self.profiles.iter().map(|one| (Some(one.id.clone()), one.name.clone()));
        std::iter::once((None, self.name(None, first))).chain(others).collect()
    }

    /// `name` as the profile `whose` can have it: not one that another has.
    ///
    /// # Errors
    ///
    /// Why it can't.
    pub(crate) fn checked(&self, name: &str, whose: Whose<'_>, first: &str) -> Result<String, Refused> {
        let name: String = name.trim().chars().take(LONGEST).collect();
        let name = name.trim_end().to_owned();
        if name.is_empty() {
            return Err(Refused::Empty);
        }
        let taken = self
            .all(first)
            .iter()
            .any(|(id, other)| Whose::of(id.as_deref()) != whose && other.to_lowercase() == name.to_lowercase());
        if taken { Err(Refused::Taken) } else { Ok(name) }
    }

    /// The profile that a start without one takes: the last one used, if it is still there.
    fn of_start(self) -> Option<String> {
        let last = self.last.clone();
        last.filter(|id| profile::is_id(id) && self.has(Some(id)))
    }
}

/// The argument for a start without a window.
const IN_TRAY: &str = "--tray";

/// The file in the folder `data`.
fn file_in(data: &Path) -> PathBuf {
    data.join(FILE)
}

/// The list in the folder `data`. Without one there is only the first profile.
///
/// # Errors
///
/// When the file is there and can't be read, or is no list.
pub(crate) fn read_in(data: &Path) -> io::Result<List> {
    match fs::read(file_in(data)) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(List::default()),
        Err(error) => Err(error),
    }
}

/// Holds [`CHANGING`] until it is dropped. After [`PATIENCE`] it goes on without: whoever had it hangs.
fn hold() -> Option<NamedMutex> {
    let begin = Instant::now();
    loop {
        let name = NamedMutex::create(CHANGING).ok()?;
        if !name.existed() || begin.elapsed() > PATIENCE {
            return Some(name);
        }
        drop(name);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Changes the list in the folder `data` with `change`, and says how it is now.
///
/// # Errors
///
/// When it can't be read or written. It then stays as it was.
pub(crate) fn change_in(data: &Path, change: impl FnOnce(&mut List)) -> io::Result<List> {
    let _held = hold();
    let was = read_in(data)?;
    let mut now = was.clone();
    change(&mut now);
    if now != was {
        let text = serde_json::to_vec_pretty(&now).map_err(io::Error::other)?;
        write_atomic(&file_in(data), &text).map_err(io::Error::other)?;
    }
    Ok(now)
}

/// The folder that all profiles share.
///
/// # Errors
///
/// When Windows doesn't say where it is.
pub(crate) fn shared() -> io::Result<PathBuf> {
    PathResolver.shared_data_dir().map_err(io::Error::other)
}

/// An id that no profile in `list` has.
pub(crate) fn new_id(list: &List) -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let mut id = now;
    while list.has(Some(&format!("{id:x}"))) {
        id += 1;
    }
    format!("{id:x}")
}

/// The profile for a start whose command line begins with `first`. A profile that is gone gives way to the first one.
#[must_use]
pub fn of_start(first: Option<&OsStr>) -> Option<String> {
    chosen(first, shared().and_then(|data| read_in(&data)))
}

/// [`of_start`] with this `list`.
fn chosen(first: Option<&OsStr>, list: io::Result<List>) -> Option<String> {
    // Windows starts it so at sign-in, which the first one alone decides.
    if first.is_some_and(|first| first == IN_TRAY) {
        return None;
    }
    match (profile::named_by(first), list) {
        (Some(Named::Other(id)), Ok(list)) => list.has(Some(&id)).then_some(id),
        // A list that can't be read now still has the profile that another one of its windows names.
        (Some(Named::Other(id)), Err(_)) => Some(id),
        (None, Ok(list)) => list.of_start(),
        (Some(Named::First), _) | (None, Err(_)) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> List {
        List {
            profiles: vec![Profile {
                id: "a1".into(),
                name: "Work".into(),
            }],
            ..List::default()
        }
    }

    #[test]
    fn no_two_have_the_same_name() {
        let list = work();
        assert_eq!(list.checked("work ", Whose::New, "Standard"), Err(Refused::Taken));
        assert_eq!(list.checked("STANDARD", Whose::New, "Standard"), Err(Refused::Taken));
        assert_eq!(list.checked("  ", Whose::New, "Standard"), Err(Refused::Empty));
        assert_eq!(list.checked(" Home ", Whose::New, "Standard"), Ok("Home".into()));
        // Its own name can be written in another way.
        assert_eq!(list.checked("WORK", Whose::Of("a1"), "Standard"), Ok("WORK".into()));
        assert_eq!(list.checked("Work", Whose::First, "Standard"), Err(Refused::Taken));
        let long = "a".repeat(LONGEST + 5);
        assert_eq!(list.checked(&long, Whose::New, "Standard"), Ok("a".repeat(LONGEST)));
    }

    #[test]
    fn a_start_without_a_name_takes_the_one_used_last_while_it_is_there() {
        let last = |id: &str| List {
            last: Some(id.into()),
            ..work()
        };
        assert_eq!(work().of_start(), None);
        assert_eq!(last("a1").of_start(), Some("a1".into()));
        // Windows' start at sign-in is the first one's.
        let start = |arg: &str| chosen(Some(OsStr::new(arg)), Ok(last("a1")));
        assert_eq!(start("this-pc:"), Some("a1".into()));
        assert_eq!(start("--tray"), None);
        assert_eq!(start("--profile="), None);
        assert_eq!(last("b2").of_start(), None, "it was deleted");
    }

    #[test]
    fn a_change_is_read_by_the_next_one_and_a_broken_file_is_left_alone() {
        let data = std::env::temp_dir().join(format!("fg-profiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data).expect("a folder");
        assert_eq!(read_in(&data).expect("none yet"), List::default());
        change_in(&data, |list| list.profiles = work().profiles).expect("it is written");
        let both = change_in(&data, |list| list.last = Some("a1".into())).expect("it is written");
        assert_eq!(both.profiles, work().profiles);
        assert_eq!(read_in(&data).expect("read"), both);
        assert!(new_id(&both) != "a1" && profile::is_id(&new_id(&both)));

        fs::write(file_in(&data), "[").expect("a broken one");
        assert!(change_in(&data, |list| list.last = None).is_err());
        assert_eq!(fs::read_to_string(file_in(&data)).expect("read"), "[");
        let _ = fs::remove_dir_all(&data);
    }
}
