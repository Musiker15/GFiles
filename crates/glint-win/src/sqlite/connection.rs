//! A database that stays open to be looked through and changed, as other programs have it open too.

use super::{Db, FUNCTIONS, Functions, INTERRUPTED, Stmt, Value, into_text, uri_of};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::marker::PhantomData;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const OK: c_int = 0;
const ROW: c_int = 100;
const DONE: c_int = 101;
/// `SQLITE_BUSY` and `SQLITE_LOCKED`
const BUSY: c_int = 5;
const LOCKED: c_int = 6;
/// So many pages are copied before others can go on with the database.
const PAGES: c_int = 2000;
/// It is begun anew so often, as others write meanwhile, before all of it is copied in one step.
const MOST_RESTARTS: usize = 3;
/// `SQLITE_TRANSIENT`: what is bound is copied before the call is over.
const COPIED: isize = -1;
/// `SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE`
const KEEP_THE_LOG: c_int = 1006;
/// `SQLITE_DBCONFIG_DEFENSIVE`
const DEFENSIVE: c_int = 1010;
/// `SQLITE_DBCONFIG_TRUSTED_SCHEMA`
const TRUSTED_SCHEMA: c_int = 1017;
/// `SQLITE_DENY`
const DENY: c_int = 1;
/// What a statement would do: `SQLITE_PRAGMA`, `SQLITE_ATTACH` and `SQLITE_FUNCTION`
const PRAGMA: c_int = 19;
const ATTACH: c_int = 24;
const FUNCTION: c_int = 31;
/// Settings that lead to other files, let a connection do what it was kept from, or keep other programs out.
const REFUSED_SETTINGS: [&str; 6] = [
    "data_store_directory",
    "locking_mode",
    "query_only",
    "temp_store_directory",
    "trusted_schema",
    "writable_schema",
];

/// How a database is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// To be read, as other programs change it.
    Read,
    /// To be read and changed.
    Write,
    /// To be read as a file that nothing changes. It is for a place in which `SQLite` can make no file of its own.
    Frozen,
}

/// What kind of trouble it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// This Windows has no `SQLite`.
    Missing,
    /// Another program has it locked.
    Locked,
    /// It was told to stop.
    Stopped,
    /// It can't be written to.
    ReadOnly,
    /// It can't be opened.
    CannotOpen,
    /// It is no database, or one that is encrypted.
    NoDatabase,
    /// It is damaged.
    Damaged,
    /// The drive is full.
    Full,
    /// What was to be written breaks a rule of the database.
    Rule,
    /// Something else, which `SQLite` says in its own words.
    Other,
}

/// Why `SQLite` wouldn't.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{says}")]
pub struct Refused {
    /// What kind of trouble it was.
    pub kind: Kind,
    /// Why, in `SQLite`'s words.
    pub says: String,
}

impl Refused {
    fn new(code: c_int, says: String) -> Self {
        let kind = match code & 0xFF {
            5 | 6 => Kind::Locked,
            8 => Kind::ReadOnly,
            9 => Kind::Stopped,
            11 => Kind::Damaged,
            13 => Kind::Full,
            14 => Kind::CannotOpen,
            19 => Kind::Rule,
            26 => Kind::NoDatabase,
            _ => Kind::Other,
        };
        Self { kind, says }
    }

    fn other(says: &str) -> Self {
        Self {
            kind: Kind::Other,
            says: says.into(),
        }
    }
}

/// An open database, closed once nobody holds it any more.
struct Handle {
    functions: &'static Functions,
    db: *mut Db,
}

// SAFETY: Windows' `SQLite` is built to be used by several threads (`THREADSAFE=1`), so a handle may go to another. Only
// `Connection`, which stays with one thread at a time, does more with it than interrupt, and that is allowed from any.
unsafe impl Send for Handle {}
// SAFETY: as above.
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle that `open_v2` gave, or null, closed once.
        unsafe { (self.functions.close_v2)(self.db) };
    }
}

/// Ends what a database is doing, from any thread. It doesn't keep the database open.
#[derive(Clone)]
pub struct Interrupter(Weak<Handle>);

impl Interrupter {
    /// Ends the statements that run now. Those that begin later aren't touched.
    pub fn interrupt(&self) {
        if let Some(handle) = self.0.upgrade() {
            // SAFETY: the handle is open for as long as this holds it, and isn't null, since a connection came of it.
            unsafe { (handle.functions.interrupt)(handle.db) };
        }
    }
}

