//! The key of a locked folder: 32 random bytes, from which the keys for the names and for each file come. The password
//! locks it, by way of Argon2id, and can be changed without touching a file. The recovery key is the key itself, as text.

use crate::{Error, random};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key as CipherKey, XChaCha20Poly1305, XNonce};
use data_encoding::{BASE32_NOPAD, BASE64};
use glint_core::fsx::write_whole;
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::Path;
use zeroize::{Zeroize, Zeroizing};

/// The file that makes a folder a locked one.
pub const HEADER: &str = "Locked by GFiles.json";
/// The same again, for when that one is lost.
pub(crate) const COPY: &str = "Locked by GFiles (copy).json";
/// What says that the encrypted key belongs to such a file.
const SEAL: &[u8] = b"GFiles locked folder 1";
/// How long the key is.
const LENGTH: usize = 32;
/// The most memory a try of a password may take, in KiB: 1 GiB. Whoever writes the file with the key must not make
/// GFiles take all there is.
const MOST_MEMORY: u32 = 1 << 20;
/// How much of the key's own check the recovery key ends with, so a typing error is found at once.
const CHECK: usize = 3;

/// What it takes to try a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    /// The memory, in KiB.
    pub memory: u32,
    /// How often that is gone through.
    pub passes: u32,
    /// Into how many parts it is split.
    pub lanes: u32,
}

impl Default for Cost {
    /// Half a second or so on a PC of today, and 256 MiB for each try.
    fn default() -> Self {
        Self {
            memory: 256 << 10,
            passes: 3,
            lanes: 4,
        }
    }
}

/// The file [`HEADER`].
#[derive(Serialize, Deserialize)]
struct Header {
    about: String,
    version: u32,
    argon2id: Cost,
    salt: String,
    nonce: String,
    key: String,
    /// Says whether a recovery key is this folder's. It tells nothing about the key.
    proof: String,
}

/// Only what has the version, which every file has.
#[derive(Deserialize)]
struct AnyHeader {
    version: u32,
}

/// The key of a locked folder.
pub(crate) struct Key([u8; LENGTH]);

impl Drop for Key {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl Key {
    /// A new one.
    ///
    /// # Errors
    ///
    /// When Windows gives no random bytes.
    pub(crate) fn new() -> io::Result<Self> {
        let mut key = Self([0; LENGTH]);
        random(&mut key.0)?;
        Ok(key)
    }

    /// The key for one `purpose`, `N` bytes long. `salt` makes it one of many for that.
    pub(crate) fn derive<const N: usize>(&self, purpose: &str, salt: &[u8]) -> Zeroizing<[u8; N]> {
        let mut out = Zeroizing::new([0; N]);
        // It fails for more than 8160 bytes only.
        let filled = Hkdf::<Sha256>::new(Some(salt), &self.0).expand(purpose.as_bytes(), out.as_mut_slice());
        debug_assert!(filled.is_ok(), "the key is short enough");
        out
    }

    /// It as text, to be kept somewhere safe.
    pub(crate) fn recovery(&self) -> Zeroizing<String> {
        let mut all = Zeroizing::new(self.0.to_vec());
        all.extend_from_slice(&self.check());
        let text = Zeroizing::new(BASE32_NOPAD.encode(&all));
        let mut out = Zeroizing::new(String::with_capacity(text.len() * 5 / 4));
        for (at, letter) in text.chars().enumerate() {
            if at > 0 && at % 4 == 0 {
                out.push('-');
            }
            out.push(letter);
        }
        out
    }

    fn check(&self) -> [u8; CHECK] {
        let digest = Sha256::new().chain_update(SEAL).chain_update(self.0).finalize();
        let mut check = [0; CHECK];
        check.copy_from_slice(&digest[..CHECK]);
        check
    }

    /// The key that `text` is the recovery key of. None when it isn't one.
    pub(crate) fn from_recovery(text: &str) -> Option<Self> {
        let letters = text.chars().filter(char::is_ascii_alphanumeric);
        // Digits that aren't in it are letters that look like them.
        let letters: Zeroizing<String> = Zeroizing::new(
            letters
                .map(|letter| match letter.to_ascii_uppercase() {
                    '0' => 'O',
                    '1' => 'I',
                    '8' => 'B',
                    other => other,
                })
                .collect(),
        );
        let bytes = Zeroizing::new(BASE32_NOPAD.decode(letters.as_bytes()).ok()?);
        let (key, check) = bytes.split_at_checked(LENGTH)?;
        let key = Self(key.try_into().ok()?);
        (key.check() == *check).then_some(key)
    }

    /// What only this key gives.
    fn proof(&self) -> String {
        BASE64.encode(self.derive::<32>("prove the key", &[]).as_slice())
    }

    /// The key of `folder`, which `secret` opens: its password or its recovery key.
    ///
    /// # Errors
    ///
    /// When it is neither, or the file with the key can't be read.
    pub(crate) fn open(folder: &Path, secret: &str) -> Result<Self, Error> {
        let key = match Self::from_recovery(secret) {
            None => Self::either(folder, |header| Self::unlock(header, secret))?,
            Some(key) => {
                let is_it = Self::either(folder, |header| Ok(header.proof == key.proof()))?;
                if !is_it {
                    return Err(Error::WrongKey);
                }
                key
            }
        };
        mend(folder);
        Ok(key)
    }

    /// What `read` makes of the file with the key, or of its copy when that one can't be read.
    ///
    /// # Errors
    ///
    /// When neither can be read, and what `read` says.
    fn either<T>(folder: &Path, read: impl Fn(&Header) -> Result<T, Error>) -> Result<T, Error> {
        let mut first = None;
        for name in [HEADER, COPY] {
            match header(&folder.join(name)).and_then(|header| read(&header)) {
                // The copy has the same key and password.
                Err(error @ (Error::Damaged | Error::Io(_))) => first = first.or(Some(error)),
                other => return other,
            }
        }
        Err(first.unwrap_or(Error::Damaged))
    }

