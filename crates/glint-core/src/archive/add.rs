//! Writing a zip or a 7z again with a change to what is in it (`change.rs` plans it). A new archive is written next to
//! it under a temp name, with the original's entries copied as they are stored, then the new items packed as Compress
//! packs them. Only once the new archive reads back as planned, and no other program has written the original
//! meanwhile, does `ReplaceFileW` put it in the original's place, so a failure or Cancel leaves the archive as it was.

pub(super) mod sevenz;

use super::change::{Change, Edit, Open, Plan, Taken, change, reads_back};
use super::compress::{Error as CompressError, zip_marks};
use super::pack::{Counted, Tally, check_read, zip_time};
use super::pack_zip::zip_items;
use super::packing::Pace;
use super::passwords;
use super::read::{Format, zip_failure};
use super::{Damage, Failure, Skipped, is_inside, locate};
use crate::fsx::{self, Transient};
use crate::said;
use glint_model::archives::{PackLevel, split_name};
use glint_model::english;
use glint_model::marks::lines::{BESIDE_MAX_BYTES, Beside, read_beside};
use glint_model::paths::into_text;
use std::cell::{Cell, RefCell};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, IntoInnerError, Read, Seek, SeekFrom, Write as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, SystemTime};
use zip::read::ZipFileEntry;
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Why an archive couldn't be changed, in the interface's language. An archive that can't be read fails with a
/// [`Failure`] instead, and a new archive that can't be written with a [`CompressError`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The archive is in a format Glint reads but doesn't change.
    #[error("{}", said(english!("Only zip, 7z and tar archives can be changed"), &[]))]
    Unsupported(Format),
    /// The archive is split into parts. A new one would be written over the first of them.
    #[error("{}", said(english!("An archive in parts can't be changed"), &[]))]
    Split,
    /// Windows doesn't take the name.
    #[error("{}", said(english!("Windows doesn't take this name."), &[]))]
    BadName,
    /// Something in the archive has the name already.
    #[error("{}", said(english!("“{name}” is in the archive already"), &[("name", .0.as_str())]))]
    NameTaken(String),
    /// A file is where a folder is to go, or the other way round.
    #[error("{}", said(english!("The archive has a folder where this file would go, or a file where the folder would"), &[]))]
    OtherKind,
    /// A tar's entry is only a link to one that goes.
    #[error("{}", said(english!("“{name}” in the archive is only a link to a file that would go"), &[("name", .0.as_str())]))]
    LinkedTo(String),
    /// The archive file is read-only.
    #[error("{}", said(english!("The archive is read-only"), &[]))]
    ReadOnly,
    /// A path to add is the archive, a folder that holds it, or something in it.
    #[error("{}", said(english!("An archive can't be added to itself"), &[]))]
    Itself,
    /// The zip lists two entries under one name, and a copy would keep only one of them.
    #[error("{}", said(english!("The archive lists two files under one name, so changing it would lose one"), &[]))]
    SameNames,
    /// The archive's top `.glint-marks` goes past the caps of what is read. A merged one would lose the lines past
    /// them, and a line there may mark a new item that takes its name.
    #[error("{}", said(english!("The archive's marks file is too big, so the archive was left as it was"), &[]))]
    MarksTooBig,
    /// The archive's top `.glint-marks` isn't UTF-8. A merged one would write its lines with replacement characters.
    #[error(
        "{}",
        said(english!("The archive's marks file isn't text Glint can read, so the archive was left as it was"), &[])
    )]
    MarksNotText,
    /// Two files whose names differ only in how they are spelled, which the window shows as one.
    #[error(
        "{}",
        said(
            english!("The archive has more than one “{name}”, spelled in different ways. Windows can't tell them apart, so nothing was changed"),
            &[("name", .0.as_str())]
        )
    )]
    SpelledAlike(String),
    /// There is something in front of the archive or behind it, like the program of a self-extracting one or a second
    /// tar. The window doesn't show it, and a new archive wouldn't have it.
    #[error(
        "{}",
        said(english!("There is more in this file than the archive that you see, and a change would lose it"), &[])
    )]
    MoreThanShown,
    /// The new archive didn't read back as it was written.
    #[error(
        "{}",
        said(english!("The new archive didn't read back as it was written, so the archive was left as it was"), &[])
    )]
    Mismatch,
    /// Another program wrote the archive while the new one was written, which would have lost that write.
    #[error(
        "{}",
        said(english!("Another program changed the archive meanwhile, so it was left as it was"), &[])
    )]
    Changed,
    /// The new archive couldn't take the original's place. Windows' text for why goes in as it gives it.
    #[error(
        "{}",
        said(english!("The new archive couldn't take the old one's place: {error}"), &[("error", &.0.to_string())])
    )]
    Swap(io::Error),
}

/// What writing the new archive into its temp file failed with, until it becomes a [`super::Error`].
#[derive(Debug)]
pub(super) enum WriteError {
    /// The new archive couldn't be written, or the tab cancelled.
    Pack(CompressError),
    /// The original couldn't be read while it was copied.
    Source(Failure),
    /// The new archive didn't read back as written, or couldn't be swapped in.
    Add(Error),
}

/// Only a swap refused while another program holds the archive may get through when tried again. An archive that
/// changed stays changed.
impl Transient for WriteError {
    fn is_transient(&self) -> bool {
        matches!(self, WriteError::Add(Error::Swap(e)) if e.is_transient())
    }
}

impl From<CompressError> for WriteError {
    fn from(e: CompressError) -> Self {
        WriteError::Pack(e)
    }
}

impl From<Failure> for WriteError {
    fn from(e: Failure) -> Self {
        WriteError::Source(e)
    }
}

impl From<io::Error> for WriteError {
    fn from(e: io::Error) -> Self {
        WriteError::Pack(CompressError::Io(e))
    }
}

