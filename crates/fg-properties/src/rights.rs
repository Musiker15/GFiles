//! Who may do what with a file or a folder: its owner and the list of its entries, read and written.
//!
//! The list is read as Windows keeps it, and what isn't changed is written back byte for byte, with what isn't
//! understood here.

use crate::accounts::Sid;
use glint_win::text::absolute;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
use std::path::Path;
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{
    FILE_NON_DIRECTORY_FILE, FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_NO_RECALL, FILE_OPEN_REPARSE_POINT,
    NTCREATEFILE_CREATE_OPTIONS, NtOpenFile,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, HANDLE, HLOCAL, LocalFree, OBJ_CASE_INSENSITIVE, RtlNtStatusToDosError, UNICODE_STRING,
};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo};
use windows::Win32::Security::{
    ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, INHERIT_ONLY_ACE,
    INHERITED_ACE, IsValidAcl, NO_PROPAGATE_INHERIT_ACE, OBJECT_INHERIT_ACE, OBJECT_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
    UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ACCESS_RIGHTS, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
    WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::core::PWSTR;

/// The bits of what may be done, as Windows' own dialog puts them together.
pub mod mask {
    /// Everything.
    pub const FULL: u32 = 0x001F_01FF;
    /// All but giving rights to others.
    pub const MODIFY: u32 = 0x0013_01BF;
    /// Reading, and starting programs.
    pub const READ_EXECUTE: u32 = 0x0012_00A9;
    /// Reading.
    pub const READ: u32 = 0x0012_0089;
    /// Writing.
    pub const WRITE: u32 = 0x0010_0116;
    /// Those above, the highest first.
    pub const BASIC: [u32; 5] = [FULL, MODIFY, READ_EXECUTE, READ, WRITE];
}

/// Waiting for the file, which every ordinary opening asks for. It is part of each basic right, but Windows leaves it
/// out where one is denied: nothing could be opened then.
const SYNCHRONIZE: u32 = 0x0010_0000;

/// Whether what may be done by `mask` has all of `right` in it.
#[must_use]
pub fn holds(mask: u32, right: u32) -> bool {
    (mask | SYNCHRONIZE) & right == right
}

/// The basic rights that are wholly in `mask`, together, but for those that need `without`.
fn basics(mask: u32, without: Option<u32>) -> u32 {
    mask::BASIC
        .into_iter()
        .filter(|basic| holds(mask, *basic) && without.is_none_or(|without| !holds(*basic, without)))
        .fold(0, |sum, basic| sum | basic)
}

/// `mask` after the box of the basic right `right` was turned `on` or off. Off takes the ones that need it too, such as
/// Modify with Read.
#[must_use]
pub fn press(mask: u32, right: u32, on: bool) -> u32 {
    if on { mask | right } else { basics(mask, Some(right)) }
}

/// `mask` after the box of the single right `right` was turned `on` or off. No other box follows it.
#[must_use]
pub fn press_single(mask: u32, right: u32, on: bool) -> u32 {
    let left = mask & !right;
    if on {
        mask | right | SYNCHRONIZE
    } else if left & !SYNCHRONIZE == 0 {
        0
    } else {
        left
    }
}

/// Whether there is something in `mask` that no basic right in it says.
#[must_use]
pub fn is_special(mask: u32) -> bool {
    mask & !basics(mask, None) & !SYNCHRONIZE != 0
}

/// Whether an entry gives or takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "their names say it")]
pub enum Verdict {
    Allow,
    Deny,
}

/// What an entry of a folder is for beside the folder itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a bit of its own in Windows' entry"
)]
pub struct Reach {
    /// The folders in it.
    pub folders: bool,
    /// The files in it.
    pub files: bool,
    /// Not for the folder itself.
    pub only_below: bool,
    /// Not for what is in the folders in it.
    pub one_level: bool,
}

/// An entry of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Whom it is for.
    pub who: Sid,
    /// Whether it gives or takes.
    pub verdict: Verdict,
    /// What may, or may not, be done.
    pub mask: u32,
    /// What it is for.
    pub reach: Reach,
    /// Whether it comes from a folder above, where alone it can be changed.
    pub inherited: bool,
    /// The bytes of an entry that has more to say than this, such as a condition. It can't be changed here.
    pub raw: Option<Vec<u8>>,
}

