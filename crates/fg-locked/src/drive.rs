//! Shows an open folder to all programs of this account, by `WinFsp`, which calls the functions here on threads of its
//! own. It makes sure that nothing else runs while a file is made, renamed or deleted; reading and writing one file at
//! the same time is looked after here.

use crate::Error;
use crate::content::Content;
use crate::tree::{Item, Only, Tree, encrypted, facts_of, failed, is, kept_in_place, text};
use crate::winfsp::library;
use crate::winfsp::{DELETES, DIR_INFO, DirInfo, FLAGS, FileInfo, Interface, Library, System, Volume, VolumeInfo};
use glint_model::paths::into_text;
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_DISK_FULL, ERROR_FILE_EXISTS, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Foundation::{
    ERROR_DIR_NOT_EMPTY, NTSTATUS, STATUS_ACCESS_DENIED, STATUS_BUFFER_OVERFLOW, STATUS_END_OF_FILE,
    STATUS_FILE_CORRUPT_ERROR, STATUS_OBJECT_NAME_COLLISION, STATUS_OBJECT_NAME_INVALID, STATUS_SUCCESS,
    STATUS_UNEXPECTED_IO_ERROR,
};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::PSECURITY_DESCRIPTOR;
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_ARCHIVE, FILE_BASIC_INFO, FILE_WRITE_ATTRIBUTES, FileBasicInfo,
    GetDiskFreeSpaceExW, GetFileInformationByHandle, SetFileInformationByHandle,
};
use windows::core::{HSTRING, w};

/// `FILE_DIRECTORY_FILE`: a folder is to be made.
const FOLDER: u32 = 1;
/// What stands for attributes that aren't to be changed (`INVALID_FILE_ATTRIBUTES`).
const UNCHANGED: u32 = u32::MAX;
/// How much space a file takes at least, as Windows is told.
const UNIT: u64 = 4096;

/// A file that is open, once for all who have it open.
struct Node {
    content: Mutex<Content>,
    /// Whether the encrypted file is open for writing: not while it is a read-only one.
    writes: AtomicBool,
    /// How many still have it open.
    users: AtomicUsize,
}

impl Node {
    fn content(&self) -> MutexGuard<'_, Content> {
        self.content.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a program has opened.
struct Handle {
    /// The file. None for a folder.
    node: Option<Arc<Node>>,
    /// Where it is, encrypted.
    real: Mutex<PathBuf>,
    /// What is in the folder, as `WinFsp` keeps it.
    list: Mutex<List>,
}

/// A list of `WinFsp`'s, which is null at first.
struct List(*mut c_void);

// SAFETY: `WinFsp` locks it itself.
unsafe impl Send for List {}

/// A folder that is shown.
struct Served {
    tree: Arc<Tree>,
    library: &'static Library,
    /// The files that are open, by where they are, encrypted. Their numbers on the disk don't do: on some disks and
    /// servers two files can have the same.
    nodes: Mutex<HashMap<PathBuf, Weak<Node>>>,
    /// What programs have open, for when the folder is locked meanwhile.
    handles: Mutex<HashMap<usize, Arc<Handle>>>,
    /// Who may open anything in it: this account.
    security: Vec<u8>,
    label: Vec<u16>,
}

impl Served {
    fn handles(&self) -> MutexGuard<'_, HashMap<usize, Arc<Handle>>> {
        self.handles.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `token` stands for.
    ///
    /// # Errors
    ///
    /// When nothing does.
    fn handle(&self, token: *mut c_void) -> io::Result<Arc<Handle>> {
        let handles = self.handles();
        handles
            .get(&token.addr())
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    /// Has `handle` stand for something new, and gives that.
    fn keep(&self, handle: Handle) -> *mut c_void {
        let handle = Arc::new(handle);
        let token = Arc::as_ptr(&handle).cast_mut().cast::<c_void>();
        self.handles().insert(token.addr(), handle);
        token
    }

    /// The file `item`, as whoever has it open has it.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn node(&self, item: &Item) -> io::Result<Arc<Node>> {
        let mut nodes = self.nodes();
        if let Some(node) = nodes.get(&item.real).and_then(Weak::upgrade) {
            if !node.writes.load(Ordering::SeqCst)
                && let (file, true) = encrypted(&item.real)?
            {
                // It was read-only when it was opened first.
                node.content().go_on_with(file);
                node.writes.store(true, Ordering::SeqCst);
            }
            node.users.fetch_add(1, Ordering::SeqCst);
            return Ok(node);
        }
        let (file, writes) = encrypted(&item.real)?;
        let node = Arc::new(Node {
            content: Mutex::new(self.tree.content_of(file)?),
            writes: AtomicBool::new(writes),
            users: AtomicUsize::new(1),
        });
        nodes.retain(|_, node| node.strong_count() > 0);
        nodes.insert(item.real.clone(), Arc::downgrade(&node));
        Ok(node)
    }

