//! Archives split into files of a fixed size, named as 7-Zip names them (`photos.7z.001`, `photos.7z.002`…). One after
//! another they are the archive, so a program without this joins them with a plain copy.

use super::Unreadable;
use super::read::Format;
use crate::fsx;
use glint_model::archives::split_name;
use glint_model::paths::into_text;
use glint_win::files::move_no_replace;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The most parts an archive is split into. After 999 comes 1000, as in 7-Zip.
pub(super) const MOST_PARTS: usize = 9999;
/// The most parts an archive is read from.
const MOST_READ: usize = 99_999;

/// The path of part `n` (from 0) of the archive at `base`.
fn part_path(base: &Path, n: usize) -> PathBuf {
    let mut path = base.as_os_str().to_owned();
    path.push(format!(".{:03}", n + 1));
    path.into()
}

/// The archive that the file at `path` is the first part of. None for any other name.
fn base_of(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    split_name(name).map(|archive| path.with_file_name(archive))
}

/// The parts that are there of the archive whose first part is `first`, up to the first one missing, each with its
/// size and its date in Unix milliseconds.
fn parts_of(base: &Path) -> Vec<(PathBuf, u64, i64)> {
    (0..MOST_READ)
        .map_while(|n| {
            let path = part_path(base, n);
            let found = fsx::stat(&path).filter(|found| !found.dir)?;
            Some((path, found.size, found.modified))
        })
        .collect()
}

/// The files of the split archive whose first part is `path`, up to the first one missing. Empty for any other file.
pub(super) fn part_files(path: &Path) -> Vec<PathBuf> {
    let parts = base_of(path).map(|base| parts_of(&base)).unwrap_or_default();
    parts.into_iter().map(|(part, ..)| part).collect()
}

/// The size of all the parts of the archive whose first part is `path`, and a number made of the sizes and dates of each,
/// which another part in place of one changes. None when `path` isn't named like a first part, or isn't there.
pub(super) fn stamp(path: &Path) -> Option<(u64, i64)> {
    let parts = parts_of(&base_of(path)?);
    (!parts.is_empty()).then(|| {
        parts.iter().fold((0, 0), |(all, mixed), &(_, size, date)| {
            let mixed = i64::wrapping_mul(mixed, 1_000_003).wrapping_add(date);
            (all + size, mixed.wrapping_mul(1_000_003).wrapping_add_unsigned(size))
        })
    })
}

/// What is wrong with the parts of the archive whose first part is `path`, for one that can't be read. None when it
/// isn't split, and when nothing can be said of its parts: a last part that is smaller than the others is the end.
pub(super) fn fault(path: &Path) -> Option<Unreadable> {
    let base = base_of(path)?;
    let parts = parts_of(&base);
    let (first, _) = parts.split_first()?;
    let (last, middle) = parts.split_last()?;
    let name = |part: &Path| part.file_name().map(into_text);
    if let Some(odd) = middle.iter().find(|part| part.1 != first.1) {
        return name(&odd.0).map(Unreadable::PartOdd);
    }
    if last.1 > first.1 {
        return name(&last.0).map(Unreadable::PartOdd);
    }
    let mut head = Vec::new();
    File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    let begins = Format::detect(&head).is_some();
    (last.1 == first.1 && begins)
        .then(|| name(&part_path(&base, parts.len())).map(Unreadable::PartMissing))
        .flatten()
}

/// An archive's bytes: one file's, or those of its parts one after another.
pub(super) struct ArchiveFile {
    /// Where each part begins, and where it is. One entry for a file that isn't split.
    parts: Vec<(u64, PathBuf)>,
    len: u64,
    pos: u64,
    /// The part that is open, and where in it the next read is.
    open: (usize, File, u64),
}

impl ArchiveFile {
    /// Opens the archive at `path`, with all its parts when it is the first of some.
    ///
    /// # Errors
    ///
    /// When `path` can't be opened.
    pub(super) fn open(path: &Path) -> io::Result<ArchiveFile> {
        let file = File::open(path)?;
        let mut parts = Vec::new();
        let mut len = 0;
        for (part, size, _) in base_of(path).map(|base| parts_of(&base)).unwrap_or_default() {
            parts.push((len, part));
            len += size;
        }
        if parts.len() < 2 {
            parts = vec![(0, path.to_path_buf())];
            len = file.metadata()?.len();
        }
        Ok(ArchiveFile {
            parts,
            len,
            pos: 0,
            open: (0, file, 0),
        })
    }

