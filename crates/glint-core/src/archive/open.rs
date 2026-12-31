//! Archives read into memory once and kept while they're in use, the place a path names in one, and the progress of
//! a first read.

use super::copies::{Purpose, copy_of, head_of};
use super::locate::locate;
use super::passwords::Kept;
use super::read::{ItemIndex, Source};
use super::tree::{ROOT, Tree};
use super::{CACHE_NODES, Failure, Format, Opened, Spot, Unreadable, guarded, parts, state, stream};
use crate::fsx::{self, ms_since};
use glint_model::archives::split_name;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::Instant;

/// The archive at `path` (lowercase key `key`), from memory when it was read before and its archive
/// file hasn't changed since; otherwise read from the file `file()` gives. `protected` says whether
/// that is a file in another archive that only a password opens. Also says whether it was in memory.
///
/// # Errors
///
/// When the archive can't be copied out by `file` or read.
fn opened(
    path: &str,
    outer: &str,
    stamp: (u64, i64),
    format: Format,
    protected: bool,
    file: impl FnOnce() -> Result<PathBuf, Failure>,
) -> Result<(Arc<Opened>, bool), Failure> {
    let key = path.to_lowercase();
    let in_memory = || {
        let mut state = state();
        let at = state.opened.iter().position(|o| o.path.to_lowercase() == key)?;
        let found = state.opened.remove(at);
        (found.stamp == stamp).then(|| {
            state.opened.push(found.clone());
            found
        })
    };
    if let Some(found) = in_memory() {
        return Ok((found, true));
    }
    // One read at a time: whoever waited finds it in memory.
    let lock = state().loading.entry(key.clone()).or_default().clone();
    let loading = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let done_loading = || {
        drop(loading);
        let mut state = state();
        if Arc::strong_count(&lock) <= 2 {
            state.loading.remove(&key);
        }
    };
    if let Some(found) = in_memory() {
        done_loading();
        return Ok((found, true));
    }
    let started = Instant::now();
    let passwords = state().passwords_over(&key);
    let password = passwords
        .iter()
        .find(|(archive, _)| *archive == key)
        .map(|(_, kept)| kept);
    let read = file().and_then(|file| {
        let size = std::fs::metadata(&file).map_or(0, |m| m.len());
        let scan = Arc::new(stream::Scan::new(size));
        state().scans.insert(key.clone(), (path.to_string(), scan.clone()));
        let read = guarded(|| Source::open(&file, format, &scan, password))
            .map_err(|e| match e {
                Failure::Damaged(_) => parts::fault(&file).map_or(e, Failure::Unreadable),
                e => e,
            })
            .map_err(|e| e.of_archive(path));
        state().scans.remove(&key);
        read.map(|read| (file, read))
    });
    #[cfg(test)]
    if let Some(meanwhile) = ONCE_READ.take() {
        meanwhile();
    }
    let (file, (source, items, format)) = match read {
        Ok(read) => read,
        Err(e) => {
            done_loading();
            return Err(e);
        }
    };
    let tree = Tree::build_with(&items, matches!(source, Source::Stream(_)));
    let lost = tree.lost.iter().filter_map(|(item, why)| {
        let item = items.get(usize::try_from(*item).ok()?)?;
        Some((item.path.clone(), Failure::Unreadable(why.clone())))
    });
    let left_out = lost.chain(source.left_out()).collect();
    let opened = Arc::new(Opened {
        path: path.to_string(),
        outer: outer.to_string(),
        stamp,
        protected,
        file,
        format,
        source,
        tree,
        left_out,
        read_ms: ms_since(started),
        blocks: std::sync::OnceLock::new(),
    });
    {
        let mut state = state();
        state.opened.retain(|o| o.path.to_lowercase() != key);
        // Forgotten meanwhile, a password would never be forgotten again with what it has opened.
        if same_passwords(&passwords, &state.passwords_over(&key)) {
            state.opened.push(opened.clone());
        }
        // Within the budget, keeping the newest (this one) whatever its size.
        let mut kept = 0;
        let mut keep_from = state.opened.len();
        for (i, o) in state.opened.iter().enumerate().rev() {
            kept += o.tree.len();
            if kept > CACHE_NODES && i + 1 < state.opened.len() {
                break;
            }
            keep_from = i;
        }
        state.opened.drain(..keep_from);
    }
    done_loading();
    Ok((opened, false))
}

/// Whether the passwords that are `now` kept are those that `were`.
fn same_passwords(were: &[(String, Arc<Kept>)], now: &[(String, Arc<Kept>)]) -> bool {
    were.len() == now.len() && were.iter().zip(now).all(|(a, b)| a.0 == b.0 && Arc::ptr_eq(&a.1, &b.1))
}

