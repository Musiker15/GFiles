//! An encrypted file. It begins with [`MARK`] and 32 random bytes, which with the folder's key give the file a key of its
//! own. Then come blocks of [`BLOCK`] bytes, each encrypted with XChaCha20-Poly1305 under a random nonce that is new
//! every time the block is written. A block's number goes into its seal, so blocks can't change places.

use crate::key::Key;
use crate::random;
use chacha20poly1305::aead::{AeadInOut, KeyInit};
use chacha20poly1305::{Key as CipherKey, Tag, XChaCha20Poly1305, XNonce};
use std::fs::File;
use std::io;
use std::os::windows::fs::FileExt;

/// What a file begins with. The last letter is the version.
const MARK: &[u8; 8] = b"GFlock\x001";
/// How long that is with the file's own random bytes.
const HEAD: usize = MARK.len() + 32;
/// How many bytes of a file are encrypted together.
pub(crate) const BLOCK: usize = 32 << 10;
const NONCE: usize = 24;
/// What a block takes on the disk more than it holds.
const MORE: usize = NONCE + 16;
/// The most that is encrypted at once while a file is filled with zeros.
const FILL: usize = 32 * BLOCK;

/// A number of bytes as one Windows counts files with.
const fn long(count: usize) -> u64 {
    count as u64
}

/// `number`, which is less than a block or a buffer.
fn short(number: u64) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

/// How many bytes a file holds that has `length` ones on the disk.
pub(crate) const fn size_of(length: u64) -> u64 {
    let blocks = length.saturating_sub(long(HEAD));
    let whole = blocks / long(BLOCK + MORE);
    whole * long(BLOCK) + (blocks % long(BLOCK + MORE)).saturating_sub(long(MORE))
}

/// How many bytes on the disk a file takes that holds `size`.
const fn length_of(size: u64) -> u64 {
    let rest = size % long(BLOCK);
    let last = if rest == 0 { 0 } else { rest + long(MORE) };
    long(HEAD) + size / long(BLOCK) * long(BLOCK + MORE) + last
}

/// What is said of a block that can't be opened.
fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the file is damaged")
}

/// An encrypted file that is open.
pub(crate) struct Content {
    file: File,
    cipher: XChaCha20Poly1305,
    /// How many bytes it holds.
    size: u64,
    /// How many of them are on the disk. The rest are zeros, which [`Self::finish`] writes: a program that copies says
    /// how long a file will be before it writes it.
    stored: u64,
}