    /// The archive's size in bytes, all its parts together.
    pub(super) fn len(&self) -> u64 {
        self.len
    }
}

impl Read for ArchiveFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // The last part that begins at or before the place, which is behind the end of it at the archive's end.
        let at = self
            .parts
            .partition_point(|&(start, _)| start <= self.pos)
            .saturating_sub(1);
        let Some((start, path)) = self.parts.get(at) else {
            return Ok(0);
        };
        if self.open.0 != at {
            self.open = (at, File::open(path)?, 0);
        }
        let inside = self.pos - start;
        if self.open.2 != inside {
            self.open.1.seek(SeekFrom::Start(inside))?;
            self.open.2 = inside;
        }
        // Never into bytes that belong to the next part, should this one have grown since.
        let room = match self.parts.get(at + 1) {
            Some((next, _)) => usize::try_from(next - self.pos).unwrap_or(usize::MAX).min(buf.len()),
            None => buf.len(),
        };
        let n = self.open.1.read(buf.get_mut(..room).unwrap_or_default())?;
        self.open.2 += n as u64;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ArchiveFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.pos.checked_add_signed(by),
        };
        self.pos = pos.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

/// `name` in `folder`, numbered ("photos (2).zip") until neither it nor any part of it is there.
///
/// # Errors
///
/// When `folder` can't be read, or every number is taken.
pub(super) fn free_base(folder: &Path, name: &str) -> Result<PathBuf, fsx::Error> {
    let mut taken = HashSet::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let name = into_text(entry.file_name()).to_lowercase();
        if let Some((archive, number)) = name.rsplit_once('.')
            && number.len() >= 3
            && number.bytes().all(|digit| digit.is_ascii_digit())
        {
            taken.insert(archive.to_string());
        }
        taken.insert(name);
    }
    (1..10_000)
        .map(|n| fsx::numbered(name, fsx::NewItem::File, n))
        .find(|free| !taken.contains(&into_text(free).to_lowercase()))
        .map(|free| folder.join(free))
        .ok_or(fsx::Error::NoFreeName)
}

/// Writes an archive into parts of a fixed size, each made when the archive reaches it.
pub(super) struct PartsWriter {
    base: PathBuf,
    size: u64,
    /// How many parts are made.
    made: usize,
    len: u64,
    pos: u64,
    /// The part that is open.
    open: Option<(usize, File)>,
    /// It would have taken more than [`MOST_PARTS`].
    overrun: bool,
}

impl PartsWriter {
    /// Parts of `size` bytes for the archive at `base`, of which nothing is there yet.
    pub(super) fn new(base: &Path, size: u64) -> PartsWriter {
        PartsWriter {
            base: base.to_path_buf(),
            size: size.max(1),
            made: 0,
            len: 0,
            pos: 0,
            open: None,
            overrun: false,
        }
    }