    /// Writes it into `folder`, locked with `password`.
    ///
    /// # Errors
    ///
    /// When it can't be written, or there isn't the memory for it.
    pub(crate) fn lock(&self, folder: &Path, password: &str, cost: Cost) -> Result<(), Error> {
        let (mut salt, mut nonce) = ([0; 32], [0; 24]);
        random(&mut salt)?;
        random(&mut nonce)?;
        let sealed = cipher(password, &salt, cost)?
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &self.0,
                    aad: SEAL,
                },
            )
            .map_err(|_| Error::Damaged)?;
        let header = Header {
            about: "This folder is locked with a password. GFiles opens it: https://github.com/Musiker15/GFiles. \
                    Without this file it can't be opened."
                .into(),
            version: 1,
            argon2id: cost,
            salt: BASE64.encode(&salt),
            nonce: BASE64.encode(&nonce),
            key: BASE64.encode(&sealed),
            proof: self.proof(),
        };
        let text = serde_json::to_vec_pretty(&header).map_err(io::Error::from)?;
        let (file, copy) = (folder.join(HEADER), folder.join(COPY));
        let before = fs::read(&file).ok();
        write_whole(&file, &text)?;
        if let Err(error) = write_whole(&copy, &text) {
            // With one password in the one and another in the other, nobody would know which one it has.
            if let Some(before) = before {
                write_whole(&file, &before)?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    /// The key in `header`, which `password` opens.
    ///
    /// # Errors
    ///
    /// [`Error::WrongPassword`], or when it isn't one.
    fn unlock(header: &Header, password: &str) -> Result<Self, Error> {
        let decode = |text: &str| BASE64.decode(text.as_bytes()).map_err(|_| Error::Damaged);
        let (salt, sealed) = (decode(&header.salt)?, decode(&header.key)?);
        let nonce: [u8; 24] = decode(&header.nonce)?.try_into().map_err(|_| Error::Damaged)?;
        let cost = header.argon2id;
        if cost.memory > MOST_MEMORY || cost.passes > 64 || cost.lanes > 64 {
            return Err(Error::Damaged);
        }
        let key = cipher(password, &salt, cost)?
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: &sealed,
                    aad: SEAL,
                },
            )
            .map_err(|_| Error::WrongPassword)?;
        let key = Zeroizing::new(key);
        Ok(Self(key.as_slice().try_into().map_err(|_| Error::Damaged)?))
    }
}

/// Reads the file with a locked key.
///
/// # Errors
///
/// When it isn't one, or a newer GFiles wrote it.
fn header(file: &Path) -> Result<Header, Error> {
    let text = fs::read(file)?;
    let any: AnyHeader = serde_json::from_slice(&text).map_err(|_| Error::Damaged)?;
    if any.version != 1 {
        return Err(Error::Newer);
    }
    serde_json::from_slice(&text).map_err(|_| Error::Damaged)
}

/// What `password` locks the key with.
///
/// # Errors
///
/// When `cost` isn't one Argon2 takes, or there isn't the memory for it.
fn cipher(password: &str, salt: &[u8], cost: Cost) -> Result<XChaCha20Poly1305, Error> {
    let params = Params::new(cost.memory, cost.passes, cost.lanes, Some(LENGTH)).map_err(|_| Error::Damaged)?;
    let mut key = Zeroizing::new([0; LENGTH]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut_slice())
        .map_err(|error| match error {
            argon2::Error::OutOfMemory => Error::NoMemory,
            _ => Error::Damaged,
        })?;
    Ok(XChaCha20Poly1305::new(&CipherKey::from(*key)))
}

/// Makes the file with the key and its copy the same again, where one is damaged or gone or the copy is an older one.
/// The folder opens without that too, so nobody is told when it can't be done.
fn mend(folder: &Path) {
    let (file, copy) = (folder.join(HEADER), folder.join(COPY));
    let from_to = match (header(&file), header(&copy)) {
        (Ok(_), Err(Error::Newer)) => return,
        (Ok(_), _) => (&file, &copy),
        // One that only couldn't be read just now may have the newer password.
        (Err(Error::Damaged), Ok(_)) => (&copy, &file),
        (Err(Error::Io(error)), Ok(_)) if error.kind() == io::ErrorKind::NotFound => (&copy, &file),
        _ => return,
    };
    let Ok(right) = fs::read(from_to.0) else { return };
    if fs::read(from_to.1).is_ok_and(|other| other == right) {
        return;
    }
    let _ = write_whole(from_to.1, &right);
}

/// Whether `folder` is a locked one.
#[must_use]
pub fn is_locked(folder: &Path) -> bool {
    [HEADER, COPY].iter().any(|name| folder.join(name).is_file())
}

/// Whether a file called `name` is the one with the key of a locked folder, or its copy.
#[must_use]
pub fn is_header(name: &str) -> bool {
    [HEADER, COPY].contains(&name)
}

/// Whether `text` could be a recovery key: it has no typing error.
#[must_use]
pub fn recovery_opens(text: &str) -> bool {
    Key::from_recovery(text).is_some()
}

/// Gives `folder` the password `new`. `old` is the password until now, or the folder's recovery key.
///
/// # Errors
///
/// When `old` is neither, or it can't be written.
pub fn change_password(folder: &Path, old: &str, new: &str, cost: Cost) -> Result<(), Error> {
    Key::open(folder, old)?.lock(folder, new, cost)
}