    fn nodes(&self) -> MutexGuard<'_, HashMap<PathBuf, Weak<Node>>> {
        self.nodes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What was at `old` is at `new` now, and what was there is gone.
    fn moved(&self, old: &Path, new: &Path) {
        if old == new {
            return;
        }
        let mut nodes = self.nodes();
        nodes.remove(new);
        *nodes = nodes
            .drain()
            .map(|(real, node)| (after_move(&real, old, new).unwrap_or(real), node))
            .collect();
        drop(nodes);
        for handle in self.handles().values() {
            let mut real = handle.real();
            if let Some(there) = after_move(&real, old, new) {
                *real = there;
            }
        }
    }

    /// Opens `item`.
    ///
    /// # Errors
    ///
    /// When it can't be read.
    fn open(&self, item: Item) -> io::Result<(*mut c_void, FileInfo)> {
        let node = if item.is_folder() {
            None
        } else {
            Some(self.node(&item)?)
        };
        let handle = Handle {
            node,
            real: Mutex::new(item.real),
            list: Mutex::new(List(null_mut())),
        };
        let info = handle.info()?;
        Ok((self.keep(handle), info))
    }

    /// How much there is on the disk and how much is free.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say.
    fn space(&self) -> io::Result<(u64, u64)> {
        let (mut free, mut total) = (0, 0);
        let folder = HSTRING::from(self.tree.root().as_os_str());
        // SAFETY: the text ends with a zero, and the call writes the two numbers.
        unsafe { GetDiskFreeSpaceExW(&folder, Some(&raw mut free), Some(&raw mut total), None) }?;
        Ok((total, free))
    }
}

impl Handle {
    fn real(&self) -> MutexGuard<'_, PathBuf> {
        self.real.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What Windows is told about it.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say it of the encrypted one.
    fn info(&self) -> io::Result<FileInfo> {
        let (facts, size) = match &self.node {
            Some(node) => {
                let content = node.content();
                (facts(content.file())?, content.size())
            }
            None => (facts(&facts_of(&self.real(), 0)?)?, 0),
        };
        Ok(info(&facts, size))
    }

    /// Gives it these attributes and times. A zero changes nothing.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    fn dress(&self, attributes: u32, created: u64, accessed: u64, written: u64) -> io::Result<()> {
        let basic = FILE_BASIC_INFO {
            CreationTime: created.cast_signed(),
            LastAccessTime: accessed.cast_signed(),
            LastWriteTime: written.cast_signed(),
            ChangeTime: 0,
            FileAttributes: attributes,
        };
        let set = |file: &File| {
            let size = u32::try_from(size_of::<FILE_BASIC_INFO>()).unwrap_or_default();
            // SAFETY: the file is open, and the call reads as much as it is told there is.
            unsafe {
                SetFileInformationByHandle(
                    HANDLE(file.as_raw_handle()),
                    FileBasicInfo,
                    (&raw const basic).cast(),
                    size,
                )
            }
            .map_err(io::Error::from)
        };
        match &self.node {
            Some(node) => set(node.content().file()),
            None => set(&facts_of(&self.real(), FILE_WRITE_ATTRIBUTES.0)?),
        }
    }
}