    /// Part `n`, open for writing, made when it is the next. Never writes into a file that was there before.
    ///
    /// # Errors
    ///
    /// When it can't be made or opened, or would be one too many.
    fn part(&mut self, n: usize) -> io::Result<&mut File> {
        if self.open.as_ref().is_none_or(|(open, _)| *open != n) {
            if let Some((_, file)) = self.open.take() {
                file.sync_all()?;
            }
            let path = part_path(&self.base, n);
            let file = if n < self.made {
                OpenOptions::new().write(true).open(path)?
            } else if n < MOST_PARTS {
                let file = File::create_new(path)?;
                self.made = n + 1;
                file
            } else {
                self.overrun = true;
                return Err(io::ErrorKind::FileTooLarge.into());
            };
            self.open = Some((n, file));
        }
        match &mut self.open {
            Some((_, file)) => Ok(file),
            None => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// Whether it failed because it would have taken too many parts.
    pub(super) fn is_overrun(&self) -> bool {
        self.overrun
    }

    /// The files that were made, once everything is written. An archive that fits into one part gets the name of one
    /// that isn't split, when that is free.
    ///
    /// # Errors
    ///
    /// When the last part can't be written to the disk.
    pub(super) fn finish(&mut self) -> io::Result<Vec<PathBuf>> {
        if let Some((_, file)) = self.open.take() {
            file.sync_all()?;
        }
        if self.made == 1 {
            let only = part_path(&self.base, 0);
            // Refused when something has the name by now, and then it stays the only part.
            if move_no_replace(&only, &self.base).is_ok() {
                self.made = 0;
                return Ok(vec![self.base.clone()]);
            }
        }
        Ok((0..self.made).map(|n| part_path(&self.base, n)).collect())
    }

    /// Deletes the parts made so far, for an archive that failed.
    pub(super) fn discard(&mut self) {
        self.open = None;
        for n in 0..self.made {
            fsx::tidy(fs::remove_file(part_path(&self.base, n)));
        }
        self.made = 0;
    }
}

impl Write for PartsWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = usize::try_from(self.pos / self.size).unwrap_or(usize::MAX);
        let inside = self.pos % self.size;
        let room = usize::try_from(self.size - inside).unwrap_or(usize::MAX).min(buf.len());
        // A seek may leave a gap behind the end. Then the part that was the last is full too, and so are those in it.
        if n >= self.made {
            for full in self.made.saturating_sub(1)..n {
                let size = self.size;
                self.part(full)?.set_len(size)?;
            }
        }
        let file = self.part(n)?;
        file.seek(SeekFrom::Start(inside))?;
        let written = file.write(buf.get(..room).unwrap_or_default())?;
        self.pos += written as u64;
        self.len = self.len.max(self.pos);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for PartsWriter {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::End(by) => self.len.checked_add_signed(by),
            SeekFrom::Current(by) => self.pos.checked_add_signed(by),
        };
        self.pos = pos.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| into_text(entry.unwrap().file_name()))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn what_is_written_into_parts_reads_back_as_one_file() {
        let dir = Scratch::new("parts");
        let base = dir.join("a.zip");
        let bytes: Vec<u8> = (0..2500u32).map(|n| n.to_le_bytes()[0]).collect();
        let mut writer = PartsWriter::new(&base, 1000);
        // The first bytes last, as a 7z's header is written.
        writer.seek(SeekFrom::Start(32)).unwrap();
        writer.write_all(&bytes[32..]).unwrap();
        writer.seek(SeekFrom::Start(0)).unwrap();
        writer.write_all(&bytes[..32]).unwrap();
        assert_eq!(writer.seek(SeekFrom::End(0)).unwrap(), 2500);
        let files = writer.finish().unwrap();
        assert_eq!(names(&dir), ["a.zip.001", "a.zip.002", "a.zip.003"]);
        assert_eq!(files.len(), 3);
        assert_eq!(fs::metadata(&files[0]).unwrap().len(), 1000);
        assert_eq!(fs::metadata(&files[2]).unwrap().len(), 500);

        let mut file = ArchiveFile::open(&files[0]).unwrap();
        assert_eq!(file.len(), 2500);
        let mut back = Vec::new();
        file.read_to_end(&mut back).unwrap();
        assert_eq!(back, bytes);
        file.seek(SeekFrom::Start(990)).unwrap();
        let mut across = [0; 20];
        file.read_exact(&mut across).unwrap();
        assert_eq!(across, bytes[990..1010]);
        file.seek(SeekFrom::End(-10)).unwrap();
        back.clear();
        file.read_to_end(&mut back).unwrap();
        assert_eq!(back, bytes[2490..]);
        file.seek(SeekFrom::Start(9000)).unwrap();
        assert_eq!(file.read(&mut across).unwrap(), 0, "nothing past the end");
        assert_eq!(stamp(&files[0]).unwrap().0, 2500);
    }

    #[test]
    fn a_gap_behind_the_last_part_leaves_no_part_short() {
        let dir = Scratch::new("parts-gap");
        let mut writer = PartsWriter::new(&dir.join("a.7z"), 1000);
        writer.write_all(&[1; 500]).unwrap();
        writer.seek(SeekFrom::Start(2500)).unwrap();
        writer.write_all(&[2; 10]).unwrap();
        let sizes = writer
            .finish()
            .unwrap()
            .into_iter()
            .map(|part| fs::metadata(part).unwrap().len());
        assert_eq!(sizes.collect::<Vec<_>>(), [1000, 1000, 510]);
    }

    /// Writes files of `sizes` bytes as the parts of `base`. The first begins like a zip.
    fn parts(base: &Path, sizes: &[usize]) -> PathBuf {
        for (n, &size) in sizes.iter().enumerate() {
            let mut bytes = vec![7; size];
            if n == 0 {
                bytes[..4].copy_from_slice(b"PK\x03\x04");
            }
            fs::write(part_path(base, n), bytes).unwrap();
        }
        part_path(base, 0)
    }

