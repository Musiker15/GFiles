//! Packing on every core: a small file is read and packed whole by one thread, a big one is left to the format, which
//! splits it. The archive itself is written by the calling thread, one entry after another, as before.

use super::Skipped;
use super::compress::Error;
use super::pack::{Item, Tally, left_out};
use super::parallel::{cores, in_order};
use crate::queue::{drives_of, slowest};
use glint_model::archives::PackLevel;
use std::fs::{self, File, Metadata};
use std::io::{ErrorKind, Read};
use std::sync::{Mutex, PoisonError};

/// How an archive is packed: how hard, and by how many threads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    pub(super) level: PackLevel,
    pub(super) threads: usize,
    /// Whether one file is read at a time: a hard disk is slower when it has to seek between several, and a network drive
    /// isn't faster for more than a few.
    pub(super) one_reader: bool,
}

/// How many of `threads` threads can work at once in half of `free` bytes of memory, when each takes `each`. One at
/// least.
pub(super) fn fitting(threads: usize, each: u64, free: u64) -> usize {
    usize::try_from(free / 2 / each.max(1))
        .unwrap_or(threads)
        .clamp(1, threads.max(1))
}

impl Pace {
    /// The pace that suits this PC and the drives `items` are on.
    pub(super) fn of(items: &[Item], level: PackLevel) -> Pace {
        let drives = drives_of(items.iter().map(|item| item.path.as_path()));
        Pace {
            level,
            threads: cores(),
            one_reader: slowest(&drives) <= 2,
        }
    }
}

/// What became of an item, for the format to put into the archive.
pub(super) enum Step<T> {
    /// A folder, as it is on the disk.
    Folder(Metadata),
    /// It couldn't be opened, so it stays out.
    Left(Skipped),
    /// A file, packed whole.
    Packed(T),
    /// A file too big to be packed whole, which isn't read yet.
    Big,
}

/// A file read whole, or why it isn't.
enum Got {
    Folder(Metadata),
    Left(Skipped),
    Whole(Metadata, Vec<u8>),
    Big,
}

/// Reads `item` when it is a file of at most `whole` bytes. One that has grown past them since it was listed is
/// [`Got::Big`].
///
/// # Errors
///
/// When a file that could be opened can't be read to its end.
fn read(item: &Item, whole: u64) -> Result<Got, Error> {
    if item.dir {
        return Ok(match fs::metadata(&item.path) {
            Ok(meta) => Got::Folder(meta),
            // As a file that can't be opened: left out and reported.
            Err(e) => Got::Left(left_out(&item.path, &e)),
        });
    }
    if item.size > whole {
        return Ok(Got::Big);
    }
    let file = match File::open(&item.path) {
        Ok(file) => file,
        Err(e) => return Ok(Got::Left(left_out(&item.path, &e))),
    };
    let unread = |error| Error::Read {
        path: item.path.clone(),
        error,
    };
    // The open file's, not the path's: a swap after the listing mustn't date these bytes as another file.
    let meta = file.metadata().map_err(unread)?;
    let mut bytes = Vec::with_capacity(usize::try_from(item.size).unwrap_or(0));
    // Gone or locked halfway: what was read of it is cut short, so the archive fails.
    let read = file.take(whole + 1).read_to_end(&mut bytes).map_err(unread)?;
    Ok(if read as u64 > whole {
        Got::Big
    } else {
        Got::Whole(meta, bytes)
    })
}

/// Reads each of `items` and packs the files of at most `whole` bytes with `work`, on as many threads as `pace` says,
/// and hands each item to `take` in order. The bytes packed are counted in `tally`.
///
/// # Errors
///
/// When a file can't be read to its end, `work` or `take` fails, or the tab cancels.
pub(super) fn each_item<T: Send>(
    items: &[Item],
    pace: &Pace,
    whole: u64,
    tally: &Tally,
    work: impl Fn(&Item, &Metadata, Vec<u8>) -> Result<T, Error> + Sync,
    mut take: impl FnMut(&Item, Step<T>) -> Result<(), Error>,
) -> Result<(), Error> {
    let cancel = tally.cancel();
    let mut rest = items.iter();
    // Held by who reads, where one file is read at a time. A big file is read while it is packed, by this thread.
    let disk = Mutex::new(());
    let alone = || {
        pace.one_reader
            .then(|| disk.lock().unwrap_or_else(PoisonError::into_inner))
    };
    in_order(
        pace.threads,
        || {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return None;
            }
            let item = rest.next()?;
            let reads = alone();
            Some((item, reads.is_some().then(|| read(item, whole))))
        },
        |(item, got)| {
            let step = got.unwrap_or_else(|| read(item, whole)).and_then(|got| match got {
                Got::Folder(meta) => Ok((Step::Folder(meta), 0)),
                Got::Left(skipped) => Ok((Step::Left(skipped), 0)),
                Got::Big => Ok((Step::Big, 0)),
                Got::Whole(meta, bytes) => {
                    let size = bytes.len() as u64;
                    work(item, &meta, bytes).map(|packed| (Step::Packed(packed), size))
                }
            });
            (item, step)
        },
        |(item, step)| {
            if tally.stopped() {
                return Err(Error::Cancelled);
            }
            let (step, size) = step?;
            let _reads = if matches!(step, Step::Big) { alone() } else { None };
            take(item, step)?;
            tally.add(size);
            Ok(())
        },
    )?;
    // Cancelled before the last items were given out.
    if tally.stopped() { Err(Error::Cancelled) } else { Ok(()) }
}

/// The next `size` bytes of `file`, or fewer at its end, and none once it is read.
///
/// # Errors
///
/// When a read fails.
pub(super) fn next_block(file: &mut impl Read, size: usize) -> std::io::Result<Option<Vec<u8>>> {
    let mut block = Vec::with_capacity(size);
    loop {
        match file.take((size - block.len()) as u64).read_to_end(&mut block) {
            Ok(_) => return Ok((!block.is_empty()).then_some(block)),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests;