/// Where `real` is after what was at `old` moved to `new`. None when that doesn't concern it.
fn after_move(real: &Path, old: &Path, new: &Path) -> Option<PathBuf> {
    let rest = real.strip_prefix(old).ok()?;
    Some(if rest.as_os_str().is_empty() {
        new.to_path_buf()
    } else {
        new.join(rest)
    })
}

/// The two halves of a number Windows gives.
fn long(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// What Windows says about `file`.
///
/// # Errors
///
/// When it doesn't.
fn facts(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut facts = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file is open, and the call fills `facts`.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut facts) }?;
    Ok(facts)
}

fn info(facts: &BY_HANDLE_FILE_INFORMATION, size: u64) -> FileInfo {
    let time = |time: windows::Win32::Foundation::FILETIME| long(time.dwHighDateTime, time.dwLowDateTime);
    let written = time(facts.ftLastWriteTime);
    FileInfo {
        attributes: crate::tree::shown(facts.dwFileAttributes),
        allocated: size.div_ceil(UNIT) * UNIT,
        size,
        created: time(facts.ftCreationTime),
        accessed: time(facts.ftLastAccessTime),
        written,
        changed: written,
        index: long(facts.nFileIndexHigh, facts.nFileIndexLow),
        ..FileInfo::default()
    }
}

/// What programs are told of `error`.
fn status(library: &Library, error: &io::Error) -> NTSTATUS {
    if is(error, ERROR_ALREADY_EXISTS) || is(error, ERROR_FILE_EXISTS) {
        return STATUS_OBJECT_NAME_COLLISION;
    }
    match error.raw_os_error().map(i32::cast_unsigned) {
        // SAFETY: the function takes any number.
        Some(code) if code >> 16 == 0x8007 => unsafe { (library.status)(code & 0xFFFF) },
        // SAFETY: as above.
        Some(code) => unsafe { (library.status)(code) },
        None => match error.kind() {
            io::ErrorKind::PermissionDenied => STATUS_ACCESS_DENIED,
            io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => STATUS_FILE_CORRUPT_ERROR,
            io::ErrorKind::InvalidFilename => STATUS_OBJECT_NAME_INVALID,
            _ => STATUS_UNEXPECTED_IO_ERROR,
        },
    }
}

/// Does `work` for the folder that `system` shows. A panic must not go on into `WinFsp`.
fn answer(system: *mut System, work: impl FnOnce(&Served) -> io::Result<()>) -> NTSTATUS {
    // SAFETY: `FSP_FILE_SYSTEM` begins with a number and then has this pointer, which [`Shown::start`] set before
    // anything is called, and which lives until nothing is called any more.
    let served = unsafe { &**system.cast::<*const Served>().add(1) };
    match catch_unwind(AssertUnwindSafe(|| work(served))) {
        Ok(Ok(())) => STATUS_SUCCESS,
        Ok(Err(error)) => status(served.library, &error),
        Err(_) => STATUS_UNEXPECTED_IO_ERROR,
    }
}

/// The text at `name`.
///
/// # Errors
///
/// When it isn't text.
///
/// # Safety
///
/// A zero ends it.
unsafe fn read_name(name: *const u16) -> io::Result<String> {
    let name = windows::core::PCWSTR(name);
    // SAFETY: the caller says so.
    text(unsafe { name.as_wide() }).ok_or_else(|| io::ErrorKind::InvalidFilename.into())
}