    #[test]
    fn the_part_that_is_wrong_is_the_one_that_is_named() {
        let dir = Scratch::new("parts-fault");
        let said = |name: &str, sizes: &[usize]| fault(&parts(&dir.join(name), sizes));
        let odd = |name: &str| Some(Unreadable::PartOdd(name.into()));
        assert_eq!(said("cut.zip", &[100, 100, 50, 100]), odd("cut.zip.003"));
        assert_eq!(said("other.zip", &[100, 100, 200]), odd("other.zip.003"));
        let missing = Some(Unreadable::PartMissing("short.zip.003".into()));
        assert_eq!(said("short.zip", &[100, 100]), missing);
        // The last one is there, so what is wrong is something else.
        assert_eq!(said("whole.zip", &[100, 100, 50]), None);
        let text = parts(&dir.join("text.zip"), &[100]);
        fs::write(&text, "only some words").unwrap();
        assert_eq!(fault(&text), None);
        assert_eq!(fault(&dir.join("a.zip")), None);
    }

    #[test]
    fn another_part_in_place_of_one_changes_the_stamp() {
        let dir = Scratch::new("parts-stamp");
        let first = parts(&dir.join("a.zip"), &[100, 100, 100]);
        let before = stamp(&first).unwrap();
        // Older than the others, and as big.
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        let file = OpenOptions::new().write(true).open(dir.join("a.zip.002")).unwrap();
        file.set_modified(old).unwrap();
        let after = stamp(&first).unwrap();
        assert_eq!((before.0, after.0), (300, 300));
        assert_ne!(before, after);
    }

    #[test]
    fn an_archive_of_more_than_999_parts_reads_to_its_end() {
        let dir = Scratch::new("parts-thousand");
        let mut writer = PartsWriter::new(&dir.join("a.zip"), 2);
        let bytes: Vec<u8> = (0..2101u32).map(|n| n.to_le_bytes()[0]).collect();
        writer.write_all(&bytes).unwrap();
        let files = writer.finish().unwrap();
        assert_eq!(files.last(), Some(&dir.join("a.zip.1051")));
        let mut back = Vec::new();
        ArchiveFile::open(&files[0]).unwrap().read_to_end(&mut back).unwrap();
        assert!(back == bytes);
    }

    #[test]
    fn the_one_part_keeps_its_number_when_the_name_is_taken_by_now() {
        let dir = Scratch::new("parts-taken");
        let base = dir.join("a.zip");
        let mut writer = PartsWriter::new(&base, 1000);
        writer.write_all(b"new").unwrap();
        fs::write(&base, "mine").unwrap();
        assert_eq!(writer.finish().unwrap(), [dir.join("a.zip.001")]);
        assert_eq!(fs::read(&base).unwrap(), b"mine");
    }

    #[test]
    fn an_archive_that_fits_one_part_isnt_split() {
        let dir = Scratch::new("parts-one");
        let base = dir.join("a.7z");
        let mut writer = PartsWriter::new(&base, 1000);
        writer.write_all(&[1; 1000]).unwrap();
        assert_eq!(writer.finish().unwrap(), [base]);
        assert_eq!(names(&dir), ["a.7z"]);
    }

    #[test]
    fn a_file_that_is_there_is_never_written_into() {
        let dir = Scratch::new("parts-there");
        fs::write(dir.join("a.zip.002"), "mine").unwrap();
        let base = dir.join("a.zip");
        let mut writer = PartsWriter::new(&base, 10);
        let failed = writer.write_all(&[1; 30]).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::AlreadyExists);
        writer.discard();
        assert_eq!(names(&dir), ["a.zip.002"]);
        assert_eq!(fs::read(dir.join("a.zip.002")).unwrap(), b"mine");
    }

    #[test]
    fn a_name_with_a_part_left_over_is_not_free() {
        let dir = Scratch::new("parts-free");
        assert_eq!(free_base(&dir, "a.zip").unwrap(), dir.join("a.zip"));
        fs::write(dir.join("A.zip.002"), "").unwrap();
        assert_eq!(free_base(&dir, "a.zip").unwrap(), dir.join("a (2).zip"));
        fs::write(dir.join("a (2).zip"), "").unwrap();
        assert_eq!(free_base(&dir, "a.zip").unwrap(), dir.join("a (3).zip"));
    }

    #[test]
    fn too_many_parts_are_refused_and_said_to_be() {
        let dir = Scratch::new("parts-many");
        let mut writer = PartsWriter::new(&dir.join("a.zip"), 1);
        assert!(writer.write_all(&vec![1; MOST_PARTS]).is_ok() && !writer.is_overrun());
        assert!(writer.write_all(&[1]).is_err() && writer.is_overrun());
        writer.discard();
        assert_eq!(names(&dir), [""; 0]);
    }
}
