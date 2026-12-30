//! Databases of `SQLite`, read by the copy of it that Windows brings along (`winsqlite3.dll`, in Windows 10 and later).
//! They are only read: the file is taken as one that nothing changes, so no lock is asked for, no other file is made
//! beside it, and one that another program has open can be read too. What that program has written to its log
//! (`-wal`) and not yet to the file itself isn't seen.
//!
//! [`Connection`] is for the window that edits one. It shares the file with other programs as `SQLite` means it to be.

mod connection;

pub use connection::{Access, Connection, Interrupter, Kind, Refused, Statement as Prepared};

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fmt::Write as _;
use std::ops::ControlFlow;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::LazyLock;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCSTR, s, w};

/// A database (`sqlite3`) and a statement (`sqlite3_stmt`), whose insides are `SQLite`'s.
type Db = c_void;
type Stmt = c_void;
/// A copy of a database that is being made (`sqlite3_backup`).
type Backup = c_void;

/// The functions of `winsqlite3.dll`, by their names there without `sqlite3_`.
struct Functions {
    open_v2: unsafe extern "system" fn(*const c_char, *mut *mut Db, c_int, *const c_char) -> c_int,
    close_v2: unsafe extern "system" fn(*mut Db) -> c_int,
    errmsg: unsafe extern "system" fn(*mut Db) -> *const c_char,
    prepare_v2: unsafe extern "system" fn(*mut Db, *const c_char, c_int, *mut *mut Stmt, *mut *const c_char) -> c_int,
    step: unsafe extern "system" fn(*mut Stmt) -> c_int,
    finalize: unsafe extern "system" fn(*mut Stmt) -> c_int,
    bind_parameter_count: unsafe extern "system" fn(*mut Stmt) -> c_int,
    column_count: unsafe extern "system" fn(*mut Stmt) -> c_int,
    column_name: unsafe extern "system" fn(*mut Stmt, c_int) -> *const c_char,
    column_decltype: unsafe extern "system" fn(*mut Stmt, c_int) -> *const c_char,
    column_type: unsafe extern "system" fn(*mut Stmt, c_int) -> c_int,
    column_int64: unsafe extern "system" fn(*mut Stmt, c_int) -> i64,
    column_double: unsafe extern "system" fn(*mut Stmt, c_int) -> f64,
    column_text: unsafe extern "system" fn(*mut Stmt, c_int) -> *const u8,
    column_blob: unsafe extern "system" fn(*mut Stmt, c_int) -> *const c_void,
    column_bytes: unsafe extern "system" fn(*mut Stmt, c_int) -> c_int,
    progress_handler: unsafe extern "system" fn(*mut Db, c_int, Option<Progress>, *mut c_void),
    interrupt: unsafe extern "system" fn(*mut Db),
    extended_errcode: unsafe extern "system" fn(*mut Db) -> c_int,
    busy_timeout: unsafe extern "system" fn(*mut Db, c_int) -> c_int,
    db_config: unsafe extern "C" fn(*mut Db, c_int, ...) -> c_int,
    reset: unsafe extern "system" fn(*mut Stmt) -> c_int,
    stmt_readonly: unsafe extern "system" fn(*mut Stmt) -> c_int,
    changes: unsafe extern "system" fn(*mut Db) -> c_int,
    bind_null: unsafe extern "system" fn(*mut Stmt, c_int) -> c_int,
    bind_int64: unsafe extern "system" fn(*mut Stmt, c_int, i64) -> c_int,
    bind_double: unsafe extern "system" fn(*mut Stmt, c_int, f64) -> c_int,
    bind_text: unsafe extern "system" fn(*mut Stmt, c_int, *const c_char, c_int, isize) -> c_int,
    bind_blob: unsafe extern "system" fn(*mut Stmt, c_int, *const c_void, c_int, isize) -> c_int,
    backup_init: unsafe extern "system" fn(*mut Db, *const c_char, *mut Db, *const c_char) -> *mut Backup,
    backup_step: unsafe extern "system" fn(*mut Backup, c_int) -> c_int,
    backup_finish: unsafe extern "system" fn(*mut Backup) -> c_int,
    backup_remaining: unsafe extern "system" fn(*mut Backup) -> c_int,
    get_autocommit: unsafe extern "system" fn(*mut Db) -> c_int,
    total_changes: unsafe extern "system" fn(*mut Db) -> c_int,
    set_authorizer: unsafe extern "system" fn(*mut Db, Option<Authorizer>, *mut c_void) -> c_int,
}