/// A database that is open to one thread at a time.
pub struct Connection {
    handle: Arc<Handle>,
    /// It may go to another thread, but two can't use it at once.
    _one: PhantomData<std::cell::Cell<()>>,
}

impl Connection {
    /// Opens the database at `path`. That it is none is said by the first statement.
    ///
    /// What is in it isn't trusted: its views and triggers can't call what does more than to calculate, and nothing can
    /// write over what holds it together.
    ///
    /// # Errors
    ///
    /// When it can't be opened.
    pub fn open(path: &Path, access: Access) -> Result<Self, Refused> {
        // `SQLITE_OPEN_READONLY`, `SQLITE_OPEN_READWRITE` and `SQLITE_OPEN_URI`
        let (flags, mut uri) = match access {
            Access::Read | Access::Frozen => (0x01 | 0x40, uri_of(path)),
            Access::Write => (0x02 | 0x40, uri_of(path)),
        };
        if access != Access::Frozen
            && let Some(at) = uri.rfind('?')
        {
            uri.truncate(at);
        }
        Self::open_as(&uri, flags)
    }

    /// Makes an empty database at `path`, where there is no file yet.
    ///
    /// # Errors
    ///
    /// When it can't be made.
    pub fn make(path: &Path) -> Result<Self, Refused> {
        let file = std::fs::File::create_new(path).map_err(|error| Refused {
            kind: Kind::CannotOpen,
            says: error.to_string(),
        })?;
        drop(file);
        Self::open(path, Access::Write)
    }

    /// # Errors
    ///
    /// When it can't be opened.
    fn open_as(name: &str, flags: c_int) -> Result<Self, Refused> {
        let functions = FUNCTIONS.as_ref().ok_or_else(|| Refused {
            kind: Kind::Missing,
            says: "Windows has no SQLite".into(),
        })?;
        let name = CString::new(name).map_err(|_| Refused::other("there is a zero in the path"))?;
        let mut db = null_mut();
        // SAFETY: a name that ends in a zero and outlives the call, a local for the handle, and no file system of its own.
        let opened = unsafe { (functions.open_v2)(name.as_ptr(), &raw mut db, flags, null()) };
        // A handle comes with most failures too, and is closed with this.
        let connection = Self {
            handle: Arc::new(Handle { functions, db }),
            _one: PhantomData,
        };
        if opened != OK {
            return Err(connection.refused(opened));
        }
        connection.set(DEFENSIVE, true);
        connection.set(TRUSTED_SCHEMA, false);
        Ok(connection)
    }

    /// Switches one of the settings of `sqlite3_db_config` that are on or off. One that an older `SQLite` doesn't know stays
    /// as it is.
    fn set(&self, setting: c_int, is_on: bool) {
        let ignored: *mut c_int = null_mut();
        // SAFETY: a live handle, and for these settings an `int` and a pointer to one, which may be null.
        unsafe { (self.handle.functions.db_config)(self.handle.db, setting, c_int::from(is_on), ignored) };
    }

    /// Leaves the log (`-wal`) as it is when the database is closed, if `is_kept`. Otherwise the last program to close it
    /// writes the log into the file.
    pub fn keep_the_log(&self, is_kept: bool) {
        self.set(KEEP_THE_LOG, is_kept);
    }

    /// How long a statement waits for the lock of another program.
    pub fn wait_for_locks(&self, wait: Duration) {
        let millis = c_int::try_from(wait.as_millis()).unwrap_or(c_int::MAX);
        // SAFETY: a live handle.
        unsafe { (self.handle.functions.busy_timeout)(self.handle.db, millis) };
    }

    /// What ends its statements from another thread.
    #[must_use]
    pub fn interrupter(&self) -> Interrupter {
        Interrupter(Arc::downgrade(&self.handle))
    }

    /// How many rows the last `INSERT`, `UPDATE` or `DELETE` wrote.
    #[must_use]
    pub fn changes(&self) -> usize {
        // SAFETY: a live handle.
        usize::try_from(unsafe { (self.handle.functions.changes)(self.handle.db) }).unwrap_or_default()
    }

