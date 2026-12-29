//! Unpacking a selection of files, on as many threads as the archive and the drives it is between allow. A zip, and a 7z
//! whose files aren't all in one block, is unpacked in shares, several at once. Anything else is read from its start to
//! its end by one thread, which hands small files to others to write: making a file takes longer than what is in it.

use super::extract::{Entry, read_failure, write_entry};
use super::parallel::cores;
use super::read::{ItemIndex, Share};
use super::{Bomb, Damage, Failure, Opened, StageProgress, guarded};
use crate::host::ipc::Channel;
use crate::marks::caps::keeps_streams;
use crate::queue::{drives_of, slowest};
use crate::xray::DownloadMark;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The biggest file that is unpacked into memory for another thread to write.
const SMALL: u64 = 1 << 20;
/// How many of them wait to be written at most.
const WAITING: usize = 64;
/// Fewer files than this aren't worth asking the drives what suits them.
const FEW: usize = 8;

/// One file to extract: where it is and where it goes.
pub(super) struct Job {
    pub(super) archive: Arc<Opened>,
    pub(super) node: u32,
    pub(super) dest: PathBuf,
    /// Its path as the UI writes it, for what's reported.
    pub(super) path: String,
}

/// The bytes to decompress for `jobs`: in a solid 7z block, what's read through to reach a file too.
pub(super) fn work_of(jobs: &[Job]) -> u64 {
    let mut reach: HashMap<(String, usize), u64> = HashMap::new();
    let mut total = 0u64;
    for job in jobs {
        let n = job.archive.tree.node(job.node);
        let item = n.item as ItemIndex;
        match job.archive.source.block_of(item) {
            Some(b) => {
                let end = job.archive.source.cost(item, n.size);
                let at = reach.entry((job.archive.path.to_lowercase(), b)).or_default();
                *at = (*at).max(end);
            }
            None => total = total.saturating_add(n.size),
        }
    }
    total.saturating_add(reach.values().fold(0u64, |sum, &n| sum.saturating_add(n)))
}

/// How far an extraction is, told by every thread at work on it, and its Cancel.
struct Ticker<'a> {
    done: AtomicU64,
    total: u64,
    told: Mutex<Instant>,
    cancel: &'a AtomicBool,
    progress: &'a Channel<StageProgress>,
}

impl Ticker<'_> {
    /// Counts `n` more bytes. False once the tab has cancelled.
    fn tick(&self, n: u64) -> bool {
        self.done.fetch_add(n, Relaxed);
        // Whoever finds another thread telling has nothing to add.
        if let Ok(mut told) = self.told.try_lock()
            && told.elapsed() >= Duration::from_millis(100)
        {
            *told = Instant::now();
            let _ = self.progress.send(StageProgress {
                done: self.done.load(Relaxed).min(self.total),
                total: self.total,
            });
        }
        !self.cancelled()
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
}

/// What is unpacked of one archive.
struct Unpacking<'a> {
    archive: &'a Opened,
    jobs: HashMap<ItemIndex, &'a Job>,
    ticker: &'a Ticker<'a>,
    /// The archive's own mark, where the drive keeps one.
    mark: Option<DownloadMark>,
    /// The files that couldn't be had, with why.
    failed: Mutex<Vec<(ItemIndex, Failure)>>,
}