/// Writes who may open it all into `out`, which has room for `*size` bytes, and says how many it takes.
///
/// # Safety
///
/// `size` may be null, and `out` too when only the size is asked for.
unsafe fn put_security(served: &Served, out: *mut c_void, size: *mut usize) -> NTSTATUS {
    // SAFETY: it is null or a number of the caller's.
    let Some(size) = (unsafe { size.as_mut() }) else {
        return STATUS_SUCCESS;
    };
    let room = std::mem::replace(size, served.security.len());
    if room < served.security.len() {
        return STATUS_BUFFER_OVERFLOW;
    }
    if !out.is_null() {
        // SAFETY: there is room for it, and the two are different memory.
        unsafe { std::ptr::copy_nonoverlapping(served.security.as_ptr(), out.cast(), served.security.len()) };
    }
    STATUS_SUCCESS
}

extern "C" fn volume_info(system: *mut System, out: *mut VolumeInfo) -> NTSTATUS {
    answer(system, |served| {
        let (total, free) = served.space()?;
        let mut label = [0; 32];
        label[..served.label.len()].copy_from_slice(&served.label);
        let info = VolumeInfo {
            total,
            free,
            label_bytes: u16::try_from(served.label.len() * 2).unwrap_or_default(),
            label,
        };
        // SAFETY: `WinFsp` gives a place for it.
        unsafe { out.write(info) };
        Ok(())
    })
}

extern "C" fn security_by_name(
    system: *mut System,
    name: *const u16,
    attributes: *mut u32,
    out: *mut c_void,
    size: *mut usize,
) -> NTSTATUS {
    let mut given = STATUS_SUCCESS;
    let found = answer(system, |served| {
        // SAFETY: `WinFsp` gives a text with a zero at its end.
        let item = served.tree.find(&unsafe { read_name(name) }?)?;
        // SAFETY: it is null or a place for a number.
        if let Some(attributes) = unsafe { attributes.as_mut() } {
            *attributes = item.attributes;
        }
        // SAFETY: they are as `put_security` wants them.
        given = unsafe { put_security(served, out, size) };
        Ok(())
    });
    if found == STATUS_SUCCESS { given } else { found }
}

extern "C" fn create(
    system: *mut System,
    name: *const u16,
    options: u32,
    _access: u32,
    attributes: u32,
    _security: *const c_void,
    _allocation: u64,
    token: *mut *mut c_void,
    out: *mut FileInfo,
) -> NTSTATUS {
    answer(system, |served| {
        // SAFETY: `WinFsp` gives a text with a zero at its end.
        let path = unsafe { read_name(name) }?;
        let is_folder = options & FOLDER != 0;
        if is_folder {
            served.tree.create_folder(&path)?;
        } else {
            drop(served.tree.create(&path)?);
        }
        let (made, _) = served.open(served.tree.find(&path)?)?;
        let handle = served.handle(made)?;
        let more = if is_folder { 0 } else { FILE_ATTRIBUTE_ARCHIVE.0 };
        handle.dress(crate::tree::shown(attributes | more), 0, 0, 0)?;
        // SAFETY: `WinFsp` gives places for both.
        unsafe {
            out.write(handle.info()?);
            token.write(made);
        }
        Ok(())
    })
}

extern "C" fn open(
    system: *mut System,
    name: *const u16,
    _options: u32,
    _access: u32,
    token: *mut *mut c_void,
    out: *mut FileInfo,
) -> NTSTATUS {
    answer(system, |served| {
        // SAFETY: `WinFsp` gives a text with a zero at its end.
        let (opened, info) = served.open(served.tree.find(&unsafe { read_name(name) }?)?)?;
        // SAFETY: `WinFsp` gives places for both.
        unsafe {
            out.write(info);
            token.write(opened);
        }
        Ok(())
    })
}

/// Does `work` with what `token` stands for, and says how it is then.
fn change(
    system: *mut System,
    token: *mut c_void,
    out: *mut FileInfo,
    work: impl FnOnce(&Served, &Handle) -> io::Result<()>,
) -> NTSTATUS {
    answer(system, |served| {
        let handle = served.handle(token)?;
        work(served, &handle)?;
        // SAFETY: `WinFsp` gives a place for it.
        unsafe { out.write(handle.info()?) };
        Ok(())
    })
}

