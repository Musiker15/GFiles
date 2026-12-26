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
mod ppk;
mod rclone;
mod trouble;
pub mod winfsp;

use connection::new_id;
pub use connection::{Connection, FtpTls, Place, Secrets, Service, SshSignIn, Vendor, folder_name};
pub use mount::{Connected, Counter, With, connect};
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
    Some(folder_in(&PathResolver.app_local_data_dir().ok()?))
}

/// [`folder`] in the local data folder `local`.
#[must_use]
pub fn folder_in(local: &Path) -> PathBuf {
    local.join("connections")
}

/// The connections there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct List {
    /// Those that can be used.
    pub all: Vec<Connection>,
    /// What this GFiles can't read, from a newer one perhaps. It is written back as it was.
    strange: Vec<serde_json::Value>,
}

impl List {
    /// Those saved in `folder`.
    ///
    /// # Errors
    ///
    /// When there is a list that can't be read: it isn't to be written over then.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let text = match fs::read(folder.join(LIST)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut list = Self::default();
        for one in serde_json::from_slice::<Vec<serde_json::Value>>(&text)? {
            match serde_json::from_value::<Connection>(one.clone()) {
                Ok(read) if is_id(&read.id) => list.all.push(read),
                _ => list.strange.push(one),
            }
        }
        Ok(list)
    }

    /// Saves them in `folder`.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let known = self.all.iter().map(serde_json::to_value);
        let all: Vec<_> = known
            .chain(self.strange.iter().cloned().map(Ok))
            .collect::<Result<_, _>>()?;
        write_whole(&folder.join(LIST), &serde_json::to_vec_pretty(&all)?)
    }

    /// An id for a connection called `name` that none here has.
    #[must_use]
    pub fn new_id(&self, name: &str) -> String {
        let strange = self.strange.iter().filter_map(|one| one.get("id")?.as_str());
        new_id(name, self.all.iter().map(|one| one.id.as_str()).chain(strange))
    }

    /// `name`, or one like it when a connection other than `but` is called so: the name is the drive's too.
    #[must_use]
    pub fn free_name(&self, name: &str, but: Option<&str>) -> String {
        let taken = |name: &str| {
            let name = folder_name(name).to_lowercase();
            let mut others = self.all.iter().filter(|one| Some(one.id.as_str()) != but);
            others.any(|one| folder_name(&one.name).to_lowercase() == name)
        };
        if !taken(name) {
            return name.into();
        }
        let more = (2..).map(|number| format!("{name} {number}"));
        more.into_iter()
            .find(|name| !taken(name))
            .unwrap_or_else(|| name.into())
    }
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
    if is_id(id) { dirty(&folder.join(id)) } else { 0 }
}

/// [`unsent`] of the connection with the folder `own`.
fn dirty(own: &Path) -> usize {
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
    count(&own.join(r"cache\vfsMeta"), 64)
}

/// Deletes the copies that a connection has of the server's files, unless it is connected or one of them hasn't gone to
/// the server yet.
pub fn tidy(folder: &Path, id: &str) {
    let own = folder.join(id);
    if is_id(id)
        && own.join("cache").exists()
        && let Ok(_held) = rclone::hold(&own)
    {
        tidy_own(&own);
    }
}

/// [`tidy`] of the connection with the folder `own`, whose rclone has ended.
fn tidy_own(own: &Path) {
    if dirty(own) == 0 {
        // What can't be deleted now is deleted the next time.
        let _ = fs::remove_dir_all(own.join("cache"));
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
