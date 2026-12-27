//! Archives split into files of a fixed size, named as 7-Zip names them (`photos.7z.001`, `photos.7z.002`…). One after
//! another they are the archive, so a program without this joins them with a plain copy.

use crate::fsx;
use glint_model::archives::split_name;
use glint_model::paths::into_text;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The most parts an archive is split into: their number has three digits.
pub(super) const MOST_PARTS: usize = 999;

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
    (0..MOST_PARTS)
        .map_while(|n| {
            let path = part_path(base, n);
            let found = fsx::stat(&path).filter(|found| !found.dir)?;
            Some((path, found.size, found.modified))
        })
        .collect()
}

/// The size of all the parts of the archive whose first part is `path`, and the date of the latest. None when `path`
/// isn't named like a first part, or isn't there.
pub(super) fn stamp(path: &Path) -> Option<(u64, i64)> {
    let parts = parts_of(&base_of(path)?);
    let latest = parts.iter().map(|&(_, _, date)| date).max()?;
    Some((parts.iter().map(|&(_, size, _)| size).sum(), latest))
}

/// The name of the part that would come after those that are there of the archive whose first part is `path`, for one
/// that can't be read: it may be the one that is missing.
pub(super) fn next_missing(path: &Path) -> Option<String> {
    let base = base_of(path)?;
    let next = part_path(&base, parts_of(&base).len());
    Some(into_text(next.file_name()?))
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
                return Err(io::ErrorKind::FileTooLarge.into());
            };
            self.open = Some((n, file));
        }
        match &mut self.open {
            Some((_, file)) => Ok(file),
            None => Err(io::ErrorKind::NotFound.into()),
        }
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
            if !self.base.exists() && fs::rename(&only, &self.base).is_ok() {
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
        // A seek may leave a gap behind the end, and the parts in it have to be there, full.
        while self.made < n {
            let size = self.size;
            self.part(self.made)?.set_len(size)?;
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
        assert_eq!(next_missing(&files[0]).unwrap(), "a.zip.004");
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
    fn more_parts_than_three_digits_name_are_refused() {
        let dir = Scratch::new("parts-many");
        let mut writer = PartsWriter::new(&dir.join("a.zip"), 1);
        let failed = writer.write_all(&[1; 1001]).unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::FileTooLarge);
        writer.discard();
        assert_eq!(names(&dir), [""; 0]);
    }
}