/// The file `handle` stands for.
///
/// # Errors
///
/// When it is a folder.
fn file(handle: &Handle) -> io::Result<&Node> {
    handle
        .node
        .as_deref()
        .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
}

extern "C" fn overwrite(
    system: *mut System,
    token: *mut c_void,
    attributes: u32,
    replaces: u8,
    _allocation: u64,
    out: *mut FileInfo,
) -> NTSTATUS {
    change(system, token, out, |_, handle| {
        file(handle)?.content().set_size(0)?;
        let kept = if replaces != 0 { 0 } else { handle.info()?.attributes };
        handle.dress(
            crate::tree::shown(kept | attributes | FILE_ATTRIBUTE_ARCHIVE.0),
            0,
            0,
            0,
        )
    })
}

extern "C" fn cleanup(system: *mut System, token: *mut c_void, name: *const u16, flags: u32) {
    let _ = answer(system, |served| {
        let handle = served.handle(token)?;
        let is_last = handle
            .node
            .as_ref()
            .is_some_and(|node| node.users.fetch_sub(1, Ordering::SeqCst) == 1);
        let done = if flags & DELETES != 0 && !name.is_null() {
            // SAFETY: `WinFsp` gives a text with a zero at its end.
            let item = served.tree.find(&unsafe { read_name(name) }?)?;
            served.tree.remove(&item).inspect(|()| {
                // A new file of this name is another one, even while a program still has this open.
                served.nodes().remove(&item.real);
            })
        } else if let Some(node) = handle.node.as_ref().filter(|_| is_last) {
            node.content().finish()
        } else {
            Ok(())
        };
        if let Err(error) = &done {
            // Windows has no way to tell the program.
            glint_core::crash::note(format_args!("couldn't finish a file in a locked folder: {error}"));
        }
        done
    });
}

extern "C" fn close(system: *mut System, token: *mut c_void) {
    let _ = answer(system, |served| {
        let handle = served.handles().remove(&token.addr());
        if let Some(handle) = handle {
            end_list(served, &handle);
        }
        Ok(())
    });
}

/// Lets go of the list of what is in a folder.
fn end_list(served: &Served, handle: &Handle) {
    let mut list = handle.list.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: it is null or a list of `WinFsp`'s, and is null again after this.
    unsafe { (served.library.delete_list)(&raw mut list.0) };
}

extern "C" fn read(
    system: *mut System,
    token: *mut c_void,
    out: *mut u8,
    at: u64,
    length: u32,
    done: *mut u32,
) -> NTSTATUS {
    let mut is_end = false;
    let read = answer(system, |served| {
        let handle = served.handle(token)?;
        let content = file(&handle)?.content();
        is_end = at >= content.size();
        // SAFETY: `WinFsp` gives as much memory as it wants bytes, which something was written to.
        let out = unsafe { std::slice::from_raw_parts_mut(out, length as usize) };
        let count = content.read(at, out)?;
        // SAFETY: `WinFsp` gives a place for it.
        unsafe { done.write(u32::try_from(count).unwrap_or_default()) };
        Ok(())
    });
    if read == STATUS_SUCCESS && is_end {
        STATUS_END_OF_FILE
    } else {
        read
    }
}

extern "C" fn write(
    system: *mut System,
    token: *mut c_void,
    data: *const u8,
    at: u64,
    length: u32,
    at_end: u8,
    only_inside: u8,
    done: *mut u32,
    out: *mut FileInfo,
) -> NTSTATUS {
    change(system, token, out, |_, handle| {
        // SAFETY: `WinFsp` gives as much memory as it has bytes.
        let mut data = unsafe { std::slice::from_raw_parts(data, length as usize) };
        let mut content = file(handle)?.content();
        let at = if at_end != 0 { content.size() } else { at };
        if only_inside != 0 {
            let room = usize::try_from(content.size().saturating_sub(at)).unwrap_or(usize::MAX);
            data = &data[..data.len().min(room)];
        }
        content.write(at, data)?;
        // SAFETY: `WinFsp` gives a place for it.
        unsafe { done.write(u32::try_from(data.len()).unwrap_or_default()) };
        Ok(())
    })
}