impl From<WriteError> for super::Error {
    fn from(e: WriteError) -> Self {
        match e {
            WriteError::Pack(e) => e.into(),
            WriteError::Source(e) => e.into(),
            WriteError::Add(e) => e.into(),
        }
    }
}

/// Adds `paths` (files and folders on disk) at the top of `archive`, where a name that is taken gets a number. Returns
/// the bytes of the files added, and the files left out because they couldn't be read.
///
/// # Errors
///
/// As [`change`].
pub(super) fn add_to(
    paths: &[PathBuf],
    archive: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<(u64, Vec<Skipped>), super::Error> {
    let put = Change::Put {
        paths: paths.to_vec(),
        folder: String::new(),
        taken: Taken::KeepBoth,
    };
    change(archive, &put, cancel, progress).map(|changed| (changed.bytes, changed.skipped))
}

/// Refuses an archive inside another one, in parts or read-only, and a path to add that is the archive, holds it, or is inside
/// an archive.
///
/// # Errors
///
/// [`fsx::Error::ReadOnlyArchive`] for an archive inside another or a path inside another archive, [`Error::Split`],
/// [`Error::ReadOnly`], [`Error::Itself`], or a failure to find the archive.
pub(super) fn refuse(paths: &[PathBuf], archive: &Path) -> Result<(), super::Error> {
    // Paths into archives are text.
    if is_inside(&into_text(archive)) {
        return Err(fsx::Error::ReadOnlyArchive.into());
    }
    if split_name(&into_text(archive.file_name().unwrap_or_default())).is_some() {
        return Err(Error::Split.into());
    }
    if settled(|| fs::metadata(archive))
        .map_err(Failure::from)?
        .permissions()
        .readonly()
    {
        return Err(Error::ReadOnly.into());
    }
    // Real paths, so that another spelling of the archive's (a short name, a link on the way) is found too.
    let real = settled(|| fs::canonicalize(archive)).map_err(Failure::from)?;
    for path in paths {
        if let Some(found) = locate(&into_text(path))
            && !found.inner.is_empty()
        {
            let ours = fs::canonicalize(&found.outer).is_ok_and(|outer| outer == real);
            return Err(if ours {
                Error::Itself.into()
            } else {
                fsx::Error::ReadOnlyArchive.into()
            });
        }
        if fs::canonicalize(path).is_ok_and(|path| real.starts_with(path)) {
            return Err(Error::Itself.into());
        }
    }
    Ok(())
}

/// The archive's format, by its first bytes.
///
/// # Errors
///
/// When it can't be read, or isn't an archive Glint reads.
pub(super) fn format_of(archive: &Path) -> Result<Format, super::Error> {
    let mut head = Vec::with_capacity(4096);
    File::open(archive)
        .and_then(|f| f.take(4096).read_to_end(&mut head))
        .map_err(Failure::from)?;
    Format::detect(&head).ok_or(super::Error::NotAnArchive)
}

/// The archive's top `.glint-marks` entries, read as one.
#[derive(Debug)]
pub(super) struct Top {
    /// Their lines, and the lines that can't be read, which a merge keeps as they are.
    pub(super) beside: Beside,
    /// Whether an entry isn't UTF-8. Its lines are read with replacement characters, enough to tell the names they
    /// mark, and a merge that would write them is refused.
    pub(super) not_text: bool,
}

/// The archive's top `.glint-marks` entries, from their `texts`, each read to one byte past the cap
/// ([`MARKS_READ`]). None when it has none.
pub(super) fn read_top_marks(texts: Vec<Vec<u8>>) -> Option<Top> {
    let mut read = texts.into_iter().map(|text| match String::from_utf8(text) {
        Ok(text) => Top {
            beside: read_beside(&text),
            not_text: false,
        },
        Err(error) => Top {
            beside: read_beside(&String::from_utf8_lossy(error.as_bytes())),
            not_text: true,
        },
    });
    let mut top = read.next()?;
    for more in read {
        top.beside.lines.extend(more.beside.lines);
        top.beside.unread.extend(more.beside.unread);
        top.beside.refused += more.beside.refused;
        top.beside.past_caps |= more.beside.past_caps;
        top.not_text |= more.not_text;
    }
    Some(top)
}

/// How much of a top `.glint-marks` entry is read: one byte past the cap, so one that goes past it is told
/// ([`Beside::past_caps`]).
pub(super) const MARKS_READ: u64 = BESIDE_MAX_BYTES as u64 + 1;

/// `.glint-marks` entries to write, each as its path in the archive and its text.
pub(super) type MarksEntries = Vec<(String, Vec<u8>)>;

/// The size and last-write time of a file, which a write to it changes.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Stamp(u64, SystemTime);

impl Stamp {
    /// The stamp of the file at `path`.
    ///
    /// # Errors
    ///
    /// When its metadata can't be read.
    pub(super) fn of(path: &Path) -> io::Result<Stamp> {
        let metadata = fs::metadata(path)?;
        Ok(Stamp(metadata.len(), metadata.modified()?))
    }
}

/// What `look` finds of a file that another program may be putting another in the place of. For a moment none is there
/// then, so that isn't taken for the answer at once.
///
/// # Errors
///
/// As `look`.
pub(super) fn settled<T>(look: impl Fn() -> io::Result<T>) -> io::Result<T> {
    for _ in 0..10 {
        match look() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => sleep(Duration::from_millis(20)),
            found => return found,
        }
    }
    look()
}

