//! Users and groups, as Windows numbers and names them.

use crate::com::{display, in_sta, os_error};
use std::fmt::{self, Write as _};
use std::io;
use windows::Win32::Foundation::HWND;
use windows::Win32::Networking::ActiveDirectory::{
    CFSTR_DSOP_DS_SELECTION_LIST, CLSID_DsObjectPicker, DS_SELECTION_LIST, DSOP_DOWNLEVEL_FILTER_ALL_WELLKNOWN_SIDS,
    DSOP_DOWNLEVEL_FILTER_GLOBAL_GROUPS, DSOP_DOWNLEVEL_FILTER_LOCAL_GROUPS, DSOP_DOWNLEVEL_FILTER_USERS,
    DSOP_FILTER_BUILTIN_GROUPS, DSOP_FILTER_DOMAIN_LOCAL_GROUPS_SE, DSOP_FILTER_FLAGS, DSOP_FILTER_GLOBAL_GROUPS_SE,
    DSOP_FILTER_UNIVERSAL_GROUPS_SE, DSOP_FILTER_USERS, DSOP_FILTER_WELL_KNOWN_PRINCIPALS, DSOP_INIT_INFO,
    DSOP_SCOPE_FLAG_STARTING_SCOPE, DSOP_SCOPE_INIT_INFO, DSOP_SCOPE_TYPE_DOWNLEVEL_JOINED_DOMAIN,
    DSOP_SCOPE_TYPE_ENTERPRISE_DOMAIN, DSOP_SCOPE_TYPE_GLOBAL_CATALOG, DSOP_SCOPE_TYPE_TARGET_COMPUTER,
    DSOP_SCOPE_TYPE_UPLEVEL_JOINED_DOMAIN, DSOP_UPLEVEL_FILTER_FLAGS, IDsObjectPicker,
};
use windows::Win32::Security::{
    LookupAccountNameW, LookupAccountSidW, PSID, SID_NAME_USE, SidTypeAlias, SidTypeGroup, SidTypeUser,
    SidTypeWellKnownGroup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{ReleaseStgMedium, SafeArrayAccessData, SafeArrayGetDim, SafeArrayUnaccessData};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_ARRAY, VT_UI1};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// The bytes before the numbers of a SID: its revision, how many numbers there are, and the authority.
const HEAD: usize = 8;
/// The most numbers a SID has.
const MOST: usize = 15;

/// The number of an account, as Windows writes it, such as `S-1-5-18`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sid(String);

impl Sid {
    /// `text` as a SID, if it is one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let sid = Self(text.to_owned());
        sid.bytes()
            .is_some_and(|bytes| Self::read(&bytes).as_ref() == Some(&sid))
            .then_some(sid)
    }

    /// The one Windows has for nobody.
    pub(crate) fn nobody() -> Self {
        Self("S-1-0-0".to_owned())
    }

    /// As Windows writes it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The one that `bytes` begin with, as Windows keeps it.
    pub(crate) fn read(bytes: &[u8]) -> Option<Self> {
        let (&[1, count, ref authority @ ..], rest) = bytes.split_first_chunk::<HEAD>()? else {
            return None;
        };
        let count = usize::from(count);
        let numbers = rest.get(..count.checked_mul(4)?).filter(|_| count <= MOST)?;
        let authority = authority.iter().fold(0u64, |sum, byte| (sum << 8) | u64::from(*byte));
        let mut text = if u32::try_from(authority).is_ok() {
            format!("S-1-{authority}")
        } else {
            format!("S-1-0x{authority:012X}")
        };
        for number in numbers.as_chunks::<4>().0 {
            let number = u32::from_le_bytes(*number);
            write!(text, "-{number}").ok()?;
        }
        Some(Self(text))
    }

    /// It as Windows keeps it.
    pub(crate) fn bytes(&self) -> Option<Vec<u8>> {
        let mut parts = self.0.strip_prefix("S-1-")?.split('-');
        let authority = parts.next()?;
        let authority = match authority.strip_prefix("0x") {
            Some(digits) => u64::from_str_radix(digits, 16).ok()?,
            None => authority.parse().ok()?,
        };
        let numbers = parts.map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?;
        let count = u8::try_from(numbers.len()).ok().filter(|_| numbers.len() <= MOST)?;
        let mut bytes = vec![1, count];
        let [high, higher, authority @ ..] = authority.to_be_bytes();
        if (high, higher) != (0, 0) {
            return None;
        }
        bytes.extend(authority);
        bytes.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
        Some(bytes)
    }
}

impl fmt::Display for Sid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What an account is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    /// One person's.
    User,
    /// A group's, or one Windows has for everyone of a kind.
    Group,
    /// Nobody knows: it may have been deleted.
    Unknown,
}

/// An account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Its number.
    pub sid: Sid,
    /// Its name. The number, where it has none.
    pub name: String,
    /// The computer or the domain it is known on. May be empty.
    pub domain: String,
    /// What it is.
    pub kind: AccountKind,
}

