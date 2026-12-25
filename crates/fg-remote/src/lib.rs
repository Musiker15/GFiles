//! Servers and clouds that open like a drive or a folder: SFTP, FTP, `WebDAV`, Google Drive, `OneDrive` and Dropbox.
//! rclone speaks to them, `WinFsp` lets Windows see what it finds, and both are installed at the first connection only.
//! Nothing here runs while nothing is connected.
//!
//! What is saved of a connection is in `connections.json`, without anything secret. Its password, or the token of a
//! cloud, is in rclone's settings in a folder of the connection's own, encrypted with a random key that Windows'
//! Credential Manager keeps.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod connection;
mod mount;
mod rclone;
mod trouble;
pub mod winfsp;

pub use connection::{Connection, FtpTls, Place, Secrets, Service, SshSignIn, Vendor, folder_name, new_id};
pub use mount::{Connected, With, connect};
pub use trouble::Error;

use glint_core::fsx::write_whole;
use glint_core::host::PathResolver;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The file with all connections, in [`folder`].
const LIST: &str = "connections.json";

/// The folder with everything about connections. None when Windows doesn't say where a program keeps its data.
#[must_use]
pub fn folder() -> Option<PathBuf> {
    Some(PathResolver.app_local_data_dir().ok()?.join("connections"))
}

/// The connections saved in `folder`. One that can't be read is left out, and the others are there.
///
/// # Errors
///
/// When there is a list that can't be read: it isn't to be written over then.
pub fn load(folder: &Path) -> io::Result<Vec<Connection>> {
    let text = match fs::read(folder.join(LIST)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let all: Vec<serde_json::Value> = serde_json::from_slice(&text)?;
    let read = all
        .into_iter()
        .filter_map(|one| serde_json::from_value::<Connection>(one).ok());
    Ok(read.filter(|one| is_id(&one.id)).collect())
}

/// Saves the connections in `folder`.
///
/// # Errors
///
/// When it can't be written.
pub fn save(folder: &Path, all: &[Connection]) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    write_whole(&folder.join(LIST), &serde_json::to_vec_pretty(all)?)
}

/// Whether `id` can name a folder in ours: what [`new_id`] makes.
fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 48
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The name of a connection's key in Credential Manager.
fn key_name(id: &str) -> String {
    format!("connection-{id}")
}

/// How many files of the connection `id` were changed here and haven't gone to the server yet.
#[must_use]
pub fn unsent(folder: &Path, id: &str) -> usize {
    fn count(folder: &Path, deep: usize) -> usize {
        let Ok(entries) = fs::read_dir(folder) else { return 0 };
        entries
            .flatten()
            .map(|entry| match entry.file_type() {
                Ok(kind) if kind.is_dir() && deep > 0 => count(&entry.path(), deep - 1),
                Ok(kind) if kind.is_file() => usize::from(is_dirty(&entry.path())),
                _ => 0,
            })
            .sum()
    }
    if is_id(id) {
        count(&folder.join(id).join(r"cache\vfsMeta"), 64)
    } else {
        0
    }
}

/// Whether rclone's note about a file in its cache says that the file is newer there.
fn is_dirty(note: &Path) -> bool {
    let note = fs::read(note)
        .ok()
        .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok());
    note.is_some_and(|note| note.get("Dirty").and_then(serde_json::Value::as_bool) == Some(true))
}

/// Deletes what is kept of the connection `id`: its password, and what it has of the server's files. It must not be
/// connected.
///
/// # Errors
///
/// When Windows can't delete it.
pub fn forget(folder: &Path, id: &str) -> Result<(), Error> {
    if !is_id(id) {
        return Ok(());
    }
    glint_core::remote::remote_secret_delete(&key_name(id)).map_err(|error| Error::Io(io::Error::other(error)))?;
    match fs::remove_dir_all(folder.join(id)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// What must be installed before anything can be connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// rclone, which speaks to the servers. GFiles downloads it for itself.
    Rclone,
    /// `WinFsp`, a driver, which Windows installs for the whole PC.
    WinFsp,
}

/// What is missing on this PC. It looks for programs, so it is asked off the UI thread.
#[must_use]
pub fn missing() -> Vec<Need> {
    let rclone = glint_core::tools::command("rclone").is_err().then_some(Need::Rclone);
    let winfsp = (!winfsp::is_installed()).then_some(Need::WinFsp);
    rclone.into_iter().chain(winfsp).collect()
}

#[cfg(test)]
mod tests;