extern "C" fn flush(system: *mut System, token: *mut c_void, out: *mut FileInfo) -> NTSTATUS {
    if token.is_null() {
        // The whole folder. All that was written is with Windows already.
        return STATUS_SUCCESS;
    }
    change(system, token, out, |_, handle| match &handle.node {
        Some(node) => {
            let mut content = node.content();
            content.finish()?;
            content.file().sync_all()
        }
        None => Ok(()),
    })
}

extern "C" fn file_info(system: *mut System, token: *mut c_void, out: *mut FileInfo) -> NTSTATUS {
    change(system, token, out, |_, _| Ok(()))
}

extern "C" fn set_basic_info(
    system: *mut System,
    token: *mut c_void,
    attributes: u32,
    created: u64,
    accessed: u64,
    written: u64,
    _changed: u64,
    out: *mut FileInfo,
) -> NTSTATUS {
    let attributes = if attributes == UNCHANGED {
        0
    } else {
        crate::tree::shown(attributes)
    };
    change(system, token, out, |_, handle| {
        handle.dress(attributes, created, accessed, written)
    })
}

extern "C" fn set_size(
    system: *mut System,
    token: *mut c_void,
    size: u64,
    is_allocation: u8,
    out: *mut FileInfo,
) -> NTSTATUS {
    change(system, token, out, |served, handle| {
        let mut content = file(handle)?.content();
        let more = size.saturating_sub(content.size());
        if more > 0 && more > served.space()?.1 {
            return Err(failed(ERROR_DISK_FULL));
        }
        if is_allocation != 0 && more > 0 {
            return Ok(());
        }
        content.set_size(size)
    })
}

extern "C" fn can_delete(system: *mut System, token: *mut c_void, _name: *const u16) -> NTSTATUS {
    answer(system, |served| {
        let handle = served.handle(token)?;
        // What isn't shown, as GFiles didn't make it, keeps the folder too.
        if handle.node.is_none() && std::fs::read_dir(&*handle.real())?.next().is_some() {
            return Err(failed(ERROR_DIR_NOT_EMPTY));
        }
        Ok(())
    })
}

extern "C" fn rename(
    system: *mut System,
    _token: *mut c_void,
    name: *const u16,
    new: *const u16,
    replaces: u8,
) -> NTSTATUS {
    answer(system, |served| {
        // SAFETY: `WinFsp` gives texts with a zero at their ends.
        let (name, new) = unsafe { (read_name(name)?, read_name(new)?) };
        let old = served.tree.find(&name)?;
        let there = served.tree.find(&new).ok().map(|there| there.real);
        served.tree.rename(&old, &new, replaces != 0)?;
        if let Some(there) = there.filter(|there| *there != old.real) {
            served.nodes().remove(&there);
        }
        served.moved(&old.real, &served.tree.find(&new)?.real);
        Ok(())
    })
}

extern "C" fn security(system: *mut System, _context: *mut c_void, out: *mut c_void, size: *mut usize) -> NTSTATUS {
    let mut given = STATUS_SUCCESS;
    let _ = answer(system, |served| {
        // SAFETY: they are as `put_security` wants them.
        given = unsafe { put_security(served, out, size) };
        Ok(())
    });
    given
}

extern "C" fn read_directory(
    system: *mut System,
    token: *mut c_void,
    _pattern: *const u16,
    marker: *const u16,
    out: *mut c_void,
    length: u32,
    done: *mut u32,
) -> NTSTATUS {
    let mut listed = STATUS_SUCCESS;
    let read = answer(system, |served| {
        let handle = served.handle(token)?;
        let mut list = handle.list.lock().unwrap_or_else(PoisonError::into_inner);
        let library = served.library;
        // SAFETY: the list is null or one of `WinFsp`'s. It is filled from the beginning only.
        if unsafe { (library.begin_list)(&raw mut list.0, u8::from(marker.is_null()), &raw mut listed) } != 0 {
            let filled = fill_list(served, &handle, &mut list, &mut listed);
            // SAFETY: it was begun.
            unsafe { (library.end_list)(&raw mut list.0) };
            filled?;
        }
        if listed == STATUS_SUCCESS {
            // SAFETY: the list is whole, and the rest is as `WinFsp` gave it.
            unsafe { (library.read_list)(&raw mut list.0, marker, out, length, done) };
        }
        Ok(())
    });
    if read == STATUS_SUCCESS { listed } else { read }
}