#[cfg(test)]
thread_local! {
    /// Tests: what happens once the next archive is read, and before anybody has it.
    pub(super) static ONCE_READ: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

/// The size and date of the archive file on disk, or of all its parts: a change means reading it again.
///
/// # Errors
///
/// `Failure::NotFound` when `outer` isn't a file.
pub(super) fn stamp_of(outer: &str) -> Result<(u64, i64), Failure> {
    let path = Path::new(outer);
    if let Some(all) = parts::stamp(path) {
        return Ok(all);
    }
    fsx::stat(path)
        .filter(|e| !e.dir)
        .map(|e| (e.size, e.modified))
        .ok_or(Failure::NotFound)
}

/// The size and date that the archive file `outer` had when it was read, if it is still known.
pub(super) fn read_stamp(outer: &str) -> Option<(u64, i64)> {
    let key = outer.to_lowercase();
    let state = state();
    let found = state.opened.iter().find(|opened| opened.path.to_lowercase() == key);
    found.map(|opened| opened.stamp)
}

/// Where `path` leads in the archive it goes into; None when it doesn't go into one.
pub(super) fn spot(path: &str) -> Option<Result<Spot, Failure>> {
    let found = locate(path)?;
    Some(guarded(|| spot_in(&found.outer, &found.inner, found.format)))
}

/// The place `inner` names in the archive file `outer`, opening the archives on the way.
///
/// # Errors
///
/// When `outer` isn't a file, an archive on the way can't be opened, or `inner` isn't in it.
fn spot_in(outer: &str, inner: &str, format: Format) -> Result<Spot, Failure> {
    let stamp = stamp_of(outer)?;
    let (mut archive, mut cached) = opened(outer, outer, stamp, format, false, || Ok(PathBuf::from(outer)))?;
    let mut read_ms = if cached { 0.0 } else { archive.read_ms };
    let mut node = ROOT;
    for part in inner.split('\\').filter(|p| !p.is_empty()) {
        if !archive.tree.node(node).dir {
            let (inside, was_cached) = enter(&archive, node)?;
            if !was_cached {
                read_ms += inside.read_ms;
            }
            cached &= was_cached;
            archive = inside;
            node = ROOT;
        }
        node = archive.tree.child(node, part).ok_or(Failure::NotFound)?;
    }
    Ok(Spot {
        archive,
        node,
        cached,
        read_ms,
    })
}

/// The archive that the file `node` of `parent` is, opened from a temp copy of it: one named like
/// an archive (a .jar too), or one whose first bytes say it's one.
///
/// # Errors
///
/// When the file isn't an archive Glint reads, or can't be copied out and read.
pub(super) fn enter(parent: &Arc<Opened>, node: u32) -> Result<(Arc<Opened>, bool), Failure> {
    let n = parent.tree.node(node);
    if split_name(&n.name).is_some() {
        // Only this one part would be copied out.
        return Err(Failure::Unreadable(Unreadable::PartsInside));
    }
    let format = match Format::claimed(&n.name) {
        Some((format, _)) => format,
        None => head_of(parent, node, 4096)
            .ok()
            .and_then(|(head, _)| Format::detect(&head))
            .ok_or(Failure::NotAFolder)?,
    };
    let path = format!("{}\\{}", parent.path, parent.tree.path_of(node));
    let protected = parent.is_protected(n.item as ItemIndex);
    opened(&path, &parent.outer, parent.stamp, format, protected, || {
        copy_of(parent, node, Purpose::Nested)
    })
}

/// Whether `path` is `key` or inside it. A prefix only counts at a folder boundary, so
/// `c:\a.zip` doesn't match `c:\a.zip2\x`; both are lowercase, and `/` separates too.
pub(super) fn under(path: &str, key: &str) -> bool {
    path == key || path.strip_prefix(key).is_some_and(|rest| rest.starts_with(['\\', '/']))
}

/// How far the first read of an archive has come.
#[derive(Clone, Debug)]
pub struct ReadProgress {
    /// The archive being read.
    pub path: String,
    /// Compressed bytes read so far.
    pub done: u64,
    /// The archive file's size in bytes.
    pub total: u64,
}

/// The first read of the archive `path` goes into, while it runs (a compressed tar is read whole to
/// list it): compressed bytes read of the file's size. None when nothing is being read.
#[must_use]
pub fn archive_progress(path: &str) -> Option<ReadProgress> {
    let path = path.to_lowercase();
    let state = state();
    state
        .scans
        .iter()
        .find(|(key, _)| under(&path, key))
        .map(|(_, (archive, scan))| ReadProgress {
            path: archive.clone(),
            done: scan.done.load(Ordering::Relaxed),
            total: scan.total,
        })
}

/// Stops the first read of the archive `path` goes into (its listing then says "cancelled").
pub fn cancel_archive_read(path: &str) {
    let path = path.to_lowercase();
    for (key, (_, scan)) in &state().scans {
        if under(&path, key) {
            scan.stop.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_matches_an_archive_only_at_a_folder_boundary() {
        let key = "c:\\x\\big.tar.gz";
        let scan = Arc::new(stream::Scan::new(10));
        state()
            .scans
            .insert(key.to_string(), ("C:\\x\\big.tar.gz".to_string(), scan.clone()));
        // Inside the archive, in any case, and with either separator.
        assert!(archive_progress("C:\\x\\big.tar.gz\\inner\\x.txt").is_some());
        assert!(archive_progress("c:\\X\\BIG.TAR.GZ/sub").is_some());
        assert!(archive_progress("c:\\X\\BIG.TAR.GZ").is_some());
        // A different archive whose name begins with the same text.
        assert!(archive_progress("C:\\x\\big.tar.gz2\\x.txt").is_none());
        cancel_archive_read("C:\\x\\big.tar.gz2\\x.txt");
        assert!(!scan.stop.load(Ordering::SeqCst));
        cancel_archive_read("C:\\x\\big.tar.gz/sub");
        assert!(scan.stop.load(Ordering::SeqCst));
        state().scans.remove(key);
    }
}