impl Entry {
    /// This entry as one of the item's own, which doesn't come from above any more.
    #[must_use]
    pub fn into_own(mut self) -> Self {
        self.inherited = false;
        self.raw = self.raw.map(own_bytes);
        self
    }
}

/// The `bytes` of an entry, without the sign that it comes from a folder above.
fn own_bytes(mut bytes: Vec<u8>) -> Vec<u8> {
    if let Some(flags) = bytes.get_mut(1) {
        *flags &= !u8::try_from(INHERITED_ACE.0).unwrap_or(0);
    }
    bytes
}

/// Who may do what with an item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Whose it is.
    pub owner: Option<Sid>,
    /// The list. None where there is no list at all, and everyone may do everything.
    pub entries: Option<Vec<Entry>>,
    /// Whether nothing comes from the folders above.
    pub protected: bool,
    /// Whether this user may change them.
    pub may_change: bool,
    /// The list as Windows keeps it.
    list: Option<Vec<u8>>,
}

impl Rights {
    /// Whether these have the same list as `others`, whoever the owner is.
    #[must_use]
    pub fn has_the_list_of(&self, others: &Self) -> bool {
        self.list == others.list && self.protected == others.protected
    }

    /// Whether these say the same as `before`, what the item had until Windows replaced its file. It writes the list anew
    /// then, in an order of its own, and some versions of it add each inherited entry once more as one of the item's own.
    #[must_use]
    pub fn say_the_same_as(&self, before: &Self) -> bool {
        if self.protected != before.protected {
            return false;
        }
        let (Some(now), Some(before)) = (&self.entries, &before.entries) else {
            return self.entries.is_none() && before.entries.is_none();
        };
        let count = |all: &[Entry], one: &Entry| all.iter().filter(|other| *other == one).count();
        let as_inherited = |entry: &Entry| Entry {
            inherited: true,
            ..entry.clone()
        };
        // How often one may be there now: as often as before, or once more for each that it repeats.
        let holds = |one: &Entry| {
            let (had, has) = (count(before, one), count(now, one));
            has == had || (!one.inherited && has == had + count(before, &as_inherited(one)))
        };
        before.iter().chain(now).all(holds)
    }
}

/// Why rights weren't written.
#[derive(Debug)]
pub enum RightsError {
    /// They are others than those that were shown: someone else has changed them.
    Changed,
    /// Windows said yes, and they are what they were: some network drives keep none.
    Ignored,
    /// Windows wouldn't.
    Windows(io::Error),
}

impl From<io::Error> for RightsError {
    fn from(error: io::Error) -> Self {
        Self::Windows(error)
    }
}

/// Who may do what with the item at `path`, not with what it leads to.
///
/// # Errors
///
/// When there is no such item, or this user may not even see its rights.
pub fn rights(path: &Path) -> io::Result<Rights> {
    let Kept { owner, list, protected } = read(&open(path, READ_CONTROL)?)?;
    let may_change = match open(path, WRITE_DAC) {
        Ok(_) => true,
        // Anything else, such as a file that is in use, may be over by the time they are written.
        Err(error) => !is_denied(&error),
    };
    Ok(Rights {
        owner,
        entries: list.as_deref().map(|list| {
            let all = entries_of(list).into_iter().map(|(entry, _)| entry);
            // Some programs leave the sign that an entry comes from above where nothing does.
            all.map(|entry| if protected { entry.into_own() } else { entry })
                .collect()
        }),
        protected,
        may_change,
        list,
    })
}

/// Writes `entries` as the list of the item at `path`, whose rights were `before`. Those from folders above stay as they
/// are, and so does whether there are any. Where the item is a folder, Windows gives what is in it its share, which takes
/// as long as there is much in it.
///
/// # Errors
///
/// When the rights are others than `before` by now, and nothing is written then; or when Windows won't.
pub fn write_entries(path: &Path, before: &Rights, entries: &[Entry]) -> Result<(), RightsError> {
    write_rights(path, before, entries, before.protected)
}