/// Puts all that is in the folder of `handle` into `list`.
///
/// # Errors
///
/// When it can't be read. What `WinFsp` can't do is in `listed`.
fn fill_list(served: &Served, handle: &Handle, list: &mut List, listed: &mut NTSTATUS) -> io::Result<()> {
    let real = handle.real().clone();
    let mut add = |name: &str, info: FileInfo| {
        let mut entry = DirInfo {
            size: 0,
            info,
            padding: [0; 24],
            name: [0; 256],
        };
        let mut length = 0;
        for (unit, place) in name.encode_utf16().zip(&mut entry.name) {
            *place = unit;
            length += 2;
        }
        entry.size = u16::try_from(DIR_INFO + length).unwrap_or_default();
        // SAFETY: the list was begun, and the entry says how long it is.
        unsafe { (served.library.add_to_list)(&raw mut list.0, &raw mut entry, listed) != 0 }
    };
    if real != served.tree.root() {
        let own = handle.info()?;
        if !add(".", own) || !add("..", own) {
            return Ok(());
        }
    }
    for item in served.tree.list(&real)? {
        let info = FileInfo {
            attributes: item.attributes,
            allocated: item.size.div_ceil(UNIT) * UNIT,
            size: item.size,
            created: item.created,
            accessed: item.accessed,
            written: item.written,
            changed: item.written,
            ..FileInfo::default()
        };
        if !add(&item.name, info) {
            break;
        }
    }
    Ok(())
}

static INTERFACE: Interface = Interface {
    volume_info,
    set_label: 0,
    security_by_name,
    create,
    open,
    overwrite,
    cleanup,
    close,
    read,
    write,
    flush,
    file_info,
    set_basic_info,
    set_size,
    can_delete,
    rename,
    security,
    set_security: 0,
    read_directory,
    rest: [0; 45],
};

/// An open folder that programs can use. It is locked again when this goes.
pub struct Shown {
    system: *mut System,
    served: Box<Served>,
    place: PathBuf,
    /// Says to other windows that it is open here.
    _only: Only,
    /// Keeps the locked folder where it is.
    _kept: File,
}

// SAFETY: `WinFsp`'s functions may be called on any thread, and what is behind them has locks.
unsafe impl Send for Shown {}
// SAFETY: as above. What only one may do, ending it, is done by the last who has it.
unsafe impl Sync for Shown {}