/// Asked again and again while a statement runs, with what was given for it. Anything but zero ends the statement.
type Progress = unsafe extern "system" fn(*mut c_void) -> c_int;
/// Called for each thing that a statement would do while it is made ready, with what that is and two names. Anything but zero refuses
/// it.
type Authorizer =
    unsafe extern "system" fn(*mut c_void, c_int, *const c_char, *const c_char, *const c_char, *const c_char) -> c_int;

const OK: c_int = 0;
const INTERRUPTED: c_int = 9;
const ROW: c_int = 100;
const DONE: c_int = 101;
/// `SQLITE_OPEN_READONLY | SQLITE_OPEN_URI`
const READ_ONLY: c_int = 0x01 | 0x40;
/// How many steps of its own a statement makes between two looks at the time.
const LOOK_EVERY: c_int = 1000;

/// The function called `name`, as an `F`.
///
/// # Safety
///
/// `F` is a function pointer with the signature that `sqlite3.h` has for `name`.
unsafe fn found<F: Copy>(dll: windows::Win32::Foundation::HMODULE, name: PCSTR) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<usize>()) };
    // SAFETY: the name is a literal that ends in a zero, and the caller answers for the signature.
    unsafe {
        let function = GetProcAddress(dll, name)?;
        Some(std::mem::transmute_copy::<_, F>(&function))
    }
}

/// Looked up once for the process, which keeps the DLL loaded.
static FUNCTIONS: LazyLock<Option<Functions>> = LazyLock::new(|| {
    // SAFETY: a system DLL, looked for in Windows' own folder alone, which stays loaded for the life of the process.
    let dll = unsafe { LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
    // SAFETY: each has the signature of `sqlite3.h`, in which every handle is a pointer.
    unsafe {
        Some(Functions {
            open_v2: found(dll, s!("sqlite3_open_v2"))?,
            close_v2: found(dll, s!("sqlite3_close_v2"))?,
            errmsg: found(dll, s!("sqlite3_errmsg"))?,
            prepare_v2: found(dll, s!("sqlite3_prepare_v2"))?,
            step: found(dll, s!("sqlite3_step"))?,
            finalize: found(dll, s!("sqlite3_finalize"))?,
            bind_parameter_count: found(dll, s!("sqlite3_bind_parameter_count"))?,
            column_count: found(dll, s!("sqlite3_column_count"))?,
            column_name: found(dll, s!("sqlite3_column_name"))?,
            column_decltype: found(dll, s!("sqlite3_column_decltype"))?,
            column_type: found(dll, s!("sqlite3_column_type"))?,
            column_int64: found(dll, s!("sqlite3_column_int64"))?,
            column_double: found(dll, s!("sqlite3_column_double"))?,
            column_text: found(dll, s!("sqlite3_column_text"))?,
            column_blob: found(dll, s!("sqlite3_column_blob"))?,
            column_bytes: found(dll, s!("sqlite3_column_bytes"))?,
            progress_handler: found(dll, s!("sqlite3_progress_handler"))?,
            interrupt: found(dll, s!("sqlite3_interrupt"))?,
            extended_errcode: found(dll, s!("sqlite3_extended_errcode"))?,
            busy_timeout: found(dll, s!("sqlite3_busy_timeout"))?,
            db_config: found(dll, s!("sqlite3_db_config"))?,
            reset: found(dll, s!("sqlite3_reset"))?,
            stmt_readonly: found(dll, s!("sqlite3_stmt_readonly"))?,
            changes: found(dll, s!("sqlite3_changes"))?,
            bind_null: found(dll, s!("sqlite3_bind_null"))?,
            bind_int64: found(dll, s!("sqlite3_bind_int64"))?,
            bind_double: found(dll, s!("sqlite3_bind_double"))?,
            bind_text: found(dll, s!("sqlite3_bind_text"))?,
            bind_blob: found(dll, s!("sqlite3_bind_blob"))?,
            backup_init: found(dll, s!("sqlite3_backup_init"))?,
            backup_step: found(dll, s!("sqlite3_backup_step"))?,
            backup_finish: found(dll, s!("sqlite3_backup_finish"))?,
            backup_remaining: found(dll, s!("sqlite3_backup_remaining"))?,
            get_autocommit: found(dll, s!("sqlite3_get_autocommit"))?,
            total_changes: found(dll, s!("sqlite3_total_changes"))?,
            set_authorizer: found(dll, s!("sqlite3_set_authorizer"))?,
        })
    }
});

/// Why a database couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SqliteError {
    /// This Windows has no `SQLite`.
    #[error("Windows has no SQLite")]
    Missing,
    /// It took longer than it may.
    #[error("the database took too long")]
    TookTooLong,
    /// The path or the statement has a zero in it.
    #[error("there is a zero in the text")]
    Zero,
    /// `SQLite` says why.
    #[error("{0}")]
    Failed(String),
}