/// The account with the number `sid`. This may ask another computer, which takes a while.
#[must_use]
pub fn account(sid: &Sid) -> Account {
    named(sid).unwrap_or_else(|| Account {
        sid: sid.clone(),
        name: sid.to_string(),
        domain: String::new(),
        kind: AccountKind::Unknown,
    })
}

fn named(sid: &Sid) -> Option<Account> {
    let mut bytes = sid.bytes()?;
    let id = PSID(bytes.as_mut_ptr().cast());
    let (mut name_units, mut domain_units) = (0u32, 0u32);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: `id` points to a whole SID that outlives the calls. Without room for the texts the call only says how much
    // they need, and fails.
    let _ = unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            id,
            None,
            &raw mut name_units,
            None,
            &raw mut domain_units,
            &raw mut kind,
        )
    };
    let mut name = vec![0u16; usize::try_from(name_units).ok()?];
    let mut domain = vec![0u16; usize::try_from(domain_units).ok()?];
    // SAFETY: as above, and each text goes with the room there is for it.
    unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            id,
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut name_units,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_units,
            &raw mut kind,
        )
    }
    .ok()?;
    let text = |units: &[u16]| display(units.split(|unit| *unit == 0).next().unwrap_or_default());
    let name = text(&name);
    (!name.is_empty()).then(|| Account {
        sid: sid.clone(),
        name,
        domain: text(&domain),
        kind: if kind == SidTypeUser {
            AccountKind::User
        } else if [SidTypeGroup, SidTypeAlias, SidTypeWellKnownGroup].contains(&kind) {
            AccountKind::Group
        } else {
            AccountKind::Unknown
        },
    })
}

/// Has the user pick an account in Windows' own window, over the window `owner`. None where they pick none. Answers once
/// that window is closed.
///
/// # Errors
///
/// When Windows can't show it, or an account is picked that has no number.
pub fn pick_account(owner: isize) -> io::Result<Option<Sid>> {
    in_sta(|| {
        let dialog = picker()?;
        // SAFETY: the picker is set up, and shows its window over `owner` or over none.
        match unsafe { dialog.InvokeDialog(HWND(std::ptr::with_exposed_provenance_mut(owner.cast_unsigned()))) } {
            Ok(picked) => picked_sid(&picked).map(Some),
            // Cancelled: that is no error, and there is nothing to give.
            Err(error) if error.code().is_ok() => Ok(None),
            Err(error) => Err(os_error(error)),
        }
    })
}

/// Windows' window, set up to pick one user or group of this computer or its domain.
///
/// # Errors
///
/// When Windows hasn't got one.
pub(crate) fn picker() -> io::Result<IDsObjectPicker> {
    /// The kinds of accounts of a computer that isn't in a domain, and of one that is.
    const LOCAL: u32 = DSOP_DOWNLEVEL_FILTER_USERS
        | DSOP_DOWNLEVEL_FILTER_LOCAL_GROUPS
        | DSOP_DOWNLEVEL_FILTER_GLOBAL_GROUPS
        | DSOP_DOWNLEVEL_FILTER_ALL_WELLKNOWN_SIDS;
    const DOMAIN: u32 = DSOP_FILTER_USERS
        | DSOP_FILTER_BUILTIN_GROUPS
        | DSOP_FILTER_WELL_KNOWN_PRINCIPALS
        | DSOP_FILTER_UNIVERSAL_GROUPS_SE
        | DSOP_FILTER_GLOBAL_GROUPS_SE
        | DSOP_FILTER_DOMAIN_LOCAL_GROUPS_SE;
    let size = |of: usize| u32::try_from(of).unwrap_or(0);
    let scope = |kinds, flags| DSOP_SCOPE_INIT_INFO {
        cbSize: size(size_of::<DSOP_SCOPE_INIT_INFO>()),
        flType: kinds,
        flScope: flags,
        FilterFlags: DSOP_FILTER_FLAGS {
            Uplevel: DSOP_UPLEVEL_FILTER_FLAGS {
                flBothModes: DOMAIN,
                ..Default::default()
            },
            flDownlevel: LOCAL,
        },
        ..Default::default()
    };
    let mut scopes = [
        scope(DSOP_SCOPE_TYPE_TARGET_COMPUTER, DSOP_SCOPE_FLAG_STARTING_SCOPE),
        scope(
            DSOP_SCOPE_TYPE_UPLEVEL_JOINED_DOMAIN
                | DSOP_SCOPE_TYPE_DOWNLEVEL_JOINED_DOMAIN
                | DSOP_SCOPE_TYPE_ENTERPRISE_DOMAIN
                | DSOP_SCOPE_TYPE_GLOBAL_CATALOG,
            0,
        ),
    ];
    let wanted = [w!("objectSid")];
    let mut setup = DSOP_INIT_INFO {
        cbSize: size(size_of::<DSOP_INIT_INFO>()),
        cDsScopeInfos: size(scopes.len()),
        aDsScopeInfos: scopes.as_mut_ptr(),
        cAttributesToFetch: size(wanted.len()),
        apwzAttributeNames: wanted.as_ptr(),
        ..Default::default()
    };
    // SAFETY: this thread is in an apartment, and all that `setup` points to outlives the call, which copies it.
    unsafe {
        let picker: IDsObjectPicker =
            CoCreateInstance(&CLSID_DsObjectPicker, None, CLSCTX_INPROC_SERVER).map_err(os_error)?;
        picker.Initialize(&raw mut setup).map_err(os_error)?;
        Ok(picker)
    }
}