impl Shown {
    /// Shows `tree` at `place`, where there is nothing yet, as a volume called `label`.
    ///
    /// # Errors
    ///
    /// When `WinFsp` isn't installed or can't, or the folder is open already.
    pub fn start(tree: Tree, label: &str, place: &Path) -> Result<Self, Error> {
        let library = library()?;
        if std::fs::symlink_metadata(place).is_ok() {
            return Err(Error::PlaceTaken(into_text(place)));
        }
        let only = tree.only_here()?;
        let kept = kept_in_place(tree.root())?;
        let served = Box::new(Served {
            tree: Arc::new(tree),
            library,
            nodes: Mutex::default(),
            handles: Mutex::default(),
            security: own_security()?,
            label: label.encode_utf16().take(31).collect(),
        });
        let mut volume = Volume {
            version: 0,
            sector_size: 512,
            sectors_per_unit: 8,
            longest_name: 255,
            created: 0,
            serial: 0x4746_494C,
            transact_timeout: 0,
            irp_timeout: 0,
            irp_capacity: 0,
            info_timeout: 1000,
            flags: FLAGS,
            prefix: [0; 192],
            system_name: [0; 16],
            more: [0; 6],
        };
        // By this name the copy queue knows that nothing of this drive may be written down.
        let name = glint_core::queue::LOCKED_FILE_SYSTEM;
        for (unit, place) in name.encode_utf16().zip(&mut volume.system_name) {
            *place = unit;
        }
        let mut system = null_mut();
        let well = |status: NTSTATUS| {
            if status.is_ok() {
                Ok(())
            } else {
                Err(Error::Driver(status.0.cast_unsigned()))
            }
        };
        // SAFETY: the texts end with a zero, and the interface is there as long as the program.
        well(unsafe {
            (library.create)(
                w!("WinFsp.Disk").0,
                &raw const volume,
                &raw const INTERFACE,
                &raw mut system,
            )
        })?;
        // SAFETY: it was just made, and has its second field for this.
        unsafe { system.cast::<*const Served>().add(1).write(&raw const *served) };
        let shown = Self {
            system,
            served,
            place: place.into(),
            _only: only,
            _kept: kept,
        };
        let place = HSTRING::from(place.as_os_str());
        // SAFETY: the text ends with a zero, and the folder is ready for calls.
        unsafe {
            well((library.set_mount_point)(system, place.as_ptr()))?;
            well((library.start)(system, 0))?;
        }
        Ok(shown)
    }

    /// Where it is.
    #[must_use]
    pub fn place(&self) -> &Path {
        &self.place
    }

    /// What is in it.
    #[must_use]
    pub fn tree(&self) -> &Arc<Tree> {
        &self.served.tree
    }

    /// How many files programs have open in it.
    #[must_use]
    pub fn open_files(&self) -> usize {
        let handles = self.served.handles();
        let is_used = |handle: &&Arc<Handle>| {
            let node = handle.node.as_ref();
            node.is_some_and(|node| node.users.load(Ordering::SeqCst) > 0)
        };
        handles.values().filter(is_used).count()
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: it was made by the library, and nothing uses it after this. Stopping waits for all calls.
        unsafe {
            (self.served.library.stop)(self.system);
            (self.served.library.delete)(self.system);
        }
        // What programs still have open gets no end of its own any more.
        for handle in std::mem::take(&mut *self.served.handles()).into_values() {
            if let Some(node) = &handle.node
                && let Err(error) = node.content().finish()
            {
                glint_core::crash::note(format_args!("couldn't finish a file in a locked folder: {error}"));
            }
            end_list(&self.served, &handle);
        }
    }
}

/// Who may open something: only this account, as it is the one that typed the password.
///
/// # Errors
///
/// When Windows doesn't say which account this is.
fn own_security() -> io::Result<Vec<u8>> {
    let user = glint_win::security::user_sid().map_err(io::Error::other)?;
    let says = HSTRING::from(format!("O:{user}G:{user}D:P(A;;FA;;;{user})"));
    let (mut made, mut size) = (PSECURITY_DESCRIPTOR::default(), 0);
    // SAFETY: the text ends with a zero. What the call makes is `size` bytes long and is freed once it is copied.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &says,
            SDDL_REVISION_1,
            &raw mut made,
            Some(&raw mut size),
        )?;
        let bytes = std::slice::from_raw_parts(made.0.cast::<u8>(), size as usize).to_vec();
        LocalFree(Some(HLOCAL(made.0)));
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_takes_along_what_is_in_the_folder_and_nothing_else() {
        let (old, new) = (Path::new(r"C:\s\files\AB"), Path::new(r"C:\s\files\CD"));
        let after = |real: &str| after_move(Path::new(real), old, new);
        assert_eq!(after(r"C:\s\files\AB").as_deref(), Some(new));
        assert_eq!(after(r"C:\s\files\AB\EF"), Some(PathBuf::from(r"C:\s\files\CD\EF")));
        assert_eq!(after(r"C:\s\files\ABC"), None);
    }
}