/// What is in a cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Nothing.
    Null,
    /// A whole number.
    Integer(i64),
    /// Another number.
    Real(f64),
    /// A text. What isn't UTF-8 in it is replaced.
    Text(String),
    /// Bytes: the first ones, and how many there are.
    Blob(Vec<u8>, usize),
}

/// The most bytes of a text or a blob that a [`Value`] takes.
const MOST_BYTES: usize = 1 << 20;

/// A database that is open to be read.
pub struct Database {
    functions: &'static Functions,
    db: *mut Db,
}

impl Database {
    /// Opens the database at `path`. A file that is none is told by the first statement.
    ///
    /// # Errors
    ///
    /// When it can't be opened.
    pub fn open(path: &Path) -> Result<Self, SqliteError> {
        let database = Self::open_as(&uri_of(path), READ_ONLY)?;
        // What it sorts is never written to a file. It fails on what is no database, which the first statement tells.
        let _ = database.read("PRAGMA temp_store = MEMORY", Duration::from_secs(1), |_| {
            ControlFlow::Continue(())
        });
        Ok(database)
    }

    /// Opens the database called `name`, a path or a URI, with SQLite's `flags`.
    ///
    /// # Errors
    ///
    /// When it can't be opened.
    fn open_as(name: &str, flags: c_int) -> Result<Self, SqliteError> {
        let functions = FUNCTIONS.as_ref().ok_or(SqliteError::Missing)?;
        let name = CString::new(name).map_err(|_| SqliteError::Zero)?;
        let mut db = null_mut();
        // SAFETY: a name that ends in a zero and outlives the call, a local for the handle, and no file system of its own.
        let opened = unsafe { (functions.open_v2)(name.as_ptr(), &raw mut db, flags, null()) };
        // A handle comes with most failures too, and is closed with this.
        let database = Self { functions, db };
        if opened == OK {
            Ok(database)
        } else {
            Err(database.failure())
        }
    }

    /// Why the last call failed.
    fn failure(&self) -> SqliteError {
        if self.db.is_null() {
            return SqliteError::Failed("out of memory".into());
        }
        // SAFETY: a live handle. The text is `SQLite`'s own, ends in a zero and is copied before the next call.
        let text = unsafe {
            let text = (self.functions.errmsg)(self.db);
            if text.is_null() {
                return SqliteError::Failed(String::new());
            }
            CStr::from_ptr(text)
        };
        SqliteError::Failed(into_text(text.to_bytes()))
    }