impl Unpacking<'_> {
    fn failed(&self) -> MutexGuard<'_, Vec<(ItemIndex, Failure)>> {
        self.failed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes what `reader` gives as the file `job` asks for. False once the tab has cancelled.
    fn write(&self, item: ItemIndex, job: &Job, reader: &mut dyn Read) -> bool {
        let n = self.archive.tree.node(job.node);
        let entry = Entry {
            size: Some(n.size),
            modified: n.modified,
            mark: self.mark.as_ref(),
            read_only: false,
        };
        match write_entry(reader, &job.dest, entry, &mut |n| self.ticker.tick(n)) {
            Ok(()) => true,
            Err(Failure::Cancelled) => false,
            Err(e) => {
                self.failed().push((item, e));
                true
            }
        }
    }

    /// Unpacks `items` on this thread, giving each to `each`.
    fn read(&self, items: &[ItemIndex], each: &mut dyn FnMut(ItemIndex, &Job, &mut dyn Read) -> bool) {
        let failed = self.archive.source.read_each(
            &self.archive.file,
            items,
            // `read_each` gives only the items asked for, which all have a job.
            &mut |item, reader| self.jobs.get(&item).is_none_or(|job| each(item, job, reader)),
            &mut |n| self.ticker.tick(n),
        );
        self.failed().extend(failed);
    }

    /// Unpacks `shares` on `threads` threads, each writing what it unpacks.
    fn in_shares(&self, shares: Vec<Share>, threads: usize) {
        let shares = Mutex::new(shares.into_iter());
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    let _ = glint_win::thread::below_normal_priority();
                    while !self.ticker.cancelled() {
                        let next = shares.lock().unwrap_or_else(PoisonError::into_inner).next();
                        let Some(share) = next else { return };
                        self.read(&share.items, &mut |item, job, reader| self.write(item, job, reader));
                    }
                });
            }
        });
    }

    /// Unpacks `items` on this thread, which leaves small files to `writers` others to write.
    fn with_writers(&self, items: &[ItemIndex], writers: usize) {
        let (sender, waiting) = sync_channel::<(ItemIndex, Vec<u8>)>(WAITING);
        let waiting: Mutex<Receiver<_>> = Mutex::new(waiting);
        std::thread::scope(|scope| {
            for _ in 0..writers {
                scope.spawn(|| {
                    loop {
                        let next = waiting.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok((item, bytes)) = next else { return };
                        // What still waits after a cancel is taken and dropped, for the thread that reads to go on.
                        if !self.ticker.cancelled()
                            && let Some(job) = self.jobs.get(&item)
                        {
                            // A writer that ends early would leave the thread that reads waiting for it.
                            let wrote = guarded(|| Ok(self.write(item, job, &mut bytes.as_slice())));
                            if let Err(e) = wrote {
                                self.failed().push((item, e));
                            }
                        }
                    }
                });
            }
            // Closed when the archive is read, or its reader panics, so that the writers end.
            let sender = sender;
            self.read(items, &mut |item, job, reader| {
                let size = self.archive.tree.node(job.node).size;
                if size > SMALL {
                    return self.write(item, job, reader);
                }
                match read_small(reader, size) {
                    Ok(bytes) => sender.send((item, bytes)).is_ok() && !self.ticker.cancelled(),
                    Err(e) => {
                        self.failed().push((item, e));
                        true
                    }
                }
            });
        });
    }
}

/// Reads an entry of `size` bytes to its end, where its checksum is checked.
///
/// # Errors
///
/// When it can't be decompressed, or holds more or fewer bytes than the archive says.
fn read_small(reader: &mut dyn Read, size: u64) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    reader.take(size + 1).read_to_end(&mut bytes).map_err(read_failure)?;
    let written = bytes.len() as u64;
    match written.cmp(&size) {
        Ordering::Greater => Err(Failure::Bomb(Bomb::MoreThanSaid)),
        Ordering::Less => Err(Failure::Damaged(Damage::EndsAfter {
            written,
            declared: size,
        })),
        Ordering::Equal => Ok(bytes),
    }
}

/// How many threads unpack at once, of `most` that the drives and the cores allow, when each may take `each` bytes of
/// the `free` memory, of which half is left alone.
fn fitting(most: usize, each: u64, free: u64) -> usize {
    usize::try_from(free / 2 / each.max(1))
        .unwrap_or(most)
        .clamp(1, most.max(1))
}

