//! Folders that no rules are for.

use glint_core::cleanup::LOCKED_FOLDERS_HOLD;
use glint_core::fsx::in_locked_folder;
use glint_win::shell::KnownFolder;
use std::env;
use std::path::{Component, Path, PathBuf};

/// Why a folder can't have rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is a whole drive, or all that a server shares under one name.
    Drive,
    /// It is Windows' or the programs', or such a folder is in it.
    System,
    /// It is the folder of someone's account, or has those in it.
    Profile,
    /// It has a password.
    Locked,
}

/// Why `folder` can't have rules. `None` when it can.
#[must_use]
pub fn refused(folder: &Path) -> Option<Refused> {
    if !is_whole(folder) {
        return Some(Refused::Drive);
    }
    all_ways(folder).iter().find_map(|folder| {
        if has_password(folder) {
            return Some(Refused::Locked);
        }
        refused_among(folder, &system(), &profiles())
    })
}

/// Why no file may go into `folder` by a rule: Windows' and the programs' folders take none, and none with a password.
/// What a rule put there would keep its name in GFiles' list of what was done, and once the folder is closed its place
/// is that of an ordinary one.
#[must_use]
pub fn refused_target(folder: &Path) -> Option<Refused> {
    if !is_whole(folder) {
        return Some(Refused::Drive);
    }
    let system = system();
    all_ways(folder).iter().find_map(|folder| {
        if has_password(folder) {
            return Some(Refused::Locked);
        }
        system.iter().any(|own| is_in(folder, own)).then_some(Refused::System)
    })
}

/// Whether `folder` says by itself where it is, wherever GFiles was started, and doesn't go up again on its way.
fn is_whole(folder: &Path) -> bool {
    folder.is_absolute() && !folder.components().any(|part| part == Component::ParentDir)
}

/// Whether `folder` is an open folder with a password, one that is closed, or in one of them.
fn has_password(folder: &Path) -> bool {
    in_locked_folder(folder) || folder.ancestors().any(is_locked)
}

/// [`refused`] where `system` are Windows' and the programs' folders and `profiles` the accounts'.
pub(crate) fn refused_among(folder: &Path, system: &[PathBuf], profiles: &[PathBuf]) -> Option<Refused> {
    if folder.parent().is_none() {
        Some(Refused::Drive)
    } else if system.iter().any(|own| is_in(folder, own) || is_in(own, folder)) {
        Some(Refused::System)
    } else if profiles.iter().any(|own| is_in(own, folder)) {
        Some(Refused::Profile)
    } else {
        None
    }
}

/// Whether `folder` is `other` or in it, however the two are spelled.
pub(crate) fn is_in(folder: &Path, other: &Path) -> bool {
    lower(folder).starts_with(lower(other))
}

/// A path that isn't valid Unicode stays as it is.
fn lower(path: &Path) -> PathBuf {
    path.to_str()
        .map_or_else(|| path.to_path_buf(), |path| path.to_lowercase().into())
}

/// Whether `folder` itself has a password.
pub(crate) fn is_locked(folder: &Path) -> bool {
    LOCKED_FOLDERS_HOLD.iter().any(|name| folder.join(name).is_file())
}

/// `folder` as it is given, and where that leads: it can be behind a link.
fn all_ways(folder: &Path) -> Vec<PathBuf> {
    vec![folder.to_path_buf(), real(folder)]
}

/// Where `folder` leads through links and drives that stand for a folder. Itself when Windows doesn't say.
pub(crate) fn real(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).map_or_else(|_| folder.to_path_buf(), plain)
}

/// `path` as it is written, without the `\\?\` that Windows gives an exact one.
fn plain(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else { return path };
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}").into(),
        (_, Some(local)) => local.into(),
        _ => path,
    }
}

fn system() -> Vec<PathBuf> {
    [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
    ]
    .iter()
    .filter_map(env::var_os)
    .map(PathBuf::from)
    .filter(|folder| folder.is_absolute())
    .collect()
}

fn profiles() -> Vec<PathBuf> {
    let own = KnownFolder::Profile.path().ok();
    own.into_iter()
        .chain(env::var_os("USERPROFILE").map(PathBuf::from))
        .filter(|folder| folder.is_absolute())
        .collect()
}

/// Whether the two are one place, however they are spelled.
pub(crate) fn is_same(one: &Path, other: &Path) -> bool {
    is_in(one, other) && is_in(other, one)
}