    /// Runs `sql`, one statement, and gives `each` the values of every row, until it breaks off or `within` is over. The
    /// names of the columns are given back.
    ///
    /// # Errors
    ///
    /// When the statement fails or takes longer. Rows may have been given before that.
    pub fn read(
        &self,
        sql: &str,
        within: Duration,
        each: impl FnMut(Vec<Value>) -> ControlFlow<()>,
    ) -> Result<Vec<String>, SqliteError> {
        std::thread::scope(|scope| {
            let (reading, over) = mpsc::channel::<()>();
            let database = ToInterrupt(self);
            // Rows of a table are counted in one step of a statement, in which nothing looks at the time.
            scope.spawn(move || {
                let mut wait = within;
                while over.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
                    database.interrupt();
                    // Between two steps nothing hears of it.
                    wait = Duration::from_millis(10);
                }
            });
            let read = self.run(sql, within, each);
            drop(reading);
            read
        })
    }

    /// [`read`](Self::read), with a look at the time between the steps of the statement.
    ///
    /// # Errors
    ///
    /// As there.
    fn run(
        &self,
        sql: &str,
        within: Duration,
        mut each: impl FnMut(Vec<Value>) -> ControlFlow<()>,
    ) -> Result<Vec<String>, SqliteError> {
        let sql = CString::new(sql).map_err(|_| SqliteError::Zero)?;
        let until = Instant::now() + within;
        let _limit = Limit::set(self, &until);
        let mut stmt = null_mut();
        // SAFETY: a live handle, a statement that ends in a zero and outlives the call, and a local for what is made of it.
        let prepared = unsafe { (self.functions.prepare_v2)(self.db, sql.as_ptr(), -1, &raw mut stmt, null_mut()) };
        let statement = Statement { of: self, stmt };
        if prepared != OK {
            return Err(self.failed(prepared));
        }
        // SAFETY: a live statement, or null, which has no columns.
        let count = unsafe { (self.functions.column_count)(stmt) };
        let names = (0..count).map(|column| statement.name(column)).collect();
        loop {
            // SAFETY: as above.
            match unsafe { (self.functions.step)(stmt) } {
                // What was counted until then isn't all.
                ROW if Instant::now() > until => return Err(SqliteError::TookTooLong),
                ROW => {
                    if each((0..count).map(|column| statement.value(column)).collect()).is_break() {
                        return Ok(names);
                    }
                }
                DONE => return Ok(names),
                code => return Err(self.failed(code)),
            }
        }
    }

    fn failed(&self, code: c_int) -> SqliteError {
        if code == INTERRUPTED {
            SqliteError::TookTooLong
        } else {
            self.failure()
        }
    }
}

impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: a handle that `open_v2` gave, or null, closed once.
        unsafe { (self.functions.close_v2)(self.db) };
    }
}

/// A database for another thread, which can do nothing but end what it does.
struct ToInterrupt<'a>(&'a Database);

// SAFETY: `sqlite3_interrupt` is the one call that `SQLite` allows from any thread while the database is open, which it
// is for as long as this borrows it.
unsafe impl Send for ToInterrupt<'_> {}

impl ToInterrupt<'_> {
    fn interrupt(&self) {
        // SAFETY: as above, and the handle isn't null: a database that is read was opened.
        unsafe { (self.0.functions.interrupt)(self.0.db) };
    }
}

/// Ends what a database does once a time is over, for as long as this lives.
struct Limit<'a>(&'a Database);

impl<'a> Limit<'a> {
    fn set(of: &'a Database, until: &'a Instant) -> Self {
        /// Whether the time is over.
        ///
        /// # Safety
        ///
        /// `until` points to an [`Instant`].
        unsafe extern "system" fn is_over(until: *mut c_void) -> c_int {
            // SAFETY: the caller answers for it.
            c_int::from(Instant::now() > unsafe { *until.cast::<Instant>() })
        }
        let until = std::ptr::from_ref(until).cast_mut().cast();
        // SAFETY: a live handle, and a function that only reads the time it is given, which outlives the `Limit` that takes it away again.
        unsafe { (of.functions.progress_handler)(of.db, LOOK_EVERY, Some(is_over), until) };
        Self(of)
    }
}

impl Drop for Limit<'_> {
    fn drop(&mut self) {
        // SAFETY: a live handle; without a function nothing is asked any more.
        unsafe { (self.0.functions.progress_handler)(self.0.db, 0, None, null_mut()) };
    }
}