/// [`write_entries`], and whether the item is `protected` from what the folders above give.
///
/// Where it wasn't and is to be, all that came from above stays as entries of its own, so that nobody has more or less
/// than before. Where it was and isn't to be any more, Windows adds what comes from above to `entries`.
///
/// # Errors
///
/// As [`write_entries`].
pub fn write_rights(path: &Path, before: &Rights, entries: &[Entry], protected: bool) -> Result<(), RightsError> {
    let file = open(path, READ_CONTROL | WRITE_DAC)?;
    let now = read(&file)?;
    if now.list != before.list || now.protected != before.protected {
        return Err(RightsError::Changed);
    }
    write_over(path, &file, before, entries, protected)?;
    match read(&file) {
        Ok(now) if came_to_nothing(before, entries, protected, &now) => Err(RightsError::Ignored),
        _ => Ok(()),
    }
}

/// Whether an item that had the rights `before` has them still, and was to have others: the `entries`, and nothing from
/// above where it is to be `protected`.
fn came_to_nothing(before: &Rights, entries: &[Entry], protected: bool, now: &Kept) -> bool {
    let others = protected != before.protected || before.entries.as_deref() != Some(entries);
    others && now.protected == before.protected && now.list == before.list
}

/// [`write_rights`] of the item that is open as `file`, once it is known to have the rights `before`.
///
/// # Errors
///
/// When Windows won't.
fn write_over(path: &Path, file: &File, before: &Rights, entries: &[Entry], protected: bool) -> io::Result<()> {
    let access = READ_CONTROL | WRITE_DAC;
    let listed = |stays: bool| {
        let list = list_of(before.list.as_deref(), entries, stays);
        list.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
    };
    if protected {
        // Said again where it was already: Windows calls a list protected, too, that only looks like one.
        return put(file, &listed(false)?, PROTECTED_DACL_SECURITY_INFORMATION);
    }
    // Nothing comes from above into a list that was protected, whatever its entries say of themselves.
    let list = listed(!before.protected)?;
    let from_above = if before.protected {
        UNPROTECTED_DACL_SECURITY_INFORMATION
    } else {
        // Nothing is said of it: that stays.
        OBJECT_SECURITY_INFORMATION(0)
    };
    if open_exactly(path, access | FILE_READ_ATTRIBUTES).is_ok() || !is_file(path) {
        return put(file, &list, from_above);
    }
    // Windows would take the file for a folder, and have it inherit what is meant for folders alone. So this user gets to
    // see it first, beside the entries it is to have, and nothing comes from above until they do.
    let mine = Entry {
        who: user()?,
        verdict: Verdict::Allow,
        mask: access.0 | FILE_READ_ATTRIBUTES.0,
        reach: Reach::default(),
        inherited: false,
        raw: None,
    };
    let seen = with_first(&mine, &listed(false)?).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    put(file, &seen, PROTECTED_DACL_SECURITY_INFORMATION)?;
    let written = open_exactly(path, access | FILE_READ_ATTRIBUTES)
        .and_then(|file| put(&file, &list, UNPROTECTED_DACL_SECURITY_INFORMATION));
    if written.is_err()
        && let Some(old) = &before.list
    {
        // What it had, with nothing more from above: that would be wrong here.
        put(file, old, PROTECTED_DACL_SECURITY_INFORMATION).ok();
    }
    written
}

/// Who runs this app.
///
/// # Errors
///
/// When Windows won't say.
fn user() -> io::Result<Sid> {
    let sid = glint_win::security::user_sid().map_err(io::Error::other)?;
    Sid::parse(&sid).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Writes `list` to what is open as `file`, with `WRITE_DAC`, and says `from_above` what the folders above have to do with
/// it.
///
/// # Errors
///
/// When it is no list, or Windows won't.
fn put(file: &File, list: &[u8], from_above: OBJECT_SECURITY_INFORMATION) -> io::Result<()> {
    // Windows wants it where a number of four bytes could begin.
    let mut aligned = vec![0u32; list.len().div_ceil(4)];
    for (to, from) in aligned.iter_mut().zip(list.chunks(4)) {
        let mut unit = [0; 4];
        for (to, from) in unit.iter_mut().zip(from) {
            *to = *from;
        }
        *to = u32::from_ne_bytes(unit);
    }
    let list: *const ACL = aligned.as_ptr().cast();
    // SAFETY: `list` is as long as it says itself and outlives the calls, and the handle is open.
    unsafe {
        if !IsValidAcl(list).as_bool() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        SetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | from_above,
            None,
            None,
            Some(list),
            None,
        )
    }
    .ok()
    .map_err(crate::com::os_error)
}