impl Content {
    /// Makes `file`, which is empty, one that holds nothing.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub(crate) fn begin(file: File, key: &Key) -> io::Result<Self> {
        let mut head = [0; HEAD];
        head[..MARK.len()].copy_from_slice(MARK);
        random(&mut head[MARK.len()..])?;
        write_all(&file, &head, 0)?;
        Ok(Self {
            cipher: cipher(key, &head),
            file,
            size: 0,
            stored: 0,
        })
    }

    /// Opens `file`.
    ///
    /// # Errors
    ///
    /// When it can't be read, or isn't one of ours.
    pub(crate) fn open(file: File, key: &Key) -> io::Result<Self> {
        let length = file.metadata()?.len();
        if length == 0 {
            // GFiles was stopped right after making it.
            return Self::begin(file, key);
        }
        let mut head = [0; HEAD];
        if read(&file, &mut head, 0)? != HEAD || head[..MARK.len()] != *MARK {
            return Err(damaged());
        }
        let size = size_of(length);
        Ok(Self {
            cipher: cipher(key, &head),
            file,
            size,
            stored: size,
        })
    }

    pub(crate) const fn size(&self) -> u64 {
        self.size
    }

    pub(crate) const fn file(&self) -> &File {
        &self.file
    }

    /// Goes on with `file`, the same one opened in another way.
    pub(crate) fn go_on_with(&mut self, file: File) {
        self.file = file;
    }

    /// Reads what is there from `at` on into `out`. How many bytes that were.
    ///
    /// # Errors
    ///
    /// When it can't be read, or somebody changed it on the disk.
    pub(crate) fn read(&self, at: u64, out: &mut [u8]) -> io::Result<usize> {
        let wanted = short(self.size.saturating_sub(at)).min(out.len());
        let out = &mut out[..wanted];
        let there = short(self.stored.saturating_sub(at)).min(wanted);
        let (from_disk, zeros) = out.split_at_mut(there);
        zeros.fill(0);
        if there > 0 {
            let first = at / long(BLOCK);
            let skip = short(at % long(BLOCK));
            let blocks = self.load(first, skip + there)?;
            for (at, part) in Parts::new(skip, there) {
                let block = &blocks[at.block * (BLOCK + MORE) + NONCE..];
                from_disk[part].copy_from_slice(&block[at.from..at.to]);
            }
        }
        Ok(wanted)
    }

    /// The blocks from `first` on that hold `length` bytes, as they are on the disk but opened.
    ///
    /// # Errors
    ///
    /// As [`Self::read`].
    fn load(&self, first: u64, length: usize) -> io::Result<Vec<u8>> {
        let mut blocks = vec![0; length.div_ceil(BLOCK) * (BLOCK + MORE)];
        let count = read(&self.file, &mut blocks, length_of(first * long(BLOCK)))?;
        blocks.truncate(count);
        for (number, block) in (first..).zip(blocks.chunks_mut(BLOCK + MORE)) {
            self.unseal(number, block)?;
        }
        if short(size_of(long(HEAD + count))) < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(blocks)
    }

    /// Opens a block where it is.
    ///
    /// # Errors
    ///
    /// When it isn't this block of this file.
    fn unseal(&self, number: u64, block: &mut [u8]) -> io::Result<()> {
        let (nonce, rest) = block.split_first_chunk_mut::<NONCE>().ok_or_else(damaged)?;
        let (held, tag) = rest.split_last_chunk_mut::<16>().ok_or_else(damaged)?;
        self.cipher
            .decrypt_inout_detached(
                &XNonce::from(*nonce),
                &number.to_le_bytes(),
                held.into(),
                &Tag::from(*tag),
            )
            .map_err(|_| damaged())
    }

    /// Encrypts a block where it is.
    ///
    /// # Errors
    ///
    /// When Windows gives no random bytes.
    fn seal(&self, number: u64, block: &mut [u8]) -> io::Result<()> {
        let (nonce, rest) = block.split_first_chunk_mut::<NONCE>().ok_or_else(damaged)?;
        let (held, tag) = rest.split_last_chunk_mut::<16>().ok_or_else(damaged)?;
        random(nonce)?;
        *tag = self
            .cipher
            .encrypt_inout_detached(&XNonce::from(*nonce), &number.to_le_bytes(), held.into())
            .map_err(|_| damaged())?
            .into();
        Ok(())
    }

    /// Writes `data` at `at`, and zeros before it where there was nothing yet.
    ///
    /// # Errors
    ///
    /// When it can't be written, or the block it is a part of can't be read.
    pub(crate) fn write(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        self.fill(at)?;
        self.put(at, data)
    }

    /// [`Self::write`] at a place that follows what is there or is in it.
    ///
    /// # Errors
    ///
    /// As there.
    fn put(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
        let first = at / long(BLOCK);
        let skip = short(at % long(BLOCK));
        let end = at + long(data.len());
        let last = (skip + data.len() - 1) / BLOCK;
        // The last block keeps what it has behind the new data.
        let begins = first * long(BLOCK);
        let held = short(end.max(self.stored.min(begins + long((last + 1) * BLOCK))) - begins);
        let mut blocks = vec![0; short(length_of(long(held))) - HEAD];
        for block in (0..=last).step_by(last.max(1)) {
            let number = first + long(block);
            let old = short(self.stored.saturating_sub(number * long(BLOCK))).min(BLOCK);
            let is_covered = (block > 0 || skip == 0) && short(end - number * long(BLOCK)) >= old;
            if old > 0 && !is_covered {
                let there = self.load(number, old)?;
                let place = block * (BLOCK + MORE) + NONCE;
                blocks[place..place + old].copy_from_slice(&there[NONCE..NONCE + old]);
            }
        }
        for (at, part) in Parts::new(skip, data.len()) {
            let place = at.block * (BLOCK + MORE) + NONCE;
            blocks[place + at.from..place + at.to].copy_from_slice(&data[part]);
        }
        for (number, block) in (first..).zip(blocks.chunks_mut(BLOCK + MORE)) {
            self.seal(number, block)?;
        }
        write_all(&self.file, &blocks, length_of(begins))?;
        self.stored = self.stored.max(end);
        self.size = self.size.max(self.stored);
        Ok(())
    }

    /// Writes zeros up to `until` where there is nothing on the disk yet.
    ///
    /// # Errors
    ///
    /// As [`Self::write`].
    fn fill(&mut self, until: u64) -> io::Result<()> {
        while self.stored < until {
            // Up to the end of a block, so that none is written twice.
            let most = long(FILL) - self.stored % long(BLOCK);
            let zeros = vec![0; short((until - self.stored).min(most))];
            let size = self.size;
            self.put(self.stored, &zeros)?;
            self.size = size.max(self.stored);
        }
        Ok(())
    }

    /// Makes it `size` bytes long.
    ///
    /// # Errors
    ///
    /// As [`Self::write`].
    pub(crate) fn set_size(&mut self, size: u64) -> io::Result<()> {
        if size < self.stored {
            let rest = short(size % long(BLOCK));
            let number = size / long(BLOCK);
            let mut last = Vec::new();
            if rest > 0 {
                let there = short((self.stored - number * long(BLOCK)).min(long(BLOCK)));
                last = self.load(number, there)?;
                last.truncate(rest + MORE);
                self.seal(number, &mut last)?;
            }
            // First what Windows can refuse, such as while a program has the file in its memory: nothing is changed then.
            self.file.set_len(length_of(size))?;
            write_all(&self.file, &last, length_of(number * long(BLOCK)))?;
            self.stored = size;
        }
        self.size = size;
        Ok(())
    }

    /// Writes the zeros that are still missing at its end.
    ///
    /// # Errors
    ///
    /// As [`Self::write`].
    pub(crate) fn finish(&mut self) -> io::Result<()> {
        self.fill(self.size)
    }
}