    /// How many rows were written since it was opened, those that triggers wrote among them.
    #[must_use]
    pub fn all_changes(&self) -> usize {
        // SAFETY: a live handle.
        usize::try_from(unsafe { (self.handle.functions.total_changes)(self.handle.db) }).unwrap_or_default()
    }

    /// Keeps statements that are made ready from now on within this database, if `is_kept`: they can't open another file, load a
    /// program, or change the settings that see to that. `VACUUM` still works.
    ///
    /// # Errors
    ///
    /// When that can't be set.
    pub fn stay_within(&self, is_kept: bool) -> Result<(), Refused> {
        let asked = is_kept.then_some(is_within as super::Authorizer);
        // SAFETY: a live handle, and a function that needs nothing of its own.
        self.checked(unsafe { (self.handle.functions.set_authorizer)(self.handle.db, asked, null_mut()) })
    }

    /// Whether a transaction was begun and hasn't ended. A statement that fails may have ended it.
    #[must_use]
    pub fn is_in_transaction(&self) -> bool {
        // SAFETY: a live handle.
        unsafe { (self.handle.functions.get_autocommit)(self.handle.db) == 0 }
    }

    /// Why the last call failed, which gave `code`.
    fn refused(&self, code: c_int) -> Refused {
        let Handle { functions, db } = *self.handle;
        if db.is_null() {
            return Refused::other("out of memory");
        }
        // SAFETY: a live handle. The text is `SQLite`'s own, ends in a zero and is copied before the next call.
        unsafe {
            let extended = (functions.extended_errcode)(db);
            let text = (functions.errmsg)(db);
            let says = if text.is_null() {
                String::new()
            } else {
                into_text(CStr::from_ptr(text).to_bytes())
            };
            Refused::new(if extended == OK { code } else { extended }, says)
        }
    }

    /// # Errors
    ///
    /// Why the last call failed, unless `code` says that it didn't.
    fn checked(&self, code: c_int) -> Result<(), Refused> {
        if code == OK { Ok(()) } else { Err(self.refused(code)) }
    }

    /// Makes the first statement of `sql` ready, and says where the rest begins. `None` if there is only space and comments.
    ///
    /// # Errors
    ///
    /// When it is no statement, or names what isn't there.
    pub fn first(&self, sql: &str) -> Result<(Option<Statement<'_>>, usize), Refused> {
        let text = CString::new(sql).map_err(|_| Refused::other("there is a zero in the statement"))?;
        let (mut stmt, mut rest) = (null_mut(), null());
        // SAFETY: a live handle, a text that ends in a zero and outlives the call, and locals for what comes of it.
        let code = unsafe {
            (self.handle.functions.prepare_v2)(self.handle.db, text.as_ptr(), -1, &raw mut stmt, &raw mut rest)
        };
        self.checked(code)?;
        let taken = if rest.is_null() {
            sql.len()
        } else {
            (rest as usize).saturating_sub(text.as_ptr() as usize).min(sql.len())
        };
        let statement = (!stmt.is_null()).then_some(Statement { of: self, stmt });
        Ok((statement, taken))
    }

    /// Makes `sql`, one statement, ready.
    ///
    /// # Errors
    ///
    /// As [`first`](Self::first).
    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>, Refused> {
        let (statement, _) = self.first(sql)?;
        statement.ok_or_else(|| Refused::other("there is no statement"))
    }

    /// Runs `sql`, one statement whose rows nobody wants, with `values` in the place of its question marks.
    ///
    /// # Errors
    ///
    /// When it fails.
    pub fn run(&self, sql: &str, values: &[Value]) -> Result<(), Refused> {
        let mut statement = self.prepare(sql)?;
        statement.bind(values)?;
        while statement.step()? {}
        Ok(())
    }