/// Gives the item at `path` to `owner`.
///
/// # Errors
///
/// When Windows won't: only an administrator may take what is another's, or give away what is their own.
pub fn set_owner(path: &Path, owner: &Sid) -> io::Result<()> {
    own(&open(path, WRITE_OWNER)?, owner)
}

/// [`set_owner`] of the item that is open as `file`, with `WRITE_OWNER`.
///
/// # Errors
///
/// When Windows won't.
pub(crate) fn own(file: &File, owner: &Sid) -> io::Result<()> {
    let mut sid = owner.bytes().ok_or(io::ErrorKind::InvalidInput)?;
    // SAFETY: the handle is open, and the SID is whole and outlives the call.
    unsafe {
        SetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(PSID(sid.as_mut_ptr().cast())),
            None,
            None,
            None,
        )
    }
    .ok()
    .map_err(crate::com::os_error)
}

/// The item at `path` itself, opened for its rights alone. Nothing of it is read or downloaded.
///
/// As `CreateFileW`, this asks for a bit more than `access`, by which Windows finds the folder above and with it what is
/// inherited. An owner without any rights hasn't got all of that. They get the item with what tells Windows whether it is
/// a folder ([`write_rights`]), and without that too if need be: they can still give themselves some.
///
/// # Errors
///
/// When there is no such item, or this user may not.
pub(crate) fn open(path: &Path, access: FILE_ACCESS_RIGHTS) -> io::Result<File> {
    let wishes = [
        access | FILE_READ_ATTRIBUTES | FILE_ACCESS_RIGHTS(SYNCHRONIZE),
        access | FILE_READ_ATTRIBUTES,
    ];
    for wish in wishes {
        match open_exactly(path, wish) {
            Err(error) if is_denied(&error) => {}
            opened => return opened,
        }
    }
    open_exactly(path, access)
}

/// Whether Windows says that this user may not.
fn is_denied(error: &io::Error) -> bool {
    error.raw_os_error() == i32::try_from(ERROR_ACCESS_DENIED.0).ok()
}

/// [`open`] with `access` and nothing more.
///
/// # Errors
///
/// As [`open`].
fn open_exactly(path: &Path, access: FILE_ACCESS_RIGHTS) -> io::Result<File> {
    open_as(path, access, FILE_OPEN_FOR_BACKUP_INTENT)
}

/// Whether the item at `path` is a file, where nothing of it can be read but its rights.
fn is_file(path: &Path) -> bool {
    open_as(path, READ_CONTROL, FILE_NON_DIRECTORY_FILE).is_ok()
}