/// The key of the file that begins with `head`.
fn cipher(key: &Key, head: &[u8; HEAD]) -> XChaCha20Poly1305 {
    let own = key.derive::<32>("a file", &head[MARK.len()..]);
    XChaCha20Poly1305::new(&CipherKey::from(*own))
}

/// Where a part of some bytes is: in this block, from here to there.
struct Place {
    block: usize,
    from: usize,
    to: usize,
}

/// Splits bytes that begin `skip` bytes into a block at the blocks' ends.
struct Parts {
    skip: usize,
    length: usize,
    done: usize,
}

impl Parts {
    const fn new(skip: usize, length: usize) -> Self {
        Self { skip, length, done: 0 }
    }
}

impl Iterator for Parts {
    type Item = (Place, std::ops::Range<usize>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.done == self.length {
            return None;
        }
        let at = self.skip + self.done;
        let from = at % BLOCK;
        let count = (BLOCK - from).min(self.length - self.done);
        let part = self.done..self.done + count;
        self.done += count;
        let place = Place {
            block: at / BLOCK,
            from,
            to: from + count,
        };
        Some((place, part))
    }
}

/// Reads until `out` is full or the file ends.
///
/// # Errors
///
/// When Windows can't read it.
fn read(file: &File, out: &mut [u8], at: u64) -> io::Result<usize> {
    let mut done = 0;
    while done < out.len() {
        match file.seek_read(&mut out[done..], at + long(done)) {
            Ok(0) => break,
            Ok(count) => done += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(done)
}

/// Writes all of `data`.
///
/// # Errors
///
/// When Windows can't write it.
fn write_all(file: &File, data: &[u8], at: u64) -> io::Result<()> {
    let mut done = 0;
    while done < data.len() {
        match file.seek_write(&data[done..], at + long(done)) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(count) => done += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