    /// Makes `to` a copy of all of this one, in one go: `to` stays as it was if that fails. What other programs write meanwhile is
    /// in the copy too. A lock of one of them is waited for as long as `wait`. It ends once `is_stopped` says so.
    ///
    /// # Errors
    ///
    /// When it can't be read, `to` can't be written, or it was stopped.
    pub fn copy_to(&self, to: &Self, wait: Duration, is_stopped: &dyn Fn() -> bool) -> Result<(), Refused> {
        let functions = self.handle.functions;
        // SAFETY: two live handles, and names that end in a zero.
        let copying =
            unsafe { (functions.backup_init)(to.handle.db, c"main".as_ptr(), self.handle.db, c"main".as_ptr()) };
        if copying.is_null() {
            return Err(to.refused(BUSY));
        }
        let mut since = Instant::now();
        let (mut left, mut restarts) = (c_int::MAX, 0);
        let last = loop {
            if is_stopped() {
                break INTERRUPTED;
            }
            // A program that writes all the time would have it begin anew for ever. It waits once, for all of it, instead.
            let pages = if restarts < MOST_RESTARTS { PAGES } else { -1 };
            // SAFETY: a copy that was begun and isn't finished, between two handles that are still open.
            match unsafe { (functions.backup_step)(copying, pages) } {
                OK => {
                    since = Instant::now();
                    // SAFETY: as above.
                    let now = unsafe { (functions.backup_remaining)(copying) };
                    restarts += usize::from(now >= left);
                    left = now;
                }
                BUSY | LOCKED if since.elapsed() < wait => std::thread::sleep(Duration::from_millis(20)),
                code => break code,
            }
        };
        // SAFETY: as above, finished once. What isn't all there is taken back.
        let finished = unsafe { (functions.backup_finish)(copying) };
        // It says nothing of a lock, or of being stopped.
        match last & 0xFF {
            BUSY | LOCKED => return Err(Refused::new(last, "database is locked".into())),
            INTERRUPTED => return Err(Refused::new(last, "interrupted".into())),
            _ => {}
        }
        to.checked(finished)
    }

    /// All rows of `sql`, one statement, with `values` in the place of its question marks.
    ///
    /// # Errors
    ///
    /// When it fails.
    pub fn rows(&self, sql: &str, values: &[Value]) -> Result<Vec<Vec<Value>>, Refused> {
        let mut statement = self.prepare(sql)?;
        statement.bind(values)?;
        let mut rows = Vec::new();
        while statement.step()? {
            rows.push(statement.row());
        }
        Ok(rows)
    }
}

/// Says whether a statement may do `what`, which is about `first` and `second`.
///
/// # Safety
///
/// The names are null or end in a zero.
unsafe extern "system" fn is_within(
    _: *mut c_void,
    what: c_int,
    first: *const c_char,
    second: *const c_char,
    _: *const c_char,
    _: *const c_char,
) -> c_int {
    let name_of = |name: *const c_char| {
        // SAFETY: `SQLite` gives null, or a text of its own that ends in a zero and stays until this returns.
        (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes())
    };
    let is_one_of = |names: &[&str], name: &[u8]| names.iter().any(|one| name.eq_ignore_ascii_case(one.as_bytes()));
    let is_refused = match what {
        // `VACUUM` works with one that has no name, which is gone afterwards. A name that isn't known yet isn't given.
        ATTACH => name_of(first).is_none_or(|name| !name.is_empty()),
        FUNCTION => name_of(second).is_some_and(|name| is_one_of(&["load_extension"], name)),
        PRAGMA => name_of(first).is_none_or(|name| is_one_of(&REFUSED_SETTINGS, name)),
        _ => false,
    };
    if is_refused { DENY } else { OK }
}

/// A statement that was made ready.
pub struct Statement<'a> {
    of: &'a Connection,
    stmt: *mut Stmt,
}

