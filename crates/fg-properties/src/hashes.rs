//! A file's checksums, all of them from one reading.

use crate::overview::ONLINE_ONLY;
use glint_win::security::cryptography::{self, Hasher};
use glint_win::text::exact_path;
use sha2::{Digest as _, Sha256, Sha384, Sha512};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_NO_RECALL;

/// How much is read at once.
const PIECE: usize = 1024 * 1024;
/// How often the reading says how far it is.
const EVERY: Duration = Duration::from_millis(100);

/// A way to make a checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "their names say it")]
pub enum Algorithm {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Algorithm {
    /// All of them, in the order Files lists them.
    pub const ALL: [Self; 6] = [
        Self::Crc32,
        Self::Md5,
        Self::Sha1,
        Self::Sha256,
        Self::Sha384,
        Self::Sha512,
    ];

    /// Its name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Crc32 => "CRC32",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA1",
            Self::Sha256 => "SHA256",
            Self::Sha384 => "SHA384",
            Self::Sha512 => "SHA512",
        }
    }

    /// How many digits its sums have.
    fn digits(self) -> usize {
        match self {
            Self::Crc32 => 8,
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
            Self::Sha384 => 96,
            Self::Sha512 => 128,
        }
    }
}

/// Why a file has no checksums.
#[derive(Debug)]
pub enum HashError {
    /// Another app has it open and lets nobody read it.
    InUse,
    /// It was changed while it was read.
    Changed,
    /// It was stopped.
    Stopped,
    /// Its contents are only online: reading them would download it.
    Online,
    /// It can't be read.
    Io(io::Error),
}

impl From<io::Error> for HashError {
    fn from(error: io::Error) -> Self {
        let locked = [ERROR_SHARING_VIOLATION.0, ERROR_LOCK_VIOLATION.0];
        match error.raw_os_error() {
            Some(code) if locked.contains(&code.cast_unsigned()) => Self::InUse,
            _ => Self::Io(error),
        }
    }
}

/// A sum in the making.
enum Sum {
    Crc32(crc32fast::Hasher),
    Windows(Hasher),
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
}

impl Sum {
    /// # Errors
    ///
    /// When Windows can't make this one.
    fn new(algorithm: Algorithm) -> io::Result<Self> {
        let windows = |algorithm| Hasher::new(algorithm).map(Self::Windows).map_err(io::Error::other);
        Ok(match algorithm {
            Algorithm::Crc32 => Self::Crc32(crc32fast::Hasher::new()),
            Algorithm::Md5 => windows(cryptography::Algorithm::Md5)?,
            Algorithm::Sha1 => windows(cryptography::Algorithm::Sha1)?,
            Algorithm::Sha256 => Self::Sha256(Sha256::new()),
            Algorithm::Sha384 => Self::Sha384(Sha384::new()),
            Algorithm::Sha512 => Self::Sha512(Sha512::new()),
        })
    }

    /// # Errors
    ///
    /// When Windows refuses the piece.
    fn add(&mut self, piece: &[u8]) -> io::Result<()> {
        match self {
            Self::Crc32(sum) => sum.update(piece),
            Self::Windows(sum) => sum.update(piece).map_err(io::Error::other)?,
            Self::Sha256(sum) => sum.update(piece),
            Self::Sha384(sum) => sum.update(piece),
            Self::Sha512(sum) => sum.update(piece),
        }
        Ok(())
    }

    /// The sum in small hexadecimal digits.
    ///
    /// # Errors
    ///
    /// When Windows can't finish it.
    fn finish(self) -> io::Result<String> {
        Ok(match self {
            Self::Crc32(sum) => format!("{:08x}", sum.finalize()),
            Self::Windows(sum) => hex(&sum.finish().map_err(io::Error::other)?),
            Self::Sha256(sum) => hex(&sum.finalize()),
            Self::Sha384(sum) => hex(&sum.finalize()),
            Self::Sha512(sum) => hex(&sum.finalize()),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    let digit = |half: u8| char::from_digit(half.into(), 16);
    bytes
        .iter()
        .flat_map(|byte| [digit(byte >> 4), digit(byte & 0xF)])
        .flatten()
        .collect()
}

/// The checksums `wanted` of the file at `path`. `progress` hears now and then how many bytes are read.
///
/// # Errors
///
/// When it can't be read, is changed meanwhile or only online, or once `stop` is set.
pub fn hash(
    path: &Path,
    wanted: &[Algorithm],
    stop: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<Vec<(Algorithm, String)>, HashError> {
    let path = exact_path(path);
    let attributes = std::fs::symlink_metadata(&path)?.file_attributes();
    let open = || {
        OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_NO_RECALL.0)
            .open(&path)
    };
    hash_opened(attributes, open, state, wanted, stop, progress)
}

/// What tells whether a file was changed: its size and when it was written to.
///
/// # Errors
///
/// When Windows can't say.
fn state(file: &File) -> io::Result<(u64, u64)> {
    let now = file.metadata()?;
    Ok((now.file_size(), now.last_write_time()))
}

/// [`hash`] of what `open` gives, which isn't called for a file that is only online by its `attributes`. `state` is
/// another once the file was changed.
///
/// # Errors
///
/// As [`hash`].
pub(crate) fn hash_opened<F: Read, S: PartialEq>(
    attributes: u32,
    open: impl FnOnce() -> io::Result<F>,
    state: impl Fn(&F) -> io::Result<S>,
    wanted: &[Algorithm],
    stop: &AtomicBool,
    progress: &dyn Fn(u64),
) -> Result<Vec<(Algorithm, String)>, HashError> {
    if attributes & ONLINE_ONLY != 0 {
        return Err(HashError::Online);
    }
    let mut file = open()?;
    let before = state(&file)?;
    let mut sums = Vec::with_capacity(wanted.len());
    for algorithm in wanted {
        sums.push((*algorithm, Sum::new(*algorithm)?));
    }
    let mut piece = vec![0; PIECE];
    let mut done = 0;
    let mut said = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(HashError::Stopped);
        }
        let read = match file.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        let read = piece.get(..read).unwrap_or_default();
        for (_, sum) in &mut sums {
            sum.add(read)?;
        }
        done += read.len() as u64;
        if said.elapsed() >= EVERY {
            said = Instant::now();
            progress(done);
        }
    }
    if state(&file)? != before {
        return Err(HashError::Changed);
    }
    let finished: io::Result<_> = sums
        .into_iter()
        .map(|(algorithm, sum)| Ok((algorithm, sum.finish()?)))
        .collect();
    Ok(finished?)
}

/// The checksum in `typed`, and what makes sums that long. It may be written in groups, in large letters, and with the
/// file's name before or after it, as in a list of sums.
#[must_use]
pub fn expected(typed: &str) -> Option<(Algorithm, String)> {
    let words = || typed.split_whitespace();
    let all: String = words().collect();
    [Some(all.as_str()), words().next(), words().next_back()]
        .into_iter()
        .flatten()
        .find_map(|sum| {
            let of = |algorithm: &Algorithm| algorithm.digits() == sum.len();
            let algorithm = Algorithm::ALL.into_iter().find(of)?;
            let digits = sum.bytes().all(|digit| digit.is_ascii_hexdigit());
            digits.then(|| (algorithm, sum.to_ascii_lowercase()))
        })
}

/// Which of `sums` is the one in `typed`.
#[must_use]
pub fn matching(typed: &str, sums: &[(Algorithm, String)]) -> Option<Algorithm> {
    let (_, typed) = expected(typed)?;
    let found = sums.iter().find(|(_, sum)| *sum == typed);
    found.map(|(algorithm, _)| *algorithm)
}