/// A statement that was made ready, or null.
struct Statement<'a> {
    of: &'a Database,
    stmt: *mut Stmt,
}

impl Statement<'_> {
    fn name(&self, column: c_int) -> String {
        // SAFETY: a live statement and one of its columns. The text ends in a zero and is copied at once.
        unsafe {
            let name = (self.of.functions.column_name)(self.stmt, column);
            if name.is_null() {
                String::new()
            } else {
                into_text(CStr::from_ptr(name).to_bytes())
            }
        }
    }

    /// What the row that the statement is at has in `column`.
    fn value(&self, column: c_int) -> Value {
        let functions = self.of.functions;
        // SAFETY: a live statement at a row, and one of its columns. The pointers are `SQLite`'s own until the next call
        // for this column, and the bytes are counted after they were asked for, as it says.
        unsafe {
            let bytes = |start: *const u8| {
                let count = usize::try_from((functions.column_bytes)(self.stmt, column)).unwrap_or_default();
                if start.is_null() {
                    (&[][..], 0)
                } else {
                    (std::slice::from_raw_parts(start, count.min(MOST_BYTES)), count)
                }
            };
            match (functions.column_type)(self.stmt, column) {
                1 => Value::Integer((functions.column_int64)(self.stmt, column)),
                2 => Value::Real((functions.column_double)(self.stmt, column)),
                3 => Value::Text(into_text(bytes((functions.column_text)(self.stmt, column)).0)),
                4 => {
                    let (start, count) = bytes((functions.column_blob)(self.stmt, column).cast());
                    Value::Blob(start.to_vec(), count)
                }
                _ => Value::Null,
            }
        }
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        // SAFETY: a statement of a database that is still open, or null, let go once.
        unsafe { (self.of.functions.finalize)(self.stmt) };
    }
}

fn into_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `path` as `SQLite` is given a file that nothing changes.
fn uri_of(path: &Path) -> String {
    // One on another PC begins with two slashes of its own, and four are what `SQLite` takes for that.
    let is_elsewhere = path.as_os_str().as_encoded_bytes().starts_with(br"\\");
    let mut uri = String::from(if is_elsewhere { "file://" } else { "file:///" });
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':' | b'/' => uri.push(char::from(*byte)),
            _ => {
                // Writing into a text can't fail.
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri.push_str("?immutable=1");
    uri
}

/// Databases for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{ControlFlow, Database, Duration, Path};

    /// A database at `path` that is open to be written to, with what each of `sql` makes in it.
    ///
    /// # Panics
    ///
    /// When `SQLite` can't do it.
    #[must_use]
    pub fn make(path: &Path, sql: &[&str]) -> Database {
        // `SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE`
        let database = Database::open_as(path.to_str().expect("a path in Unicode"), 0x02 | 0x04).expect("a database");
        for sql in sql {
            let done = database.read(sql, Duration::from_secs(30), |_| ControlFlow::Continue(()));
            done.expect(sql);
        }
        database
    }
}

#[cfg(test)]
mod tests {
    use super::testing::make as made;
    use super::*;
    use std::path::PathBuf;

    /// A folder of the test's, gone with this.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("glint-sqlite {name} ü#%-{}", std::process::id()));
            std::fs::create_dir_all(&path).expect("a folder of the test's");
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const LONG: Duration = Duration::from_secs(30);

    fn rows(database: &Database, sql: &str) -> Vec<Vec<Value>> {
        let mut rows = Vec::new();
        let read = database.read(sql, LONG, |row| {
            rows.push(row);
            ControlFlow::Continue(())
        });
        read.expect("the rows");
        rows
    }

