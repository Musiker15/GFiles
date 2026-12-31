//! A database that is open.

use crate::{Kind, Refused, Value};
use glint_win::sqlite::{Access, Connection};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a question waits for the lock of another program.
const WAIT: Duration = Duration::from_secs(5);

/// A database that is open, on the thread of its [`Session`](crate::Session).
pub struct Open {
    pub(crate) connection: Connection,
    path: PathBuf,
    is_frozen: bool,
}

impl Open {
    /// Opens the database at `path` to be read. Nothing is written to it, and what other programs write is seen.
    ///
    /// # Errors
    ///
    /// When it is none, or can't be read.
    pub fn new(path: &Path) -> Result<Self, Refused> {
        // One with a log is read through a file that all its programs share. One that may only be read leaves that file behind, and
        // what a program left half done when it crashed is taken back first, which only one that may write can do.
        let first = if has_a_log(path) { Access::Write } else { Access::Read };
        let mut opened = Self::as_it_is(path, first);
        let is_shut = |opened: &Result<Self, Refused>| matches!(opened, Err(refused) if matches!(refused.kind, Kind::CannotOpen | Kind::ReadOnly));
        for access in [Access::Write, Access::Frozen] {
            if !is_shut(&opened) {
                break;
            }
            // What the first one said is told, if none of them can.
            opened = Self::as_it_is(path, access).or(opened);
        }
        opened
    }

    /// # Errors
    ///
    /// As [`new`](Self::new).
    pub(crate) fn as_it_is(path: &Path, access: Access) -> Result<Self, Refused> {
        let connection = Connection::open(path, access)?;
        connection.wait_for_locks(WAIT);
        if access == Access::Write {
            // The log of a program that is gone stays as it is, as long as nothing is changed here.
            connection.keep_the_log(log_of(path).metadata().is_ok_and(|log| log.len() > 0));
            connection.run("PRAGMA query_only = ON", &[])?;
        }
        connection.run("PRAGMA cell_size_check = ON", &[])?;
        // The file is only looked at now.
        connection.rows("SELECT count(*) FROM main.sqlite_schema", &[])?;
        Ok(Self {
            connection,
            path: path.to_path_buf(),
            is_frozen: access == Access::Frozen,
        })
    }

    /// Where it is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it is read as a file that nothing changes, since it is in a place that can't be written to. What another program
    /// writes may not be seen then.
    #[must_use]
    pub fn is_frozen(&self) -> bool {
        self.is_frozen
    }

    /// A number that is another one once another program has changed the database.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    pub fn version(&self) -> Result<i64, Refused> {
        let rows = self.connection.rows("PRAGMA main.data_version", &[])?;
        Ok(rows.first().and_then(|row| row.first()).map_or(0, |value| {
            if let Value::Integer(version) = value {
                *version
            } else {
                0
            }
        }))
    }
}

/// The log of the database at `path`.
fn log_of(path: &Path) -> PathBuf {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    log.into()
}

/// Whether what is written to the database at `path` goes to a log first, as the 19th byte of the file says.
fn has_a_log(path: &Path) -> bool {
    let mut head = [0; 20];
    let read = File::open(path).and_then(|mut file| file.read_exact(&mut head));
    read.is_ok() && head[19] == 2
}