/// Writes the new archive into a temp file next to `archive` with `write`, which says what it left out, checks that it
/// reads back as `plan` wants it, then puts it in `archive`'s place. Returns what was left out.
///
/// # Errors
///
/// As [`rewrite`], [`Error::Mismatch`] when the new archive isn't as planned, or [`CompressError::NoneRead`] when a file
/// that was to replace one couldn't be read.
pub(super) fn rewrite_by(
    archive: &Path,
    stamp: &Stamp,
    opened: &Open,
    plan: &Plan,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut File, &mut Vec<Skipped>) -> Result<(), WriteError>,
) -> Result<Vec<Skipped>, super::Error> {
    let skipped = RefCell::new(Vec::new());
    rewrite(
        archive,
        stamp,
        cancel,
        |file| {
            write(file, &mut skipped.borrow_mut())?;
            Ok(plan.check_replaced(&skipped.borrow())?)
        },
        |temp| reads_back(temp, opened, plan, &skipped.borrow(), cancel),
    )?;
    Ok(skipped.into_inner())
}

/// Writes the new archive into a temp file next to `archive` with `write`, has `check` look at it, then swaps it into
/// `archive`'s place if `archive` still has the `stamp` it had before it was read. A panic in an archive writer fails
/// like an error, so the temp file is removed all the same.
///
/// # Errors
///
/// What `write` or `check` fails with, [`CompressError::CompressorPanicked`] when `write` panics,
/// [`CompressError::Cancelled`] when `cancel` is set at any time before the swap, [`Error::Changed`] when another program
/// wrote `archive` meanwhile, or [`Error::Swap`] when the new archive can't take its place.
fn rewrite(
    archive: &Path,
    stamp: &Stamp,
    cancel: &AtomicBool,
    write: impl FnOnce(&mut File) -> Result<(), WriteError>,
    check: impl Fn(&Path) -> Result<(), WriteError>,
) -> Result<(), super::Error> {
    let checked = Cell::new(false);
    fsx::through_temp(
        archive,
        |file: &mut File| {
            catch_unwind(AssertUnwindSafe(|| write(file)))
                .unwrap_or_else(|_| Err(CompressError::CompressorPanicked.into()))
        },
        |temp| {
            // Once, however often the swap is tried.
            if !checked.replace(true) {
                check(temp)?;
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(CompressError::Cancelled.into());
            }
            // An archive that is gone is left to the swap, which fails for it.
            if settled(|| Stamp::of(archive)).is_ok_and(|now| now != *stamp) {
                return Err(WriteError::Add(Error::Changed));
            }
            glint_win::files::replace(archive, temp).map_err(|e| WriteError::Add(Error::Swap(e)))
        },
    )?;
    Ok(())
}