    #[test]
    fn a_database_that_is_in_use_is_read_and_nothing_is_left_beside_it() {
        let folder = Folder::new("in use");
        let path = folder.0.join("a base.db");
        let used = made(
            &path,
            &[
                "CREATE TABLE t(a, b, c, d, e)",
                "INSERT INTO t VALUES (1, 2.5, 'grün', x'00ff', NULL), (2, 0, '', x'', 'x')",
                // Its program is in the middle of a change and lets nobody else in.
                "BEGIN EXCLUSIVE",
                "INSERT INTO t(a) VALUES (3)",
            ],
        );
        let before = names_in(&folder.0);
        let database = Database::open(&path).expect("the database");
        let first = [
            Value::Integer(1),
            Value::Real(2.5),
            Value::Text("grün".into()),
            Value::Blob(vec![0, 0xFF], 2),
            Value::Null,
        ];
        let found = rows(&database, "SELECT * FROM t ORDER BY a");
        assert_eq!((found.len(), &found[0][..]), (2, &first[..]));
        assert_eq!(found[1][3], Value::Blob(Vec::new(), 0));
        assert_eq!(names_in(&folder.0), before);
        let names = database.read("SELECT a AS first, b FROM t", LONG, |_| ControlFlow::Break(()));
        assert_eq!(names, Ok(vec!["first".into(), "b".into()]));
        // Nor can anything be changed through it.
        let changed = database.read("DELETE FROM t", LONG, |_| ControlFlow::Continue(()));
        assert!(matches!(changed, Err(SqliteError::Failed(_))), "{changed:?}");
        drop((database, used));
    }

    #[test]
    fn rows_that_take_too_long_to_count_arent_counted() {
        let folder = Folder::new("long");
        let path = folder.0.join("a.db");
        let fill = "INSERT INTO t WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 80000)
            SELECT randomblob(400) FROM n";
        drop(made(&path, &["PRAGMA page_size = 512", "CREATE TABLE t(a)", fill]));
        let database = Database::open(&path).expect("the database");
        let count = "SELECT count(*) FROM t";
        // All of it is one step, in which it isn't asked for the time.
        let took = |within| {
            let started = Instant::now();
            let counted = database.read(count, within, |_| ControlFlow::Break(()));
            (counted.err(), started.elapsed())
        };
        let (error, whole) = took(LONG);
        assert_eq!(error, None);
        let (error, ended) = took(Duration::from_millis(1));
        assert_eq!(error, Some(SqliteError::TookTooLong));
        assert!(ended < whole / 2, "{ended:?} of {whole:?}");
        // What was ended once isn't ended again.
        assert_eq!(rows(&database, count), [[Value::Integer(80000)]]);
    }

    fn names_in(folder: &Path) -> Vec<PathBuf> {
        let mut names: Vec<PathBuf> = std::fs::read_dir(folder)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn one_on_another_pc_has_four_slashes() {
        assert_eq!(uri_of(Path::new(r"C:\a b.db")), "file:///C:/a%20b.db?immutable=1");
        assert_eq!(
            uri_of(Path::new(r"\\server\share\a.db")),
            "file:////server/share/a.db?immutable=1"
        );
    }

    #[test]
    fn what_never_ends_is_ended() {
        let folder = Folder::new("endless");
        let path = folder.0.join("a.db");
        drop(made(&path, &["CREATE TABLE t(a)"]));
        let database = Database::open(&path).expect("the database");
        let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT max(i) FROM n";
        let since = Instant::now();
        let ended = database.read(endless, Duration::from_millis(50), |_| ControlFlow::Continue(()));
        assert_eq!(ended, Err(SqliteError::TookTooLong));
        assert!(since.elapsed() < Duration::from_secs(5));
        // It can go on after that.
        assert_eq!(rows(&database, "SELECT 1"), [[Value::Integer(1)]]);
    }

    #[test]
    fn what_is_no_database_says_so() {
        let folder = Folder::new("none");
        let path = folder.0.join("a.db");
        std::fs::write(
            &path,
            "this is a text and no database at all, and long enough for one".repeat(20),
        )
        .expect("a file");
        let read = Database::open(&path)
            .and_then(|database| database.read("SELECT * FROM sqlite_schema", LONG, |_| ControlFlow::Continue(())));
        assert!(matches!(read, Err(SqliteError::Failed(_))), "{read:?}");
        assert!(Database::open(&folder.0.join("gone.db")).is_err());
        assert!(!folder.0.join("gone.db").exists(), "none is made");
    }
}
