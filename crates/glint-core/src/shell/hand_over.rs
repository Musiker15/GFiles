//! Which copies and moves Glint's copy queue does in place of Windows' copy engine: those too big to be done in a
//! moment. The queue copies small files several at a time, says how far it is in Glint's own panel, and can be paused.
//!
//! What the engine does more to than copy stays with it. Only a glance is taken here, at no more than what
//! [`copy_small`](super::copy_small) would copy itself. What it doesn't reach the queue finds as it lists the files,
//! and then has the engine do it.

use super::copy_small::{Left, MOST, is_quick, look_into};
use super::move_by_rename::plain_folder;
use crate::host::async_runtime::spawn_blocking;
use crate::queue::{JobKind, is_limited, is_same, key};
use crate::{archive, fsx, versions};
use glint_model::paths::into_text;
use glint_win::files::ExposedPlaceholders;
use glint_win::volumes::keeps_named_streams;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf, Prefix};

/// Whether the copy queue does the copy or move of `sources` into `dest` in place of Windows' copy engine.
pub async fn is_for_queue(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> bool {
    spawn_blocking(move || hands_over(kind, &sources, &dest))
        .await
        .unwrap_or(false)
}

/// [`is_for_queue`], once it is off the window's thread.
fn hands_over(kind: JobKind, sources: &[PathBuf], dest: &Path) -> bool {
    // A share is signed in to before it can be looked at. One that can't be is the engine's to tell of.
    let texts: Vec<String> = sources.iter().map(into_text).chain([into_text(dest)]).collect();
    if crate::remote::smb::ensure_all(texts.iter().map(String::as_str)).is_err() {
        return false;
    }
    if texts
        .iter()
        .any(|path| archive::is_inside(path) || archive::is_read_only(path) || versions::is_shadow(path))
    {
        return false;
    }
    // Cloud files are known by their placeholders, which Windows hides from a thread that doesn't ask.
    let _exposed = ExposedPlaceholders::on_this_thread();
    let Ok(real_dest) = std::fs::canonicalize(dest) else {
        return false;
    };
    // On its own drive an item only takes a new path.
    let stays = || sources.iter().all(|source| on_one_drive(source, dest));
    if !plain_folder(dest) || (kind == JobKind::Move && stays()) {
        return false;
    }
    // A stick or a server may keep less of a file than its contents, and Windows asks before a move leaves the rest
    // behind for good.
    if kind == JobKind::Move && !keeps_streams(dest) {
        return false;
    }
    // Whether the quick way copies all of it.
    let mut quick = kind == JobKind::Copy && !is_limited() && drive_of(dest).is_some_and(is_quick);
    let (mut names, mut room) = (HashSet::new(), MOST);
    let mut parents = HashSet::new();
    for source in sources {
        // Into the folder it is in, by another path, Windows gives a copy a name of its own and moves nothing.
        if source
            .parent()
            .is_some_and(|parent| parents.insert(parent) && is_same(parent, dest))
        {
            return false;
        }
        let (Some(name), Ok(real)) = (source.file_name(), std::fs::canonicalize(source)) else {
            return false;
        };
        let to = dest.join(name);
        if real_dest.starts_with(real) {
            return false;
        }
        quick = quick && drive_of(source).is_some_and(is_quick) && names.insert(key(&to)) && fsx::stat(&to).is_none();
        match look_into(source, to, &mut room) {
            Ok(_) => {}
            Err(Left::Big) => quick = false,
            Err(Left::Special) => return false,
        }
    }
    !quick
}

/// The root of the drive with a letter that `path` is on.
fn drive_of(path: &Path) -> Option<&Path> {
    matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        .then(|| path.ancestors().last())
        .flatten()
}

/// Whether the drive or share that `folder` is on keeps a file's streams, as NTFS does and FAT doesn't.
fn keeps_streams(folder: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_BACKUP_SEMANTICS;
    let open = std::fs::File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(folder);
    open.is_ok_and(|folder| keeps_named_streams(&folder).unwrap_or(false))
}

/// Whether both paths start with one drive or share, within which an item is moved by a rename.
fn on_one_drive(a: &Path, b: &Path) -> bool {
    a.components()
        .next()
        .zip(b.components().next())
        .is_some_and(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::entries::attr::{READONLY, SYSTEM};
    use glint_win::files::{make_junction, set_attributes};
    use std::fs::{self, File};

    /// A folder with a `from` and a `to` in it. `None` where the temp folder is on no SSD, whose copies are all the
    /// queue's.
    fn from_and_to(test: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
        let dir = std::env::temp_dir().join(format!("glint-hand-over-{test}-{}", std::process::id()));
        fsx::tidy(fs::remove_dir_all(&dir));
        for name in ["from", "to"] {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
        // The temp folder may be named by a short path.
        let real = fs::canonicalize(&dir).unwrap();
        let dir = PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\"));
        if !drive_of(&dir).is_some_and(is_quick) {
            eprintln!("skipped: {} is on no SSD", dir.display());
            return None;
        }
        Some((dir.join("from"), dir.join("to"), dir))
    }

    fn copies(sources: &[&Path], dest: &Path) -> bool {
        let sources: Vec<PathBuf> = sources.iter().map(|source| source.to_path_buf()).collect();
        hands_over(JobKind::Copy, &sources, dest)
    }

    #[test]
    fn what_is_big_or_has_a_name_that_is_taken_is_the_queues() {
        let Some((from, to, dir)) = from_and_to("big") else {
            return;
        };
        let (small, big, folder) = (from.join("small"), from.join("big"), from.join("folder"));
        fs::write(&small, "small").unwrap();
        File::create(&big).unwrap().set_len(MOST.bytes + 1).unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a"), "a").unwrap();
        assert!(!copies(&[&small, &folder], &to), "done in a moment");
        assert!(copies(&[&big], &to));
        assert!(copies(&[&small, &big], &to), "with a small one too");
        for name in ["small", "folder"] {
            fs::write(to.join(name), "there").unwrap();
        }
        assert!(copies(&[&small], &to));
        assert!(copies(&[&folder], &to));
        // Within a drive nothing is copied to move it.
        assert!(!hands_over(JobKind::Move, &[big], &to));
        fsx::tidy(fs::remove_dir_all(dir));
    }

    #[test]
    fn what_windows_does_more_to_than_copy_stays_with_it() {
        let Some((from, to, dir)) = from_and_to("special") else {
            return;
        };
        let big = from.join("big");
        File::create(&big).unwrap().set_len(MOST.bytes + 1).unwrap();
        assert!(copies(&[&big], &to));
        // A link in a folder, a system file, a folder with settings of its own, and one that isn't there.
        let linked = from.join("linked");
        fs::create_dir(&linked).unwrap();
        make_junction(&linked.join("link"), &to).unwrap();
        let system = from.join("system");
        fs::write(&system, "x").unwrap();
        set_attributes(&system, SYSTEM).unwrap();
        let documents = from.join("documents");
        fs::create_dir(&documents).unwrap();
        set_attributes(&documents, READONLY).unwrap();
        for special in [&linked, &system, &documents, &from.join("gone")] {
            assert!(!copies(&[&big, special], &to), "{special:?}");
        }
        // Into itself, through a link, and into nothing.
        assert!(!copies(&[&from], &linked));
        assert!(!copies(&[&big], &linked.join("link")));
        assert!(!copies(&[&big], &to.join("gone")));
        fsx::tidy(fs::remove_dir(linked.join("link")));
        fsx::tidy(set_attributes(&documents, 0));
        fsx::tidy(fs::remove_dir_all(dir));
    }

    /// Its own folder by another path is no other folder: Windows names such a copy, and moves nothing.
    #[test]
    fn a_folder_by_another_path_is_windows() {
        let Some((from, _, dir)) = from_and_to("itself") else {
            return;
        };
        let big = from.join("big");
        File::create(&big).unwrap().set_len(MOST.bytes + 1).unwrap();
        let link = dir.join("link");
        make_junction(&link, &from).unwrap();
        let verbatim = fs::canonicalize(&from).unwrap();
        for kind in [JobKind::Copy, JobKind::Move] {
            assert!(!hands_over(kind, &[link.join("big")], &from));
            assert!(!hands_over(kind, &[verbatim.join("big")], &from));
        }
        assert!(keeps_streams(&dir), "NTFS and ReFS do");
        assert!(!keeps_streams(&dir.join("gone")), "Windows asks where nobody knows");
        fsx::tidy(fs::remove_dir(link));
        fsx::tidy(fs::remove_dir_all(dir));
    }

    #[test]
    fn one_drive_or_share_is_known_by_how_a_path_starts() {
        let one = |a: &str, b: &str| on_one_drive(Path::new(a), Path::new(b));
        assert!(one(r"C:\a", r"c:\b\c"));
        assert!(!one(r"C:\a", r"D:\a"));
        assert!(one(r"\\nas\films\a", r"\\NAS\Films\b"));
        assert!(!one(r"\\nas\films\a", r"\\nas\music\b"));
    }
}