impl Statement<'_> {
    fn functions(&self) -> &'static Functions {
        self.of.handle.functions
    }

    /// Puts `values` in the place of its question marks, the first in that of the first one, and begins it anew.
    ///
    /// # Errors
    ///
    /// When there are more of them than question marks, or one is too long.
    pub fn bind(&mut self, values: &[Value]) -> Result<(), Refused> {
        let functions = self.functions();
        // SAFETY: a live statement. What it says is why its last run failed, which was told then.
        unsafe { (functions.reset)(self.stmt) };
        for (at, value) in (1..).zip(values) {
            let length = |length: usize| c_int::try_from(length).map_err(|_| Refused::other("the value is too long"));
            // SAFETY: a live statement that isn't running, and texts and bytes that are copied before the calls return.
            // An empty one is given a pointer that isn't null, which would stand for NULL.
            let code = unsafe {
                match value {
                    Value::Null => (functions.bind_null)(self.stmt, at),
                    Value::Integer(value) => (functions.bind_int64)(self.stmt, at, *value),
                    Value::Real(value) => (functions.bind_double)(self.stmt, at, *value),
                    Value::Text(text) => {
                        let start = text.as_ptr().cast::<c_char>();
                        (functions.bind_text)(self.stmt, at, start, length(text.len())?, COPIED)
                    }
                    Value::Blob(bytes, _) => {
                        let start = bytes.as_ptr().cast();
                        (functions.bind_blob)(self.stmt, at, start, length(bytes.len())?, COPIED)
                    }
                }
            };
            self.of.checked(code)?;
        }
        Ok(())
    }

    /// Goes to the next row, and says whether there is one.
    ///
    /// # Errors
    ///
    /// When it fails or was interrupted.
    pub fn step(&mut self) -> Result<bool, Refused> {
        // SAFETY: a live statement.
        match unsafe { (self.functions().step)(self.stmt) } {
            ROW => Ok(true),
            DONE => Ok(false),
            code => Err(self.of.refused(code)),
        }
    }

    /// Whether it changes nothing in the database.
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        // SAFETY: a live statement.
        unsafe { (self.functions().stmt_readonly)(self.stmt) != 0 }
    }

    /// How many places it has for values that are given beside it.
    #[must_use]
    pub fn places(&self) -> usize {
        // SAFETY: a live statement.
        usize::try_from(unsafe { (self.functions().bind_parameter_count)(self.stmt) }).unwrap_or(0)
    }

    /// The names of its columns. There are none if it gives no rows.
    #[must_use]
    pub fn columns(&self) -> Vec<String> {
        self.of_columns(self.functions().column_name)
    }

    /// The types its columns are declared with in their tables. One that is worked out has none, which is an empty text here.
    #[must_use]
    pub fn declared(&self) -> Vec<String> {
        self.of_columns(self.functions().column_decltype)
    }

    /// What `asks` says of each column.
    fn of_columns(&self, asks: unsafe extern "system" fn(*mut Stmt, c_int) -> *const c_char) -> Vec<String> {
        // SAFETY: a live statement and its own columns. The texts end in a zero and are copied at once.
        unsafe {
            let count = (self.functions().column_count)(self.stmt);
            let texts = (0..count).map(|column| {
                let text = asks(self.stmt, column);
                if text.is_null() {
                    String::new()
                } else {
                    into_text(CStr::from_ptr(text).to_bytes())
                }
            });
            texts.collect()
        }
    }

    /// What the row it is at has in each column, whole.
    #[must_use]
    pub fn row(&self) -> Vec<Value> {
        // SAFETY: a live statement.
        let count = unsafe { (self.functions().column_count)(self.stmt) };
        (0..count).map(|column| self.value(column)).collect()
    }

    fn value(&self, column: c_int) -> Value {
        let functions = self.functions();
        // SAFETY: a live statement, and one of its columns; `SQLite` gives NULL where it is at no row.
        match unsafe { (functions.column_type)(self.stmt, column) } {
            // SAFETY: as above.
            1 => Value::Integer(unsafe { (functions.column_int64)(self.stmt, column) }),
            // SAFETY: as above.
            2 => Value::Real(unsafe { (functions.column_double)(self.stmt, column) }),
            3 => Value::Text(self.with_bytes(column, into_text)),
            4 => {
                let bytes = self.with_bytes(column, <[u8]>::to_vec);
                let count = bytes.len();
                Value::Blob(bytes, count)
            }
            _ => Value::Null,
        }
    }

    /// Gives `take` the bytes of the text or the blob that the row it is at has in `column`.
    pub fn with_bytes<R>(&self, column: c_int, take: impl FnOnce(&[u8]) -> R) -> R {
        let functions = self.functions();
        // SAFETY: a live statement, and one of its columns. The bytes are `SQLite`'s own until the next call for this
        // statement, which `take` can't make, and are counted after they were asked for, as it says. A text is asked for as
        // one, so that it is in UTF-8.
        unsafe {
            let start: *const u8 = if (functions.column_type)(self.stmt, column) == 3 {
                (functions.column_text)(self.stmt, column)
            } else {
                (functions.column_blob)(self.stmt, column).cast()
            };
            let count = usize::try_from((functions.column_bytes)(self.stmt, column)).unwrap_or_default();
            take(if start.is_null() {
                &[]
            } else {
                std::slice::from_raw_parts(start, count)
            })
        }
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        // SAFETY: a statement of a database that is still open, let go once.
        unsafe { (self.functions().finalize)(self.stmt) };
    }
}

#[cfg(test)]
mod tests;