/// Writes the zip `archive` again by `plan`: the entries that stay copied as they are stored, then what is new, behind
/// the password that the others are behind. Returns the files left out because they couldn't be read.
///
/// # Errors
///
/// As [`change`].
pub(super) fn write_zip_by(
    archive: &Path,
    stamp: &Stamp,
    opened: &Open,
    plan: &Plan,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Vec<Skipped>, super::Error> {
    let mut file = File::open(archive).map_err(Failure::from)?;
    let mut start = [0; 4];
    file.read_exact(&mut start).map_err(Failure::from)?;
    let len = file.metadata().map_err(Failure::from)?.len();
    let mut tail = Vec::new();
    file.seek(SeekFrom::Start(len.saturating_sub(LONGEST_END)))
        .and_then(|_| (&file).take(LONGEST_END).read_to_end(&mut tail))
        .and_then(|_| file.seek(SeekFrom::Start(0)))
        .map_err(Failure::from)?;
    let added: u64 = plan.items.iter().map(|i| i.size).sum();
    let tally = Tally::new(len + added, cancel, progress);
    let failed = |e: ZipError| -> super::Error {
        if tally.stopped() {
            CompressError::Cancelled.into()
        } else {
            zip_failure(e).into()
        }
    };
    let reader = Counted {
        inner: BufReader::new(file),
        tally: &tally,
    };
    let mut original = ZipArchive::new(reader).map_err(failed)?;
    if original.has_duplicate_names() {
        return Err(Error::SameNames.into());
    }
    if !is_whole(&mut original, start, &tail).map_err(failed)? {
        return Err(Error::MoreThanShown.into());
    }
    if original.has_overlapping_files().map_err(failed)? {
        // A copy of each would store the bytes they share twice, and one that runs into the list of files is cut short.
        return Err(Failure::Damaged(Damage::Overlapping).into());
    }
    // The plan was made from a listing of the same file, so they list the same entries.
    if original.len() != opened.entries.len() {
        return Err(Error::Changed.into());
    }
    let skipped = rewrite_by(archive, stamp, opened, plan, cancel, |file, skipped| {
        write_zip(file, original, opened, plan, &tally, skipped)
    })?;
    tally.finish();
    Ok(skipped)
}

/// How long the end of a zip is without its comment, and the longest with one.
const END: usize = 22;
const LONGEST_END: u64 = END as u64 + 0xffff;

/// Whether `zip` is all that is in its file, which begins with `start` and ends with `tail`: an entry, or the list when
/// there is none, is the first thing in it, and the comment the last. Two zips one after the other list only what is in
/// the second.
///
/// # Errors
///
/// When an entry can't be read.
fn is_whole<R: Read + Seek>(zip: &mut ZipArchive<R>, start: [u8; 4], tail: &[u8]) -> Result<bool, ZipError> {
    let end = tail.len().checked_sub(END + zip.comment().len());
    if !end
        .and_then(|at| tail.get(at..))
        .is_some_and(|end| end.starts_with(b"PK\x05\x06"))
    {
        return Ok(false);
    }
    // A zip that was once in parts has a mark before its first entry.
    let first = if [*b"PK\x07\x08", *b"PK00"].contains(&start) {
        4
    } else {
        0
    };
    if zip.is_empty() {
        return Ok(zip.central_directory_start() == first);
    }
    // Nearly always the first of the list.
    for i in 0..zip.len() {
        if zip.by_index_raw(i)?.header_start() == first {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What a copied zip entry must still be in the new zip.
#[derive(PartialEq, Eq)]
struct Kept {
    name: Vec<u8>,
    crc32: u32,
    size: u64,
    compressed: u64,
    method: CompressionMethod,
    /// How it is packed in detail ([`PACKED_HOW`]), and whether it is encrypted.
    flags: u16,
}

/// The flags of an entry that belong to its packed bytes: whether the stream of LZMA has an end mark, and the size of the
/// window and the number of trees of Implode. Without them other programs take the entry for damaged.
const PACKED_HOW: u16 = 0b110;

impl Kept {
    fn of(entry: &ZipFileEntry<'_>) -> Kept {
        Kept {
            name: entry.name_raw().to_vec(),
            crc32: entry.crc32(),
            size: entry.size(),
            compressed: entry.compressed_size(),
            method: entry.compression(),
            flags: entry.flags().as_u16() & (PACKED_HOW | 1),
        }
    }
}

/// Writes the new zip into `file` by `plan`: the entries of `original` that stay as they are stored, then what is new,
/// and reads its list back.
///
/// # Errors
///
/// When the zip can't be written, a file can't be read to its end, nothing could be read, the tab cancels, or an entry
/// that was copied isn't what it was.
fn write_zip<R: Read + Seek>(
    file: &mut File,
    mut original: ZipArchive<R>,
    opened: &Open,
    plan: &Plan,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<(), WriteError> {
    let mut zip = ZipWriter::new(BufWriter::with_capacity(1 << 20, &mut *file));
    zip.set_raw_comment(original.comment().into())
        .map_err(CompressError::from)?;
    let mut kept = Vec::with_capacity(original.len());
    for i in 0..original.len() {
        let name = match plan.edit(i) {
            Edit::Drop => continue,
            Edit::Keep => None,
            Edit::Rename(name) => Some(name),
        };
        let was = original.by_index_data(i).map_err(CompressError::from)?;
        let name = name.map(|name| if was.is_dir() { format!("{name}/") } else { name.clone() });
        kept.push(Kept {
            name: name
                .as_ref()
                .map_or_else(|| was.name_raw().to_vec(), |name| name.clone().into_bytes()),
            ..Kept::of(&was)
        });
        // Only the original is read here, so an error is a failure to read it.
        let entry = original.by_index_raw(i).map_err(|e| {
            if tally.stopped() {
                CompressError::Cancelled.into()
            } else {
                WriteError::Source(zip_failure(e))
            }
        })?;
        match name {
            Some(name) => zip.raw_copy_file_rename(entry, name),
            None => zip.raw_copy_file(entry),
        }
        .map_err(|e| tally.cancelled_or(e))?;
    }
    // Closed before the swap, which replaces it.
    drop(original);
    let mut now = SimpleFileOptions::default();
    if let Some(time) = zip_time(SystemTime::now()) {
        now = now.last_modified_time(time);
    }
    for folder in &plan.folders {
        zip.add_directory(format!("{folder}/"), now)
            .map_err(CompressError::from)?;
    }
    let password = opened.password.as_ref().map(passwords::Kept::read).transpose()?;
    let password = password.as_deref();
    let pace = Pace::of(&plan.items, PackLevel::Normal);
    let written = zip_items(&mut zip, &plan.items, password, &pace, tally, skipped)?;
    check_read(written, &plan.items, skipped)?;
    zip_marks(&mut zip, plan.marks.clone(), password)?;
    let file = zip
        .finish()
        .map_err(CompressError::from)?
        .into_inner()
        .map_err(IntoInnerError::into_error)?;
    keep_flags(file, &kept)?;
    file.seek(SeekFrom::Start(0))?;
    let mut copy = ZipArchive::new(BufReader::new(file)).map_err(|_| WriteError::Add(Error::Mismatch))?;
    let same = kept
        .iter()
        .enumerate()
        .all(|(i, kept)| copy.by_index_data(i).is_ok_and(|entry| Kept::of(&entry) == *kept))
        && copy.has_overlapping_files().is_ok_and(|overlap| !overlap);
    if same {
        Ok(())
    } else {
        Err(WriteError::Add(Error::Mismatch))
    }
}

/// Gives the first entries of the new zip in `file` the flags of [`PACKED_HOW`] that the `kept` ones had, which the zip
/// package leaves out of a copy.
///
/// # Errors
///
/// When the new zip can't be read or written.
fn keep_flags(file: &mut File, kept: &[Kept]) -> Result<(), WriteError> {
    if kept.iter().all(|kept| kept.flags & PACKED_HOW == 0) {
        return Ok(());
    }
    let mismatch = |_| WriteError::Add(Error::Mismatch);
    file.seek(SeekFrom::Start(0))?;
    let mut places = Vec::new();
    {
        let copy = ZipArchive::new(BufReader::new(&mut *file)).map_err(mismatch)?;
        for (i, kept) in kept.iter().enumerate().filter(|(_, kept)| kept.flags & PACKED_HOW != 0) {
            let entry = copy.by_index_data(i).map_err(mismatch)?;
            let flags = entry.flags().as_u16() | (kept.flags & PACKED_HOW);
            // In the entry's own header, and in the list at the end.
            places.push((entry.header_start() + 6, flags));
            places.push((entry.central_header_start() + 8, flags));
        }
    }
    for (at, flags) in places {
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&flags.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod testing {
    use super::add_to;
    use crate::archive::{Error as ArchiveError, Skipped};
    use glint_model::marks::Marks;
    use glint_model::marks::lines::{BESIDE_MAX_BYTES, BESIDE_MAX_LINES};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    /// Adds `paths` to `archive`, with no Cancel and no progress.
    ///
    /// # Errors
    ///
    /// As [`add_to`].
    pub(super) fn add(paths: &[&Path], archive: &Path) -> Result<(u64, Vec<Skipped>), ArchiveError> {
        let paths: Vec<PathBuf> = paths.iter().map(|p| p.to_path_buf()).collect();
        add_to(&paths, archive, &AtomicBool::new(false), &|_, _| {})
    }

    /// A copy in `dir` of the test archive `name`.
    pub(in crate::archive) fn fixture(name: &str, dir: &Path) -> PathBuf {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("archive")
            .join("fixtures")
            .join(name);
        let dest = dir.join(name);
        fs::copy(source, &dest).unwrap();
        dest
    }

    /// A label and tags, with no comment.
    pub(super) fn marks(label: Option<&str>, tags: &[&str]) -> Marks {
        Marks {
            label: label.map(Into::into),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: None,
        }
    }

    /// Texts of a top `.glint-marks` that go past the caps of what is read, one by its bytes and one by its lines. Each
    /// marks `a.txt` and holds more lines past the cap.
    pub(super) fn past_the_caps() -> [String; 2] {
        let head = "{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"label\":\"Blue\"}\n";
        let long = format!(
            "{head}{{\"name\":\"b.txt\",\"comment\":\"{}\"}}\n",
            "x".repeat(BESIDE_MAX_BYTES)
        );
        let many = (0..BESIDE_MAX_LINES).fold(head.to_string(), |mut text, n| {
            text.push_str("{\"name\":\"");
            text.push_str(&n.to_string());
            text.push_str(".txt\",\"label\":\"Red\"}\n");
            text
        });
        [long, many]
    }

    /// `len` bytes of noise, which doesn't compress, so packing it takes long enough for progress to be reported.
    pub(super) fn noise(len: usize) -> Vec<u8> {
        let mut seed = 0x9E37_79B9_u32;
        (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed.to_le_bytes()[0]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{add, fixture, marks, noise, past_the_caps};
    use super::*;
    use crate::archive::compress::testing::{lines_of, mark, zip_text};
    use crate::archive::extract::testing::Scratch;
    use crate::archive::pack::zip_time;
    use crate::archive::{Error as ArchiveError, Staged, archive_add};
    use crate::host::ipc::Channel;
    use crate::xray::DownloadMark;
    use glint_model::marks::Marks;
    use glint_model::marks::lines::Line;
    use glint_model::marks::lines::write_beside;
    use zip::DateTime;
    use zip::write::SimpleFileOptions;

    /// A zip at `path` holding `entries` as (name, bytes), a name ending in `/` a folder, the rest deflated, all dated
    /// 2 January 2020, and with a comment.
    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        zip.set_raw_comment(b"made for a test".to_vec().into()).unwrap();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::from_date_and_time(2020, 1, 2, 3, 4, 6).unwrap());
        for &(name, bytes) in entries {
            if name.ends_with('/') {
                zip.add_directory(name, options).unwrap();
            } else {
                zip.start_file(name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    /// The name, stored bytes and date of each entry of the zip, in the order it lists them.
    fn stored(zip: &Path) -> Vec<(String, Vec<u8>, Option<DateTime>)> {
        let mut zip = ZipArchive::new(File::open(zip).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index_raw(i).unwrap();
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                (entry.name().unwrap().into_owned(), bytes, entry.last_modified())
            })
            .collect()
    }

    fn names(entries: &[(String, Vec<u8>, Option<DateTime>)]) -> Vec<&str> {
        entries.iter().map(|(name, ..)| name.as_str()).collect()
    }

    #[test]
    fn files_and_a_folder_go_after_the_zips_entries_which_are_copied_as_they_were_stored() {
        let dir = Scratch::new("add-zip");
        let zip = dir.join("bundle.zip");
        write_zip(
            &zip,
            &[("a.txt", b"alpha alpha alpha"), ("dir/", b""), ("dir/b.txt", b"beta")],
        );
        let before = stored(&zip);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let photos = dir.join("photos");
        fs::create_dir_all(photos.join("empty")).unwrap();
        fs::write(photos.join("p.jpg"), "jpg").unwrap();
        let missing = dir.join("missing.txt");
        let (bytes, skipped) = add(&[&new, &photos, &missing], &zip).unwrap();
        assert_eq!(bytes, 6);
        assert_eq!(
            skipped.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
            [into_text(&missing)]
        );
        let after = stored(&zip);
        assert_eq!(after[..3], before[..], "names, bytes and dates as they were");
        assert_eq!(
            names(&after),
            [
                "a.txt",
                "dir/",
                "dir/b.txt",
                "new.txt",
                "photos/",
                "photos/empty/",
                "photos/p.jpg"
            ]
        );
        assert_eq!(zip_text(&zip, "new.txt").as_deref(), Some("new"));
        assert_eq!(zip_text(&zip, "photos/p.jpg").as_deref(), Some("jpg"));
        assert_eq!(zip_text(&zip, "a.txt").as_deref(), Some("alpha alpha alpha"));
        let modified = fs::metadata(&new).unwrap().modified().unwrap();
        assert_eq!(after[3].2, zip_time(modified), "dated as Compress dates a file");
        assert_eq!(
            ZipArchive::new(File::open(&zip).unwrap()).unwrap().comment(),
            b"made for a test"
        );
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    #[test]
    fn pack_archive_adds_in_the_tabs_lane_and_gives_the_archive_as_its_first_path() {
        let dir = Scratch::new("add-zip-staged");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let staged = crate::host::async_runtime::block_on(archive_add(
            vec![new],
            zip.clone(),
            "add".into(),
            Channel::new(|_| Ok(())),
        ))
        .unwrap();
        let expected = Staged {
            folder: into_text(&*dir),
            paths: vec![into_text(&zip)],
            skipped: Vec::new(),
            bytes: 3,
        };
        assert_eq!(staged, expected);
        assert_eq!(names(&stored(&zip)), ["a.txt", "new.txt"]);
    }

    #[test]
    fn a_downloaded_zip_keeps_its_mark_when_files_are_added_to_it() {
        let dir = Scratch::new("add-zip-marked");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        crate::xray::mark_downloaded(&zip).unwrap();
        let mark = DownloadMark::on(&zip);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        add(&[&new], &zip).unwrap();
        assert_eq!(names(&stored(&zip)), ["a.txt", "new.txt"]);
        assert_eq!(DownloadMark::on(&zip), mark);
    }

    #[test]
    fn a_name_taken_at_the_top_is_numbered_and_the_old_entry_is_kept_byte_for_byte() {
        let dir = Scratch::new("add-zip-names");
        let zip = dir.join("bundle.zip");
        write_zip(
            &zip,
            &[
                ("report.pdf", b"old report"),
                ("Photos/x.jpg", b"x"),
                ("NOTES.TXT", b"old notes"),
            ],
        );
        let before = stored(&zip);
        let new = dir.join("new");
        fs::create_dir_all(new.join("photos")).unwrap();
        fs::write(new.join("report.pdf"), "new report").unwrap();
        fs::write(new.join("photos").join("y.jpg"), "y").unwrap();
        fs::write(new.join("notes.txt"), "new notes").unwrap();
        add(
            &[&new.join("report.pdf"), &new.join("photos"), &new.join("notes.txt")],
            &zip,
        )
        .unwrap();
        let after = stored(&zip);
        assert_eq!(after[..3], before[..]);
        assert_eq!(
            names(&after)[3..],
            ["report (2).pdf", "photos (2)/", "photos (2)/y.jpg", "notes (2).txt"]
        );
        assert_eq!(zip_text(&zip, "report (2).pdf").as_deref(), Some("new report"));
        assert_eq!(zip_text(&zip, "photos (2)/y.jpg").as_deref(), Some("y"));
        assert_eq!(zip_text(&zip, "notes (2).txt").as_deref(), Some("new notes"));
        add(&[&new.join("report.pdf")], &zip).unwrap();
        assert_eq!(names(&stored(&zip)).last(), Some(&"report (3).pdf"));
        assert_eq!(stored(&zip)[..3], before[..]);
    }

    #[test]
    fn the_new_items_marks_join_the_zips_and_a_line_for_a_name_they_take_goes() {
        let dir = Scratch::new("add-zip-marks");
        let zip = dir.join("bundle.zip");
        let line = |name: &str, marks: Marks| Line {
            name: name.into(),
            marks,
            ..Default::default()
        };
        // b.txt and c.txt have lines but no entries, as an older tool may leave them.
        let top = write_beside(&Beside {
            version: 1,
            lines: vec![
                line("a.txt", marks(Some("Red"), &[])),
                line("b.txt", marks(Some("Blue"), &[])),
                line("C.txt", marks(None, &["old"])),
            ],
            ..Default::default()
        });
        write_zip(&zip, &[("a.txt", b"a"), (".glint-marks", top.as_bytes())]);
        let new = dir.join("new");
        fs::create_dir_all(new.join("f")).unwrap();
        fs::write(new.join("b.txt"), "b").unwrap();
        fs::write(new.join("c.txt"), "c").unwrap();
        fs::write(new.join("f").join("g.txt"), "g").unwrap();
        mark(&new.join("b.txt"), None, &["x"], None);
        mark(&new.join("f").join("g.txt"), Some("Green"), &[], None);
        // A sidecar on disk is the disk's, not the archive's.
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(".glint-marks"), "glint-marks 1\n").unwrap();
        let paths = [
            new.join("b.txt"),
            new.join("c.txt"),
            new.join("f"),
            other.join(".glint-marks"),
        ];
        add(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &zip).unwrap();
        assert_eq!(
            lines_of(&zip_text(&zip, ".glint-marks").unwrap()),
            [
                ("a.txt".to_string(), marks(Some("Red"), &[])),
                ("b.txt".to_string(), marks(None, &["x"]))
            ]
        );
        assert_eq!(
            lines_of(&zip_text(&zip, "f/.glint-marks").unwrap()),
            [("g.txt".to_string(), marks(Some("Green"), &[]))]
        );
        let after = stored(&zip);
        assert_eq!(
            names(&after),
            [
                "a.txt",
                "b.txt",
                "c.txt",
                "f/",
                "f/g.txt",
                ".glint-marks",
                "f/.glint-marks"
            ]
        );
        // Unmarked items that take no name with a line leave the zip's marks as they are stored.
        fs::write(new.join("d.txt"), "d").unwrap();
        add(&[&new.join("d.txt")], &zip).unwrap();
        let again = stored(&zip);
        assert_eq!(again[..after.len()], after[..]);
        assert_eq!(names(&again).last(), Some(&"d.txt"));
    }

    #[test]
    fn files_for_a_zip_with_a_password_protected_entry_wait_for_the_password() {
        let dir = Scratch::new("add-zip-encrypted");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        for name in ["aes.zip", "zipcrypto.zip"] {
            let zip = fixture(name, &dir);
            let before = fs::read(&zip).unwrap();
            let result = add(&[&new], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Failure(Failure::EncryptedList(_)))),
                "{name}: {result:?}"
            );
            assert_eq!(fs::read(&zip).unwrap(), before, "{name}");
        }
    }

    #[test]
    fn a_file_that_is_no_archive_is_refused() {
        let dir = Scratch::new("add-zip-no-archive");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let text = dir.join("notes.zip");
        fs::write(&text, "not a zip at all").unwrap();
        let result = add(&[&new], &text);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&text).unwrap(), b"not a zip at all");
    }

    #[test]
    fn a_folder_that_went_is_left_out_of_a_zip_and_a_7z_alike() {
        use crate::archive::pack::{Tally, items_of};
        use crate::archive::pack_sevenz::seven_z_items;
        use crate::archive::packing::Pace;
        use sevenz_rust2::ArchiveWriter;
        use std::io::Cursor;
        use std::sync::atomic::AtomicBool;

        let dir = Scratch::new("compress-gone-folder");
        let folder = dir.join("gone");
        fs::create_dir(&folder).unwrap();
        let (items, skipped) = items_of(std::slice::from_ref(&folder));
        assert!(skipped.is_empty() && items.len() == 1 && items[0].dir);
        // Gone between being gathered and being written, as a folder may be.
        fs::remove_dir(&folder).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(0, &cancel, &|_: u64, _: u64| {});
        let pace = Pace::of(&items, PackLevel::Normal);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut left_out = Vec::new();
        assert_eq!(
            zip_items(&mut zip, &items, None, &pace, &tally, &mut left_out).unwrap(),
            0
        );
        assert_eq!(left_out.len(), 1, "the zip reports the folder");
        let mut seven = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        let mut left_out = Vec::new();
        assert_eq!(
            seven_z_items(&mut seven, &items, None, &pace, &tally, &mut left_out).unwrap(),
            0
        );
        assert_eq!(left_out.len(), 1, "the 7z reports the folder");
    }

    #[test]
    fn a_cancel_part_way_leaves_the_zip_as_it_was_and_no_temp_file() {
        let dir = Scratch::new("add-zip-cancel");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let big = dir.join("big.bin");
        fs::write(&big, noise(32 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let result = std::thread::scope(|scope| {
            // Once the new archive is begun, however fast the PC is.
            scope.spawn(|| {
                while fs::read_dir(&*dir).unwrap().count() < 3 {
                    std::thread::yield_now();
                }
                cancel.store(true, Ordering::Relaxed);
            });
            add_to(std::slice::from_ref(&big), &zip, &cancel, &|_, _| {})
        });
        assert!(
            matches!(result, Err(ArchiveError::Compress(CompressError::Cancelled))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    #[test]
    fn a_panic_in_the_writer_leaves_the_archive_as_it_was_and_no_temp_file() {
        let dir = Scratch::new("add-panic");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let result = rewrite(
            &zip,
            &Stamp::of(&zip).unwrap(),
            &AtomicBool::new(false),
            |file| {
                file.write_all(b"half a zip")?;
                panic!("the writer failed part way");
            },
            |_| Ok(()),
        );
        assert!(
            matches!(result, Err(ArchiveError::Compress(CompressError::CompressorPanicked))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    #[test]
    fn a_cancel_once_all_is_written_leaves_the_archive_as_it_was() {
        let dir = Scratch::new("add-cancel-late");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let cancel = AtomicBool::new(false);
        let result = rewrite(
            &zip,
            &Stamp::of(&zip).unwrap(),
            &cancel,
            |file| Ok(file.write_all(b"the new archive")?),
            |_| {
                cancel.store(true, Ordering::Relaxed);
                Ok(())
            },
        );
        assert!(
            matches!(result, Err(ArchiveError::Compress(CompressError::Cancelled))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    #[test]
    fn an_archive_written_by_another_program_meanwhile_keeps_that_write() {
        let dir = Scratch::new("add-changed");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let stamp = Stamp::of(&zip).unwrap();
        let result = rewrite(
            &zip,
            &stamp,
            &AtomicBool::new(false),
            |file| {
                // Another program appends to the archive while the new one is written.
                fs::OpenOptions::new().append(true).open(&zip)?.write_all(b"more")?;
                file.write_all(b"the new archive")?;
                Ok(())
            },
            |_| Ok(()),
        );
        assert!(matches!(result, Err(ArchiveError::Add(Error::Changed))), "{result:?}");
        assert!(fs::read(&zip).unwrap().ends_with(b"more"), "the other write is kept");
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    /// The swap is tried again only while another program may hold the archive: one that changed stays changed.
    #[test]
    fn only_a_swap_refused_for_a_held_archive_is_tried_again() {
        use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
        let held = io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION.0.cast_signed());
        assert!(WriteError::Add(Error::Swap(held)).is_transient());
        assert!(!WriteError::Add(Error::Changed).is_transient());
        assert!(!WriteError::Add(Error::Swap(io::ErrorKind::NotFound.into())).is_transient());
    }

    #[test]
    fn a_damaged_zip_or_one_with_two_entries_under_one_name_is_refused() {
        let dir = Scratch::new("add-zip-damaged");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a"), ("b.txt", b"b")]);
        let whole = fs::read(&zip).unwrap();
        // Its list of files, at its end, cut short.
        let cut = &whole[..whole.len() - 60];
        fs::write(&zip, cut).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), cut);
        // Both names, in its headers and its list, made the same.
        let mut twins = whole.clone();
        for at in 0..twins.len() - 4 {
            if &twins[at..at + 5] == b"b.txt" {
                twins[at] = b'a';
            }
        }
        fs::write(&zip, &twins).unwrap();
        let result = add(&[&new], &zip);
        assert!(matches!(result, Err(ArchiveError::Add(Error::SameNames))), "{result:?}");
        assert_eq!(fs::read(&zip).unwrap(), twins);
    }

    #[test]
    fn a_damaged_header_of_a_zip_entry_without_data_is_refused_as_damage() {
        let dir = Scratch::new("add-zip-damaged-header");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"alpha"), ("empty/", b"")]);
        let mut damaged = fs::read(&zip).unwrap();
        // The folder's local header, which no check before the copy reads, as the folder has no data.
        let headers: Vec<usize> = (0..damaged.len() - 4)
            .filter(|&at| &damaged[at..at + 4] == b"PK\x03\x04")
            .collect();
        assert_eq!(headers.len(), 2);
        damaged[headers[1] + 3] = 0;
        fs::write(&zip, &damaged).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), damaged);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    /// A merged top `.glint-marks` would lose the lines past the caps of what is read, so a zip whose own goes past
    /// them, by its bytes or its lines, is left as it was.
    #[test]
    fn a_zip_whose_top_marks_go_past_the_caps_is_refused_and_left_as_it_was() {
        let dir = Scratch::new("add-zip-big-marks");
        let new = dir.join("a.txt");
        fs::write(&new, "new").unwrap();
        mark(&new, Some("Red"), &[], None);
        for (at, top) in past_the_caps().iter().enumerate() {
            let zip = dir.join(format!("bundle-{at}.zip"));
            write_zip(&zip, &[("b.txt", b"b"), (".glint-marks", top.as_bytes())]);
            let before = fs::read(&zip).unwrap();
            let result = add(&[&new], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::MarksTooBig))),
                "{at}: {result:?}"
            );
            assert_eq!(fs::read(&zip).unwrap(), before);
        }
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    /// The bytes of the entry `name` of the zip, as it holds them.
    fn entry_bytes(zip: &Path, name: &str) -> Vec<u8> {
        let mut zip = ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut bytes = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    }

    /// A top `.glint-marks` that isn't UTF-8 stays as it is stored when nothing new goes into it, and a merge that
    /// would write it again is refused. It was read with replacement characters and written back with them.
    #[test]
    fn a_zip_whose_top_marks_arent_utf8_keeps_them_whole_or_is_left_as_it_was() {
        let dir = Scratch::new("add-zip-marks-not-text");
        let zip = dir.join("bundle.zip");
        // "café" in Latin-1, as another program may write it.
        let top: &[u8] = b"{\"glint-marks\":1}\n{\"name\":\"b.txt\",\"comment\":\"caf\xe9\"}\n";
        write_zip(&zip, &[("b.txt", b"b"), (".glint-marks", top)]);
        let plain = dir.join("c.txt");
        fs::write(&plain, "c").unwrap();
        add(&[&plain], &zip).unwrap();
        assert_eq!(entry_bytes(&zip, ".glint-marks"), top);

        let marked = dir.join("a.txt");
        fs::write(&marked, "a").unwrap();
        mark(&marked, Some("Red"), &[], None);
        let before = fs::read(&zip).unwrap();
        let result = add(&[&marked], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Add(Error::MarksNotText))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    /// A merge keeps the lines it can't read of every top `.glint-marks`, as they are. Only the first entry's were
    /// kept.
    #[test]
    fn a_merge_keeps_the_lines_it_cannot_read_of_every_top_marks_entry() {
        let dir = Scratch::new("add-zip-marks-unread");
        let zip = dir.join("bundle.zip");
        let first = "{\"glint-marks\":1}\nnot a line of the first\n{\"name\":\"b.txt\",\"label\":\"Blue\"}\n";
        let second = "{\"glint-marks\":1}\nnot a line of the second\n";
        write_zip(
            &zip,
            &[
                ("b.txt", b"b"),
                (".glint-marks", first.as_bytes()),
                (".GLINT-MARKS", second.as_bytes()),
            ],
        );
        let marked = dir.join("a.txt");
        fs::write(&marked, "a").unwrap();
        mark(&marked, Some("Red"), &[], None);
        add(&[&marked], &zip).unwrap();
        let text = zip_text(&zip, ".glint-marks").unwrap();
        assert_eq!(
            read_beside(&text).unread,
            ["not a line of the first", "not a line of the second"]
        );
        assert_eq!(
            lines_of(&text),
            [
                ("a.txt".to_string(), marks(Some("Red"), &[])),
                ("b.txt".to_string(), marks(Some("Blue"), &[]))
            ]
        );
        assert_eq!(
            zip_text(&zip, ".GLINT-MARKS"),
            None,
            "the merged entry takes the place of both"
        );
    }

    #[test]
    fn damaged_marks_at_the_top_of_a_zip_are_refused_as_damage() {
        let dir = Scratch::new("add-zip-damaged-marks");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        // Deflate stores noise as it is, so a byte changed in it fails the CRC of the marks and no other check.
        let noise = noise(4096);
        write_zip(&zip, &[("a.txt", b"a"), (".glint-marks", &noise)]);
        let mut damaged = fs::read(&zip).unwrap();
        let at = damaged.windows(8).position(|w| w == &noise[2048..2056]).unwrap();
        damaged[at] ^= 0x55;
        fs::write(&zip, &damaged).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), damaged);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    #[test]
    fn the_archive_a_folder_holding_it_or_something_in_it_is_not_added_to_it() {
        let dir = Scratch::new("add-zip-itself");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let other = dir.join("other.zip");
        write_zip(&other, &[("b.txt", b"b")]);
        let before = fs::read(&zip).unwrap();
        for path in [zip.clone(), dir.to_path_buf(), zip.join("a.txt")] {
            let result = add(&[&path], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::Itself))),
                "{path:?}: {result:?}"
            );
        }
        let result = add(&[&other.join("b.txt")], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Fsx(fsx::Error::ReadOnlyArchive))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
    }

    #[test]
    fn an_archive_inside_an_archive_or_a_read_only_one_is_refused() {
        let dir = Scratch::new("add-zip-read-only");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("inner.zip", b"PK\x05\x06")]);
        let result = add(&[&new], &zip.join("inner.zip"));
        assert!(
            matches!(result, Err(ArchiveError::Fsx(fsx::Error::ReadOnlyArchive))),
            "{result:?}"
        );
        let before = fs::read(&zip).unwrap();
        let mut permissions = fs::metadata(&zip).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&zip, permissions).unwrap();
        let result = add(&[&new], &zip);
        assert!(matches!(result, Err(ArchiveError::Add(Error::ReadOnly))), "{result:?}");
        assert_eq!(fs::read(&zip).unwrap(), before);
    }
}