/// The number of the account that was picked.
///
/// # Errors
///
/// When no number is found.
fn picked_sid(picked: &IDataObject) -> io::Result<Sid> {
    /// What was given, let go of in the end.
    struct Given(STGMEDIUM);
    impl Drop for Given {
        fn drop(&mut self) {
            // SAFETY: it was given to the caller, who lets go of it this one time.
            unsafe { ReleaseStgMedium(&raw mut self.0) };
        }
    }
    let nothing = || io::Error::from(io::ErrorKind::InvalidData);
    // SAFETY: the name ends in a zero. What is given is a list with as many selections as it says, whose texts end in a
    // zero and whose attributes are as many as were asked for. It stays until `_given` goes, and the lock until then too.
    unsafe {
        let format = FORMATETC {
            cfFormat: u16::try_from(RegisterClipboardFormatW(CFSTR_DSOP_DS_SELECTION_LIST)).map_err(|_| nothing())?,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
        };
        let given = Given(picked.GetData(&raw const format).map_err(os_error)?);
        let memory = given.0.u.hGlobal;
        let list: *const DS_SELECTION_LIST = GlobalLock(memory).cast();
        if list.is_null() {
            return Err(nothing());
        }
        let found = ((*list).cItems > 0).then(|| {
            let one = (*list).aDsSelection[0];
            let fetched = one.pvarFetchedAttributes;
            let sid = (!fetched.is_null() && (*list).cFetchedAttributes > 0).then(|| in_variant(&*fetched));
            sid.flatten().or_else(|| in_path(&taken_text(one.pwzADsPath)))
        });
        let _ = GlobalUnlock(memory);
        found.flatten().ok_or_else(nothing)
    }
}

/// The text at `text`, which stays whose it is.
///
/// # Safety
///
/// `text` is null or ends in a zero.
unsafe fn taken_text(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: it isn't null and ends in a zero, as the caller says.
    display(unsafe { text.as_wide() })
}

/// The number that `value` holds as bytes.
fn in_variant(value: &VARIANT) -> Option<Sid> {
    // SAFETY: the type says which part of the union is there, and the bytes are read while the array is held, as many as
    // it says there are.
    unsafe {
        let held = &value.Anonymous.Anonymous;
        if held.vt != VARENUM(VT_ARRAY.0 | VT_UI1.0) {
            return None;
        }
        let array = held.Anonymous.parray;
        if array.is_null() || SafeArrayGetDim(array) != 1 {
            return None;
        }
        let count = usize::try_from((*array).rgsabound[0].cElements).ok()?;
        let mut bytes = std::ptr::null_mut();
        SafeArrayAccessData(array, &raw mut bytes).ok()?;
        let sid = Sid::read(std::slice::from_raw_parts(bytes.cast::<u8>(), count));
        SafeArrayUnaccessData(array).ok()?;
        sid
    }
}

/// The number of the account at `path`, such as `WinNT://WORKGROUP/PC/name`.
pub(crate) fn in_path(path: &str) -> Option<Sid> {
    let mut names = path.strip_prefix("WinNT://")?.rsplit('/');
    let name = names.next()?;
    let whole = match names.next() {
        Some(domain) if !domain.is_empty() => format!("{domain}\\{name}"),
        _ => name.to_owned(),
    };
    // Windows knows its own groups by their name alone.
    numbered(&whole).or_else(|| numbered(name))
}

/// The number of the account called `name`.
fn numbered(name: &str) -> Option<Sid> {
    let name = HSTRING::from(name);
    let (mut size, mut units) = (0u32, 0u32);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: the name ends in a zero. Without room the call only says how much it needs, and fails.
    let _ = unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            &name,
            None,
            &raw mut size,
            None,
            &raw mut units,
            &raw mut kind,
        )
    };
    let mut sid = vec![0u8; usize::try_from(size).ok()?];
    let mut domain = vec![0u16; usize::try_from(units).ok()?];
    // SAFETY: as above, and both go with the room there is.
    unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            &name,
            Some(PSID(sid.as_mut_ptr().cast())),
            &raw mut size,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut units,
            &raw mut kind,
        )
    }
    .ok()?;
    Sid::read(&sid)
}