/// [`open_exactly`], the `way` that is said.
///
/// # Errors
///
/// As [`open`], or when it can't be opened that way.
fn open_as(path: &Path, access: FILE_ACCESS_RIGHTS, way: NTCREATEFILE_CREATE_OPTIONS) -> io::Result<File> {
    let mut units = object_path(path)?;
    let bytes = u16::try_from(units.len() * 2).map_err(|_| io::ErrorKind::InvalidFilename)?;
    let name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(units.as_mut_ptr()),
    };
    let object = OBJECT_ATTRIBUTES {
        Length: u32::try_from(size_of::<OBJECT_ATTRIBUTES>()).unwrap_or(0),
        ObjectName: &raw const name,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut opened = HANDLE::default();
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: the name and what points to it outlive the call, which writes to locals.
    let answer = unsafe {
        NtOpenFile(
            &raw mut opened,
            access.0,
            &raw const object,
            &raw mut status,
            (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0,
            (way | FILE_OPEN_REPARSE_POINT | FILE_OPEN_NO_RECALL).0,
        )
    };
    if answer.is_err() {
        // SAFETY: it only looks the number up.
        let code = unsafe { RtlNtStatusToDosError(answer) };
        return Err(io::Error::from_raw_os_error(code.cast_signed()));
    }
    // SAFETY: it was opened just now, and nothing else owns it.
    Ok(unsafe { File::from_raw_handle(opened.0) })
}

/// `path` as Windows' kernel names it, such as `\??\C:\a.txt`.
///
/// # Errors
///
/// When `path` is empty.
fn object_path(path: &Path) -> io::Result<Vec<u16>> {
    let whole: Vec<u16> = absolute(path)?.as_os_str().encode_wide().collect();
    let after = |prefix: &str| {
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        whole.strip_prefix(prefix.as_slice())
    };
    let (start, rest) = match (after(r"\\?\").or_else(|| after(r"\\.\")), after(r"\\")) {
        (Some(rest), _) => (r"\??\", rest),
        (None, Some(rest)) => (r"\??\UNC\", rest),
        (None, None) => (r"\??\", whole.as_slice()),
    };
    Ok(start.encode_utf16().chain(rest.iter().copied()).collect())
}

/// What Windows keeps of an item's rights.
struct Kept {
    owner: Option<Sid>,
    list: Option<Vec<u8>>,
    /// Whether nothing comes from the folders above.
    protected: bool,
}

/// What Windows keeps for what is open as `file`.
///
/// # Errors
///
/// When Windows won't say.
fn read(file: &File) -> io::Result<Kept> {
    /// What Windows gave, let go of in the end.
    struct Given(PSECURITY_DESCRIPTOR);
    impl Drop for Given {
        fn drop(&mut self) {
            // SAFETY: Windows leaves it to the caller to free, and this is the one time.
            unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
        }
    }
    let mut owner = PSID::default();
    let mut list: *mut ACL = std::ptr::null_mut();
    let mut whole = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open, and the call writes to locals.
    unsafe {
        GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            Some(&raw mut list),
            None,
            Some(&raw mut whole),
        )
    }
    .ok()
    .map_err(crate::com::os_error)?;
    let _given = Given(whole);
    let (mut control, mut revision) = (0, 0);
    // SAFETY: `whole` is what Windows gave and is held, and the call writes to locals.
    unsafe { GetSecurityDescriptorControl(whole, &raw mut control, &raw mut revision) }
        .map_err(crate::com::os_error)?;
    let protected = control & SE_DACL_PROTECTED.0 != 0;
    // SAFETY: both point into `whole`, which is held, or nowhere. A SID says how many numbers it has, and a list how long
    // it is, and Windows gives only whole ones.
    unsafe {
        let owner = (!owner.is_invalid()).then(|| {
            let bytes: *const u8 = owner.0.cast();
            let numbers = usize::from(*bytes.add(1));
            std::slice::from_raw_parts(bytes, 8 + 4 * numbers)
        });
        // None for an item without a list, where the pointer is null.
        let list = list
            .as_ref()
            .map(|head| std::slice::from_raw_parts(list.cast::<u8>(), usize::from(head.AclSize)).to_vec());
        Ok(Kept {
            owner: owner.and_then(Sid::read),
            list,
            protected,
        })
    }
}

/// The kinds of entries that say nothing but whom they are for and what.
const ALLOWED: u8 = 0;
const DENIED: u8 = 1;
/// Those that have a condition after that.
const ALLOWED_IF: u8 = 9;
const DENIED_IF: u8 = 10;
/// Those that deny, with the ones that are for a part of an object.
const DENYING: [u8; 4] = [DENIED, 6, DENIED_IF, 12];
/// The bytes of a list before its entries, and of an entry before its account.
const LIST_HEAD: usize = 8;
const ENTRY_HEAD: usize = 8;

/// The entries of a `list` as Windows keeps it, each with its bytes.
fn entries_of(list: &[u8]) -> Vec<(Entry, &[u8])> {
    let count = match list {
        [_, _, _, _, low, high, ..] => u16::from_le_bytes([*low, *high]),
        _ => 0,
    };
    let mut rest = list.get(LIST_HEAD..).unwrap_or_default();
    let mut found = Vec::new();
    for _ in 0..count {
        let &[_, _, low, high, ..] = rest else { break };
        let size = usize::from(u16::from_le_bytes([low, high]));
        if size < 4 {
            break;
        }
        let Some((bytes, after)) = rest.split_at_checked(size) else {
            break;
        };
        found.push((entry_of(bytes), bytes));
        rest = after;
    }
    found
}

fn entry_of(bytes: &[u8]) -> Entry {
    let (kind, flags) = match bytes {
        [kind, flags, ..] => (*kind, u32::from(*flags)),
        _ => (u8::MAX, 0),
    };
    let known = [ALLOWED, DENIED, ALLOWED_IF, DENIED_IF].contains(&kind);
    let mask = bytes
        .get(4..ENTRY_HEAD)
        .and_then(|mask| mask.try_into().ok())
        .map_or(0, u32::from_le_bytes);
    let who = bytes.get(ENTRY_HEAD..).filter(|_| known).and_then(Sid::read);
    let plain = who.is_some() && matches!(kind, ALLOWED | DENIED);
    Entry {
        who: who.unwrap_or_else(Sid::nobody),
        verdict: if DENYING.contains(&kind) {
            Verdict::Deny
        } else {
            Verdict::Allow
        },
        mask: for_files(mask),
        reach: Reach {
            folders: flags & CONTAINER_INHERIT_ACE.0 != 0,
            files: flags & OBJECT_INHERIT_ACE.0 != 0,
            only_below: flags & INHERIT_ONLY_ACE.0 != 0,
            one_level: flags & NO_PROPAGATE_INHERIT_ACE.0 != 0,
        },
        inherited: flags & INHERITED_ACE.0 != 0,
        raw: (!plain).then(|| bytes.to_vec()),
    }
}

/// `mask` with the rights every kind of object has as those of files.
fn for_files(mask: u32) -> u32 {
    /// `GENERIC_READ` and so on, each with what it means for a file.
    const GENERIC: [(u32, u32); 4] = [
        (0x8000_0000, 0x0012_0089),
        (0x4000_0000, 0x0012_0116),
        (0x2000_0000, 0x0012_00A0),
        (0x1000_0000, mask::FULL),
    ];
    let plain = mask & 0x0FFF_FFFF;
    GENERIC
        .into_iter()
        .filter(|(generic, _)| mask & generic != 0)
        .fold(plain, |sum, (_, rights)| sum | rights)
}

/// The list of `entries` as Windows keeps it, `before` being the one there was: what denies, what allows, and what came
/// from folders above, which is that of `before` where it `stays`. Where it doesn't, all there is counts as the item's
/// own. None where they don't fit in one.
fn list_of(before: Option<&[u8]>, entries: &[Entry], stays: bool) -> Option<Vec<u8>> {
    let known: Vec<(Entry, Vec<u8>)> = entries_of(before.unwrap_or_default())
        .into_iter()
        .map(|(entry, bytes)| {
            if stays {
                (entry, bytes.to_vec())
            } else {
                (entry.into_own(), own_bytes(bytes.to_vec()))
            }
        })
        .collect();
    let entries: Vec<Entry> = if stays {
        entries.iter().filter(|entry| !entry.inherited).cloned().collect()
    } else {
        entries.iter().cloned().map(Entry::into_own).collect()
    };
    let mut own: Vec<&(Entry, Vec<u8>)> = known.iter().filter(|(entry, _)| !entry.inherited).collect();
    let (mut denying, mut allowing) = (Vec::new(), Vec::new());
    for entry in &entries {
        let bytes = if let Some(raw) = &entry.raw {
            raw.clone()
        } else if entry.mask == 0 {
            continue;
        } else if let Some(at) = own.iter().position(|(same, _)| same == entry) {
            own.remove(at).1.clone()
        } else {
            bytes_of(entry)?
        };
        match entry.verdict {
            Verdict::Deny => denying.push(bytes),
            Verdict::Allow => allowing.push(bytes),
        }
    }
    let inherited = known.iter().filter(|(entry, _)| entry.inherited);
    let all: Vec<Vec<u8>> = denying
        .into_iter()
        .chain(allowing)
        .chain(inherited.map(|(_, bytes)| bytes.clone()))
        .collect();
    let size = all.iter().map(Vec::len).sum::<usize>().checked_add(LIST_HEAD)?;
    // The entries of some kinds need a higher revision than the usual one.
    let revision = before
        .and_then(|list| list.first())
        .map_or(2, |revision| (*revision).max(2));
    let mut list = vec![revision, 0];
    list.extend(u16::try_from(size).ok()?.to_le_bytes());
    list.extend(u16::try_from(all.len()).ok()?.to_le_bytes());
    list.extend([0, 0]);
    list.extend(all.into_iter().flatten());
    Some(list)
}

/// `list` with `first` before all its entries, which go by the order they are in.
fn with_first(first: &Entry, list: &[u8]) -> Option<Vec<u8>> {
    let first = bytes_of(first)?;
    let (head, rest) = list.split_at_checked(LIST_HEAD)?;
    let &[revision, pad, _, _, low, high, ..] = head else {
        return None;
    };
    let size = u16::try_from(list.len() + first.len()).ok()?;
    let count = u16::from_le_bytes([low, high]).checked_add(1)?;
    let mut all = vec![revision, pad];
    all.extend(size.to_le_bytes());
    all.extend(count.to_le_bytes());
    all.extend([0, 0]);
    all.extend(first);
    all.extend(rest);
    Some(all)
}

/// An entry as Windows keeps it.
fn bytes_of(entry: &Entry) -> Option<Vec<u8>> {
    let who = entry.who.bytes()?;
    let flags = [
        (entry.reach.files, OBJECT_INHERIT_ACE),
        (entry.reach.folders, CONTAINER_INHERIT_ACE),
        (entry.reach.one_level, NO_PROPAGATE_INHERIT_ACE),
        (entry.reach.only_below, INHERIT_ONLY_ACE),
    ];
    let flags = flags
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |sum, (_, flag)| sum | flag.0);
    let (kind, mask) = match entry.verdict {
        // Every opening asks for this one too. What denies doesn't have it, and may have been turned around.
        Verdict::Allow => (ALLOWED, entry.mask | SYNCHRONIZE),
        Verdict::Deny if holds(entry.mask, mask::FULL) => (DENIED, entry.mask),
        Verdict::Deny => (DENIED, entry.mask & !SYNCHRONIZE),
    };
    let mut bytes = vec![kind, u8::try_from(flags).ok()?];
    bytes.extend(u16::try_from(ENTRY_HEAD + who.len()).ok()?.to_le_bytes());
    bytes.extend(mask.to_le_bytes());
    bytes.extend(who);
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::{Entry, Kept, Reach, Rights, Verdict, came_to_nothing};
    use crate::Sid;

    /// What Windows gives back decides, and only where something else was asked for.
    #[test]
    fn a_drive_that_keeps_no_rights_is_found_out() {
        let entry = |mask| Entry {
            who: Sid::parse("S-1-5-32-545").expect("a SID"),
            verdict: Verdict::Allow,
            mask,
            reach: Reach::default(),
            inherited: false,
            raw: None,
        };
        let kept = |list: &[u8], protected| Kept {
            owner: None,
            list: Some(list.to_vec()),
            protected,
        };
        let before = Rights {
            entries: Some(vec![entry(1)]),
            list: Some(vec![1]),
            ..Rights::default()
        };
        let same = kept(&[1], false);
        assert!(came_to_nothing(&before, &[entry(2)], false, &same), "another entry");
        assert!(came_to_nothing(&before, &[entry(1)], true, &same), "the switch");
        assert!(
            !came_to_nothing(&before, &[entry(1)], false, &same),
            "nothing was asked for"
        );
        assert!(!came_to_nothing(&before, &[entry(2)], false, &kept(&[2], false)));
        assert!(!came_to_nothing(&before, &[entry(1)], true, &kept(&[1], true)));
    }
}
