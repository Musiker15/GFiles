//! A name that's taken where a file goes. The job asks what to do, and Keep both and Replace act on the answer.

use super::{Answer, Job, JobState, tell};
use glint_model::paths::into_text;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::PoisonError;
use std::time::Duration;

/// "name (2).ext" and on: the first that the disk doesn't hold and that isn't `planned` (the names this job has handed
/// out, as `key` makes them). None when every numbered name is taken.
pub(crate) fn free_name(path: &Path, planned: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return None;
    };
    (2..10_000)
        .map(|n| parent.join(crate::fsx::numbered(name, crate::fsx::NewItem::File, n)))
        .find(|p| !p.exists() && !planned(&key(p)))
}

/// A path as the job compares names: lowercased, since Windows compares them without case.
pub(crate) fn key(path: &Path) -> String {
    into_text(path).to_lowercase()
}

/// Whether the file at `from` was changed later than the one at `to`. Two of one size count as equally old within the
/// two seconds that FAT rounds a date to. False when Windows can't say, which leaves the file there.
pub(super) fn is_newer(from: &Path, to: &Path) -> bool {
    const ROUNDED: Duration = Duration::from_secs(2);
    let found = |path: &Path| {
        let found = std::fs::symlink_metadata(path).ok()?;
        Some((found.modified().ok()?, found.len()))
    };
    let (Some((from, size)), Some((to, size_there))) = (found(from), found(to)) else {
        return false;
    };
    from.duration_since(to)
        .is_ok_and(|later| later > ROUNDED || (!later.is_zero() && size != size_there))
}

/// Whether both paths lead to one file or folder, however they are written: through a drive that stands for a folder, a
/// share under another name, or a junction. A link and what it points at count as one, as putting either in the place of
/// the other would lose what they lead to. A server may have two shares with one file in them and not say so: a move asks
/// [`number`] too, before it deletes anything.
pub(crate) fn is_same(a: &Path, b: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};
    let identity = |path: &Path, flags: u32| {
        let open = std::fs::File::options()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | flags)
            .open(path)
            .ok()?;
        // A file system without such numbers says 0.
        glint_win::files::identity(&open)
            .ok()
            .filter(|found| found.file_index != 0)
    };
    let one = |flags| identity(a, flags).zip(identity(b, flags)).is_some_and(|(a, b)| a == b);
    let link = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink());
    // Two links to one place are two items all the same.
    if link(a) && link(b) {
        return one(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        let on_drive = |path: &Path| matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_)));
        // On this PC's drives a file has one such path. A drive cloned from another has its numbers too.
        if key(&a) == key(&b) || (on_drive(&a) && on_drive(&b)) {
            return key(&a) == key(&b);
        }
    }
    one(0)
}

/// The number that the file system has for the file at `path`, or for the link that is there. Another file that takes its
/// name has another one. `None` when it doesn't say.
pub(super) fn number(path: &Path) -> Option<u64> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT};
    let open = std::fs::File::options()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let found = glint_win::files::identity(&open).ok()?;
    (found.file_index != 0).then_some(found.file_index)
}

/// Clears the read-only attribute of `path`, leaving the others.
pub(crate) fn clear_read_only(path: &Path) {
    clear(path, glint_model::entries::attr::READONLY);
}

/// Clears those of `unwanted` that are among the attributes of `path`, leaving the others.
pub(super) fn clear(path: &Path, unwanted: u32) {
    use std::os::windows::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else { return };
    let attributes = meta.file_attributes();
    if attributes & unwanted != 0 {
        crate::fsx::unreported(
            glint_win::files::set_attributes(path, attributes & !unwanted),
            crate::fsx::Unreported::NextStepReports,
        );
    }
}

/// What to do with a name taken, and whether that was asked now. Else it is the answer for the rest, or `known`. None
/// when the job is cancelled.
pub(super) fn ask(job: &Job, path: &Path, known: Option<Answer>) -> Option<(Answer, bool)> {
    let always = *job.always.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(answer) = always.or(known) {
        return Some((answer, false));
    }
    job.steer(|control| control.answer = None);
    job.set(|v| {
        v.state = JobState::Asking;
        v.conflict = Some(into_text(path));
    });
    tell(true);
    let answer = job.answer()?;
    job.set(|v| {
        v.state = JobState::Copying;
        v.conflict = None;
    });
    Some((answer, true))
}
