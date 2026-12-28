//! Changes a tar, compressed or not: every entry that stays is copied as it is stored, then what is new follows. A
//! compressed one is decompressed on the way and compressed again with the same method.

use super::super::add::{Error, Stamp, WriteError, rewrite_by};
use super::super::codec::Codec;
use super::super::compress::{Error as CompressError, Pieces, piped, tar_folder, tar_items, tar_marks, zstd_into};
use super::super::pack::{Tally, check_read};
use super::super::pack_sevenz::Lzma;
use super::super::parallel::cores;
use super::super::tar::{CopyError, Fate, Fates, copy};
use super::super::{Failure, Skipped, deflate, stream};
use super::{Edit, Open, Plan};
use glint_model::archives::PackLevel;
use lzma_rust2::{XzOptions, XzWriterMt};
use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Writes the tar `archive`, compressed with `codec`, again by `plan`. Returns the files left out because they couldn't
/// be read.
///
/// # Errors
///
/// As [`super::change`].
pub(super) fn write_tar_by(
    archive: &Path,
    stamp: &Stamp,
    opened: &Open,
    codec: Codec,
    plan: &Plan,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Vec<Skipped>, super::super::Error> {
    let file = File::open(archive).map_err(Failure::from)?;
    let added: u64 = plan.items.iter().map(|i| i.size).sum();
    let tally = Tally::new(file.metadata().map_err(Failure::from)?.len() + added, cancel, progress);
    let skipped = rewrite_by(archive, stamp, opened, plan, cancel, |out, skipped| {
        let written = piped(
            |pipe| {
                let mut pipe = BufWriter::with_capacity(deflate::BLOCK, pipe);
                write_tar(file, codec, plan, &mut pipe, &tally, skipped)?;
                Ok(pipe.flush()?)
            },
            |pieces| compressed(codec, pieces, BufWriter::with_capacity(1 << 20, &mut *out)),
        );
        match written? {
            _ if tally.stopped() => Err(CompressError::Cancelled.into()),
            (Ok(()), Ok(())) => Ok(()),
            // A compressor that can't write stops taking the tar, so the tar's own error is only a broken pipe.
            (_, Err(error)) => Err(error.into()),
            (Err(error), Ok(())) => Err(error),
        }
    })?;
    tally.finish();
    Ok(skipped)
}

/// Writes the tar in `file` into `out` by `plan`, not compressed.
///
/// # Errors
///
/// When the tar can't be read, `out` can't be written, a file can't be read to its end, nothing could be read, an entry
/// that stays is a link to one that goes, or the tab cancels.
fn write_tar(
    file: File,
    codec: Codec,
    plan: &Plan,
    out: &mut impl Write,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<(), WriteError> {
    let read = AtomicU64::new(0);
    let source = Watched {
        file,
        cancel: tally.cancel(),
        read: &read,
    };
    let counted = Cell::new(0);
    let mut out = Telling {
        out,
        tell: || {
            let now = read.load(Ordering::Relaxed);
            tally.add(now - counted.replace(now));
        },
    };
    let mut original = codec.decoder(BufReader::with_capacity(256 << 10, source));
    let fate = |i: usize| match plan.edit(i) {
        Edit::Keep => Fate::Stays,
        Edit::Drop => Fate::Goes,
        Edit::Rename(name) => Fate::Becomes(name.clone()),
    };
    let of_unlisted = |path: &str| match plan.edit_of(path) {
        Edit::Keep => Fate::Stays,
        Edit::Drop => Fate::Goes,
        Edit::Rename(name) => Fate::Becomes(name),
    };
    let fates = Fates {
        of: &fate,
        of_unlisted: &of_unlisted,
    };
    copy(&mut original, &mut out, &fates).map_err(|e| match e {
        _ if tally.stopped() => CompressError::Cancelled.into(),
        CopyError::Source(failure) => WriteError::Source(failure),
        CopyError::Write(error) => error.into(),
        CopyError::MoreBehind => WriteError::Add(Error::MoreThanShown),
        CopyError::LinkedTo(path) => WriteError::Add(Error::LinkedTo(path)),
    })?;
    // Closed before the swap, which replaces it.
    drop(original);
    let mut tar = ::tar::Builder::new(out);
    for folder in &plan.folders {
        tar_folder(&mut tar, folder)?;
    }
    let written = tar_items(&mut tar, &plan.items, skipped, tally)?;
    check_read(written, &plan.items, skipped)?;
    tar_marks(&mut tar, &plan.marks)?;
    tar.into_inner()?;
    Ok(())
}

/// Writes what comes as `pieces` into `out`, compressed with `codec`.
///
/// # Errors
///
/// When `out` can't be written.
fn compressed(codec: Codec, pieces: Pieces, mut out: impl Write + Send) -> io::Result<()> {
    let all = |out: &mut dyn Write| pieces.iter().try_for_each(|piece| out.write_all(&piece));
    match codec {
        Codec::Plain => all(&mut out)?,
        Codec::Gz => out = deflate::gzip_into(pieces, out, PackLevel::Normal, cores())?,
        Codec::Zst => out = zstd_into(pieces, out)?,
        Codec::Xz => {
            let lzma = Lzma::of(PackLevel::Normal);
            let free = glint_win::system_information::available_memory().unwrap_or(0);
            let threads = u32::try_from(lzma.threads(cores(), free)).unwrap_or(1);
            let mut options = XzOptions::with_preset(6);
            // What one thread packs at a time, as `xz -T0` does it.
            options.set_block_size(NonZeroU64::new(24 << 20));
            let mut xz = XzWriterMt::new(out, options, threads)?;
            all(&mut xz)?;
            out = xz.finish()?;
        }
        Codec::Bz2 => {
            let mut bz2 = bzip2::write::BzEncoder::new(out, bzip2::Compression::best());
            all(&mut bz2)?;
            out = bz2.finish()?;
        }
        Codec::Lz4 => {
            let mut lz4 = lz4_flex::frame::FrameEncoder::new(out);
            all(&mut lz4)?;
            out = lz4.finish().map_err(io::Error::other)?;
        }
    }
    out.flush()
}

/// The archive's file, which counts what is read of it and stops on Cancel.
struct Watched<'a> {
    file: File,
    cancel: &'a AtomicBool,
    read: &'a AtomicU64,
}

impl Read for Watched<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(stream::stopped());
        }
        let n = self.file.read(buf)?;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Calls `tell` with every write.
struct Telling<W, F> {
    out: W,
    tell: F,
}

impl<W: Write, F: Fn()> Write for Telling<W, F> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (self.tell)();
        self.out.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
