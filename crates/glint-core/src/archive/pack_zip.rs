//! Files into a zip, packed on every core. A small file is packed whole by one thread and added as it comes. A big one
//! is cut into blocks (`deflate`). A big one behind a password is packed on one core, as its encryption goes through
//! the whole of it.

use super::Skipped;
use super::compress::Error;
use super::deflate::{BLOCK, Block, block, zlib_level};
use super::pack::{Item, Tally, left_out, zip_time};
use super::packing::{Pace, Step, each_item, fitting, next_block};
use super::parallel::in_order;
use std::fs::{File, Metadata};
use std::io::{Cursor, Seek, Write};
use zip::read::ZipArchive;
use zip::result::ZipError;
use zip::write::{FileOptions, PreparedZipFile, ZipFileBuilder};
use zip::{CompressionMethod, ZipWriter};

/// The biggest file one thread packs whole.
const WHOLE: u64 = 4 << 20;
/// The same behind a password: a bigger one is packed on one core.
const WHOLE_ENCRYPTED: u64 = 16 << 20;
/// From this size on, a file gets the wider sizes of zip64. What doesn't pack gets a little bigger than it was, so it
/// is somewhat less than the 4 GB that fit the narrow ones.
const BIG: u64 = u32::MAX as u64 - (16 << 20);

/// A small file, packed on a thread of its own.
enum Packed {
    Plain(Box<PreparedZipFile>),
    /// A zip that holds nothing but the file, encrypted, for it to be copied from as it is stored.
    Encrypted(Vec<u8>),
}

/// How a file of `size` bytes, or a folder, goes into the zip.
fn options<'a>(meta: &Metadata, size: u64, level: u32, password: Option<&'a str>) -> FileOptions<'a, 'static, ()> {
    let mut options = FileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(i64::from(level)))
        .large_file(size >= BIG);
    if let Some(password) = password {
        options = options.with_aes_encryption(zip::AesMode::Aes256, password);
    }
    if let Some(time) = meta.modified().ok().and_then(zip_time) {
        options = options.last_modified_time(time);
    }
    options
}

/// Writes `items` into `zip` with Deflate (zip64 only for a file near 4 GiB or past it) and each one's date, encrypted
/// with AES-256 when there's a password. A file that can't be opened goes to `skipped`. Returns how many files were
/// written.
///
/// # Errors
///
/// When the zip can't be written, a file can't be read to its end, or the tab cancels.
pub(super) fn zip_items<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    items: &[Item],
    password: Option<&str>,
    pace: &Pace,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<usize, Error> {
    let level = zlib_level(pace.level);
    let whole = if password.is_some() { WHOLE_ENCRYPTED } else { WHOLE };
    // Not known, it is taken for little. Each thread has a file and what became of it, and is up to two files ahead.
    let free = glint_win::system_information::available_memory().unwrap_or(0);
    let pace = &Pace {
        threads: fitting(pace.threads, whole * 4, free),
        ..*pace
    };
    let mut written = 0usize;
    each_item(
        items,
        pace,
        whole,
        tally,
        |item, meta, bytes| {
            let options = options(meta, bytes.len() as u64, level, password);
            Ok(if password.is_some() {
                let mut alone = ZipWriter::new(Cursor::new(Vec::new()));
                alone.start_file(item.name.as_str(), options)?;
                alone.write_all(&bytes)?;
                Packed::Encrypted(alone.finish()?.into_inner())
            } else {
                let mut file = ZipFileBuilder::new(item.name.as_str(), options)?;
                file.write_all(&bytes)?;
                Packed::Plain(Box::new(file.finish()?))
            })
        },
        |item, step| {
            match step {
                Step::Folder(meta) => {
                    return Ok(zip.add_directory(item.name.as_str(), options(&meta, 0, level, password))?);
                }
                Step::Left(left) => {
                    skipped.push(left);
                    return Ok(());
                }
                Step::Packed(Packed::Plain(file)) => zip.add_prepared_file(*file)?,
                Step::Packed(Packed::Encrypted(alone)) => {
                    zip.raw_copy_file(ZipArchive::new(Cursor::new(alone))?.by_index_raw(0)?)?;
                }
                Step::Big => {
                    let file = match File::open(&item.path) {
                        Ok(file) => file,
                        Err(e) => {
                            skipped.push(left_out(&item.path, &e));
                            return Ok(());
                        }
                    };
                    zip_big(zip, item, file, password, pace, tally)?;
                }
            }
            written += 1;
            Ok(())
        },
    )?;
    Ok(written)
}

/// Writes `file`, opened from `item`'s path, into `zip` as `item`.
///
/// # Errors
///
/// When the zip can't be written, the file can't be read to its end, or the tab cancels.
fn zip_big<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    item: &Item,
    mut file: File,
    password: Option<&str>,
    pace: &Pace,
    tally: &Tally,
) -> Result<(), Error> {
    let unread = |error| Error::Read {
        path: item.path.clone(),
        error,
    };
    let meta = file.metadata().map_err(unread)?;
    let options = options(&meta, meta.len(), zlib_level(pace.level), password);
    zip.start_file(item.name.as_str(), options)?;
    if password.is_some() {
        while let Some(bytes) = next_block(&mut file, BLOCK).map_err(unread)? {
            if tally.stopped() {
                return Err(Error::Cancelled);
            }
            zip.write_all(&bytes)?;
            tally.add(bytes.len() as u64);
        }
        return Ok(());
    }
    let mut crc = crc32fast::Hasher::new();
    let mut size = 0u64;
    let mut failed = false;
    in_order(
        pace.threads,
        || {
            if failed {
                return None;
            }
            let read = next_block(&mut file, BLOCK).transpose()?;
            failed = read.is_err();
            Some(read)
        },
        |read| Ok((block(&read.map_err(unread)?, pace.level)?,)),
        |packed: Result<(Block,), Error>| {
            if tally.stopped() {
                return Err(Error::Cancelled);
            }
            let (packed,) = packed?;
            size += packed.size;
            if size > u64::from(u32::MAX) && meta.len() < BIG {
                // It grew past what its entry's narrow sizes can say.
                return Err(ZipError::Io(std::io::Error::from(std::io::ErrorKind::FileTooLarge)).into());
            }
            crc.combine(&packed.crc);
            #[expect(unsafe_code, reason = "the only way to hand the zip a stream that is packed already")]
            // SAFETY: a file was started above, and only this writes to it. What is written goes where the zip's own
            // compressor would write, which hasn't been given a byte: whole blocks of the entry's Deflate stream, one
            // after another. The compressor ends the stream after them with an empty last block when the entry ends.
            // The writer is left at the end of what was written, where the zip goes on.
            let out = unsafe { zip.get_mut() }.ok_or_else(|| ZipError::Io(std::io::ErrorKind::BrokenPipe.into()))?;
            out.write_all(&packed.packed)?;
            tally.add(packed.size);
            Ok(())
        },
    )?;
    #[expect(unsafe_code, reason = "the zip counts only what goes through its own compressor")]
    // SAFETY: the file started above is still open, `size` counts every byte the blocks hold, and `crc` is the CRC32 of
    // those bytes, combined block by block in their order.
    unsafe { zip.set_file_metadata(size, crc.finalize()) }?;
    Ok(())
}