/// Extracts `jobs` into `folder` archive by archive (a selection can come from search results in nested archives),
/// reports what failed in `missed`, and sends progress against `total` bytes.
///
/// # Errors
///
/// `Failure::Cancelled` when `cancel` is set.
pub(super) fn extract_jobs(
    folder: &Path,
    jobs: &[Job],
    total: u64,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
    missed: &mut Vec<(String, Failure)>,
) -> Result<(), Failure> {
    let _ = progress.send(StageProgress { done: 0, total });
    // Between two files nothing may be open there.
    let _drive = crate::queue::keep_in([folder]);
    let ticker = Ticker {
        done: AtomicU64::new(0),
        total,
        told: Mutex::new(Instant::now()),
        cancel,
        progress,
    };
    let mut by_archive: Vec<(Arc<Opened>, Vec<&Job>)> = Vec::new();
    for job in jobs {
        match by_archive.iter_mut().find(|(a, _)| Arc::ptr_eq(a, &job.archive)) {
            Some((_, jobs_of)) => jobs_of.push(job),
            None => by_archive.push((job.archive.clone(), vec![job])),
        }
    }
    // Asked once, not for each file. A drive that can't be asked may keep them.
    let keeps_marks = keeps_streams(folder).unwrap_or(true);
    for (archive, its_jobs) in by_archive {
        let unpacking = Unpacking {
            archive: &archive,
            jobs: its_jobs
                .iter()
                .map(|j| (archive.tree.node(j.node).item as ItemIndex, *j))
                .collect(),
            ticker: &ticker,
            mark: keeps_marks
                .then(|| DownloadMark::on(Path::new(&archive.outer)))
                .flatten(),
            failed: Mutex::new(Vec::new()),
        };
        let items: Vec<ItemIndex> = unpacking.jobs.keys().copied().collect();
        unpack(&unpacking, folder, &items);
        if ticker.cancelled() {
            return Err(Failure::Cancelled);
        }
        let failed = unpacking.failed.into_inner().unwrap_or_else(PoisonError::into_inner);
        for (item, e) in failed {
            if let Some(job) = unpacking.jobs.get(&item) {
                missed.push((job.path.clone(), e));
            }
        }
    }
    let _ = progress.send(StageProgress { done: total, total });
    Ok(())
}

/// Unpacks `items` into `folder` the way that suits the archive and the drives.
fn unpack(unpacking: &Unpacking, folder: &Path, items: &[ItemIndex]) {
    let _key = unpacking.archive.source.hold_key();
    let shares = unpacking.archive.source.shares(items).filter(|shares| shares.len() > 1);
    if shares.is_some() || items.len() >= FEW {
        let to = slowest(&drives_of([folder]));
        let from = slowest(&drives_of([unpacking.archive.file.as_path()]));
        if let Some(shares) = shares
            && to > 1
            && from > 1
        {
            let memory = shares.iter().map(|share| share.memory).max().unwrap_or(0);
            let free = glint_win::system_information::available_memory().unwrap_or(0);
            let threads = fitting(to.min(from).min(cores()).min(shares.len()), memory, free);
            return unpacking.in_shares(shares, threads);
        }
        if items.len() >= FEW && to > 1 {
            return unpacking.with_writers(items, to.min(cores()));
        }
    }
    unpacking.read(items, &mut |item, job, reader| unpacking.write(item, job, reader));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_more_threads_unpack_than_there_is_memory_for() {
        let gb = 1 << 30;
        assert_eq!(fitting(16, 0, 0), 1);
        assert_eq!(fitting(16, 0, gb), 16);
        assert_eq!(fitting(16, gb, 8 * gb), 4);
        assert_eq!(fitting(16, 4 * gb, gb), 1);
        assert_eq!(fitting(0, 1, gb), 1);
    }

    #[test]
    fn a_small_entry_has_to_be_as_big_as_the_archive_says() {
        assert_eq!(read_small(&mut &b"hello"[..], 5).unwrap(), b"hello");
        assert!(matches!(
            read_small(&mut &b"hello"[..], 4),
            Err(Failure::Bomb(Bomb::MoreThanSaid))
        ));
        assert!(matches!(
            read_small(&mut &b"hello"[..], 6),
            Err(Failure::Damaged(Damage::EndsAfter {
                written: 5,
                declared: 6
            }))
        ));
    }
}
