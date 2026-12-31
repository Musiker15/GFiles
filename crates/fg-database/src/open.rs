//! A database that is open.

use crate::{Kind, Refused, Value};
use glint_win::sqlite::{Access, Connection};
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long a question waits for the lock of another program.
pub(crate) const WAIT: Duration = Duration::from_secs(5);
/// How long it waits at a time where it can be stopped meanwhile.
pub(crate) const WAIT_AT_ONCE: Duration = Duration::from_millis(50);

/// A database that is open, on the thread of its [`Session`](crate::Session).
pub struct Open {
    pub(crate) connection: Connection,
    path: PathBuf,
    is_frozen: bool,
    /// Whether nothing of what is in it may be put into a file elsewhere, not even for a moment.
    is_private: Cell<bool>,
    /// What says that nobody waits any more for what is done now.
    stop: RefCell<Arc<AtomicBool>>,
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
            is_private: Cell::default(),
            stop: RefCell::default(),
        })
    }

    /// Keeps what it needs for a moment in memory, such as the rows it sorts, and not in a file in the folder for those.
    ///
    /// # Errors
    ///
    /// When that can't be set.
    pub fn keep_private(&self) -> Result<(), Refused> {
        self.is_private.set(true);
        self.connection.run("PRAGMA temp_store = MEMORY", &[])
    }

    pub(crate) fn is_private(&self) -> bool {
        self.is_private.get()
    }

    /// What is done from now on ends once `stop` is so.
    pub(crate) fn stop_with(&self, stop: Arc<AtomicBool>) {
        self.stop.replace(stop);
    }

    /// Whether nobody waits any more for what is done now.
    pub(crate) fn is_stopped(&self) -> bool {
        self.stop.borrow().load(Ordering::Relaxed)
    }

    /// # Errors
    ///
    /// When it was stopped.
    pub(crate) fn go_on(&self) -> Result<(), Refused> {
        if self.is_stopped() {
            return Err(Refused {
                kind: Kind::Stopped,
                says: "interrupted".into(),
            });
        }
        Ok(())
    }

    /// Does `work` again and again as long as another program has the database locked, but not for longer than for anything else.
    /// `SQLite` itself can't be stopped while it waits for that.
    ///
    /// # Errors
    ///
    /// Those of `work`, and when it was stopped.
    pub(crate) fn patiently<R, E: From<Refused>>(
        &self,
        is_locked: impl Fn(&E) -> bool,
        mut work: impl FnMut() -> Result<R, E>,
    ) -> Result<R, E> {
        let since = Instant::now();
        self.connection.wait_for_locks(WAIT_AT_ONCE);
        let done = loop {
            if let Err(stopped) = self.go_on() {
                break Err(stopped.into());
            }
            match work() {
                Err(refused) if is_locked(&refused) && since.elapsed() < WAIT => {}
                done => break done,
            }
        };
        self.connection.wait_for_locks(WAIT);
        done
    }

    /// Runs `BEGIN IMMEDIATE` or `COMMIT`, which wait for other programs.
    ///
    /// # Errors
    ///
    /// When another program doesn't let go of its lock, or it was stopped.
    pub(crate) fn run_patiently(&self, sql: &str) -> Result<(), Refused> {
        let is_locked = |refused: &Refused| refused.kind == Kind::Locked;
        self.patiently(is_locked, || self.connection.run(sql, &[]))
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
