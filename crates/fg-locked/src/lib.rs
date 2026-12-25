//! Folders with a password. Such a folder holds a file with its locked key and a folder `files`, in which every file,
//! every folder's name and every file's name is encrypted. While it is open, `WinFsp` shows its files at another place,
//! where any program can work with them. Each block is encrypted before it is written, so what is in the files never
//! touches the disk as it is.
//!
//! The format is described in `docs/locked-folders.md`. Nothing here runs while no such folder is open.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod content;
mod drive;
mod key;
mod moving;
mod names;
#[cfg(test)]
mod tests;
mod tree;
mod winfsp;

pub use drive::Shown;
pub use key::{Cost, HEADER, change_password, is_header, is_locked, recovery_opens};
pub use moving::Moved;
pub use tree::{Made, Only, Tree};

use std::io;
use std::path::PathBuf;

/// Why a locked folder can't be made, opened or used.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `WinFsp` isn't installed.
    #[error("WinFsp isn't installed")]
    NoWinFsp,
    /// `WinFsp` doesn't show the folder, for a reason of its own.
    #[error("WinFsp can't show the folder (0x{0:08X})")]
    Driver(u32),
    /// It isn't the folder's password.
    #[error("that isn't the password")]
    WrongPassword,
    /// It isn't the folder's recovery key.
    #[error("that isn't the recovery key")]
    WrongKey,
    /// The file with the folder's key can't be read.
    #[error("the file with the folder's key is damaged")]
    Damaged,
    /// There isn't the memory that trying a password takes.
    #[error("there isn't enough free memory to try the password")]
    NoMemory,
    /// A newer GFiles made it.
    #[error("a newer version of GFiles made this folder")]
    Newer,
    /// This file wasn't written as it should have been.
    #[error("{0} couldn't be read back after writing")]
    Differs(String),
    /// These are names that are too long for the encrypted ones, or that aren't text.
    #[error("the name is too long: {0}")]
    Name(String),
    /// Something is there already.
    #[error("there is already something at {0}")]
    PlaceTaken(String),
    /// It is open already, in another window of GFiles perhaps.
    #[error("the folder is open already")]
    InUse,
    /// Somebody stopped it.
    #[error("stopped")]
    Stopped,
    /// Windows' own reason.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// The folder in which open ones are shown, in this account's own folder.
///
/// # Errors
///
/// When Windows doesn't say where that is.
pub fn home() -> io::Result<PathBuf> {
    let own = std::env::var_os("USERPROFILE").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(own).join("GFiles").join("Protected"))
}

/// Fills `bytes` with random ones from Windows.
///
/// # Errors
///
/// When Windows gives none.
fn random(bytes: &mut [u8]) -> io::Result<()> {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    // SAFETY: the call fills the buffer it is given, which is as long as it says.
    unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::from)
}
