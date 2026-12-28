//! Checking a copy against its original by BLAKE3, with the copy read from the disk past Windows' cache.

use super::{FileError, Job, exact};
use std::cell::RefCell;
use std::io::Read;
use std::path::Path;

/// The bytes read at a time.
const CHUNK: usize = 1 << 20;
/// A page, the buffer's alignment, which suits a read past Windows' cache from a disk with sectors of up to 4 KB.
const PAGE: usize = 4096;

/// `CHUNK` bytes that start on a page, in an allocation a page larger.
struct AlignedBuf(Vec<u8>);

impl AlignedBuf {
    /// A zeroed buffer.
    ///
    /// # Errors
    ///
    /// When memory for it runs out ([`FileError::OutOfMemory`]).
    fn new() -> Result<Self, FileError> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(CHUNK + PAGE)
            .map_err(|_| FileError::OutOfMemory)?;
        bytes.resize(CHUNK + PAGE, 0);
        Ok(Self(bytes))
    }

    /// The `CHUNK` bytes from the first page boundary on.
    fn as_mut_slice(&mut self) -> &mut [u8] {
        let skipped = (PAGE - self.0.as_ptr().addr() % PAGE) % PAGE;
        &mut self.0[skipped..skipped + CHUNK]
    }
}

thread_local! {
    /// Each copying thread's buffer, kept for its next file, so that a job of many files allocates it once.
    static BUF: RefCell<Option<AlignedBuf>> = const { RefCell::new(None) };
}

/// Whether a copy reads the same as its original: the copy read from the disk itself (past Windows'
/// cache, which would answer with what was written), both by BLAKE3.
///
/// # Errors
///
/// When either file can't be read, or the job is stopped.
pub(super) fn same(original: &Path, copy: &Path, job: &Job) -> Result<bool, FileError> {
    let a = hash(original, false, job)?;
    let b = hash(copy, true, job)?;
    Ok(a == b)
}

/// Whether the file at `copy` is what is left of a copy of `original` that was cut off: as much of it as there is, begins
/// like the original, and the rest is zeros. So nothing is in it that the original doesn't have. False for a whole one.
///
/// # Errors
///
/// When either file can't be read, or the job is stopped.
pub(super) fn is_half(original: &Path, copy: &Path, job: &Job) -> Result<bool, FileError> {
    let (mut original, mut copy) = (
        exact::open(original, std::fs::File::options().read(true))?,
        exact::open(copy, std::fs::File::options().read(true))?,
    );
    let (whole, there) = (original.metadata()?.len(), copy.metadata()?.len());
    if there > whole {
        return Ok(false);
    }
    // No bigger than the file: there may be many small ones.
    let size = usize::try_from(there).map_or(CHUNK, |there| there.clamp(1, CHUNK));
    let (mut a, mut b) = (vec![0; size], vec![0; size]);
    let mut differs = false;
    loop {
        if job.stop() {
            return Err(FileError::Cancelled);
        }
        let read = fill(&mut copy, &mut b)?;
        let b = &b[..read];
        if read == 0 {
            return Ok(differs || there < whole);
        }
        let same = if differs {
            0
        } else {
            let known = fill(&mut original, &mut a[..read])?;
            b.iter().zip(&a[..known]).take_while(|(b, a)| a == b).count()
        };
        differs |= same < read;
        if b[same..].iter().any(|&byte| byte != 0) {
            return Ok(false);
        }
    }
}

/// Reads into `buffer` until it is full or the file ends: how much there is in it.
///
/// # Errors
///
/// When the file can't be read.
fn fill(file: &mut std::fs::File, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    Ok(filled)
}

/// BLAKE3 of the file, read from the disk past Windows' cache when `from_disk` is set.
///
/// # Errors
///
/// When the file can't be opened or read, memory for the buffer runs out, or the job is stopped.
fn hash(path: &Path, from_disk: bool, job: &Job) -> Result<blake3::Hash, FileError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // FILE_FLAG_NO_BUFFERING reads whole sectors into a buffer aligned to them: a page-aligned one, in
    // a multiple of 4 KB.
    if from_disk {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x2000_0000);
    }
    let mut file = exact::open(path, &options)?;
    BUF.with(|slot| {
        let mut guard = slot.borrow_mut();
        let buffer = match &mut *guard {
            Some(buffer) => buffer,
            empty => empty.insert(AlignedBuf::new()?),
        }
        .as_mut_slice();
        let mut hasher = blake3::Hasher::new();
        loop {
            if job.stop() {
                return Err(FileError::Cancelled);
            }
            match file.read(buffer)? {
                0 => return Ok(hasher.finalize()),
                n => hasher.update(&buffer[..n]),
            };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_beginning_of_the_original_is_half_of_it() {
        let dir = std::env::temp_dir().join(format!("glint-half-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (original, copy) = (dir.join("original"), dir.join("copy"));
        let job = Job::new(super::super::JobView::default(), Vec::new(), std::path::PathBuf::new());
        let mut long = vec![7; CHUNK + 10];
        long[CHUNK + 9] = 8;
        let zeros_after = |count: usize| {
            let mut bytes = long.clone();
            bytes[count..].fill(0);
            bytes
        };
        let changed = |at: usize| {
            let mut bytes = zeros_after(CHUNK + 5);
            bytes[at] = 1;
            bytes
        };
        for (whole, there, half) in [
            (&b"the original"[..], &b"the ori"[..], true),
            (b"the original", b"", true),
            (b"the original", b"the ori\0\0\0\0\0", true),
            (b"the original", b"\0\0\0", true),
            (b"the original", b"the original", false),
            (b"", b"", false),
            (b"the original", b"the original, and more", false),
            (b"the original", b"the original\0", false),
            (b"the original", b"The ori", false),
            (b"the original", b"the ori\0\0nal", false),
            (&long, &long[..CHUNK], true),
            (&long, &zeros_after(3), true),
            (&long, &zeros_after(CHUNK + 1), true),
            (&long, &changed(CHUNK + 7), false),
            (&long, &changed(5), false),
        ] {
            std::fs::write(&original, whole).unwrap();
            std::fs::write(&copy, there).unwrap();
            assert_eq!(is_half(&original, &copy, &job).unwrap(), half, "{} bytes", there.len());
        }
        std::fs::remove_file(&original).unwrap();
        assert!(is_half(&original, &copy, &job).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_buffer_starts_on_a_page_and_holds_a_chunk() {
        let mut buffer = AlignedBuf::new().expect("a buffer");
        let bytes = buffer.as_mut_slice();
        assert_eq!((bytes.len(), bytes.as_ptr().addr() % PAGE), (CHUNK, 0));
    }
}
