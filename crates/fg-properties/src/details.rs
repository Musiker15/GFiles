//! What Windows knows of a file beyond its name and size, as Files' page "Details" lists it, and how to change it.

mod list;

use crate::com::{in_sta, os_error, taken};
use crate::overview::ONLINE_ONLY;
use list::{LIST, Use};
use std::io;
use std::os::windows::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, PROPERTYKEY, S_OK};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::Com::StructuredStorage::{
    InitPropVariantFromStringAsVector, PROPVARIANT, PropVariantToStringAlloc,
};
use windows::Win32::System::Variant::{VT_BSTR, VT_LPWSTR, VT_VECTOR};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GETPROPERTYSTOREFLAGS, GPS_BESTEFFORT, GPS_READWRITE, IPropertyDescription, IPropertyStore,
    IPropertyStoreCapabilities, PDFF_NOAUTOREADINGORDER, PDTF_MULTIPLEVALUES, PSCoerceToCanonicalValue,
    PSFormatForDisplayAlloc, PSGetPropertyDescription, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName,
};
use windows::core::{HSTRING, Interface as _};

/// Whether a file is kept in the cloud, and what of it is here.
const PLACEHOLDER: &str = "System.FilePlaceholderStatus";
/// The bit of it that says it is (`PS_CLOUDFILE_PLACEHOLDER`).
const IN_THE_CLOUD: u32 = 8;

/// A part of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    General,
    Description,
    Media,
    Audio,
    Image,
    Video,
    Document,
    Storage,
}

/// The part of the page that has the property `name`, and its place on the page.
#[must_use]
pub fn place_of(name: &str) -> Option<(Section, usize)> {
    let at = LIST.iter().position(|(known, ..)| *known == name)?;
    LIST.get(at).map(|&(_, section, _)| (section, at))
}

/// What the files have for a property.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// None of them has it.
    None,
    /// All of them have this.
    One(String),
    /// They differ.
    Several,
}

/// A property of the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    /// Windows' name of it, `System.Title`.
    pub key: &'static str,
    pub section: Section,
    /// What people call it, in Windows' language. Empty where Windows has no name for it.
    pub label: String,
    pub value: Value,
    /// Whether Windows can write it to every one of the files.
    pub editable: bool,
    /// Whether it may have several lines.
    pub lines: bool,
}

/// A property as Windows knows it.
struct Known {
    key: PROPERTYKEY,
    about: IPropertyDescription,
    /// Whether it can be typed, which begins with what is there, to the letter.
    typed: bool,
}

/// The property `name`. None where Windows doesn't know it.
fn known(name: &str) -> Option<Known> {
    let mut key = PROPERTYKEY::default();
    let mut about = std::ptr::null_mut();
    // SAFETY: a name that ends in a zero, and locals that are written to. The object is the caller's, and is taken
    // over once, when there is one.
    unsafe {
        PSGetPropertyKeyFromName(&HSTRING::from(name), &raw mut key).ok()?;
        PSGetPropertyDescription(&raw const key, &IPropertyDescription::IID, &raw mut about).ok()?;
        (!about.is_null()).then(|| Known {
            key,
            about: IPropertyDescription::from_raw(about),
            typed: false,
        })
    }
}

impl Known {
    /// What people call it, or nothing.
    fn label(&self) -> String {
        // SAFETY: a method of a live object, whose text is the caller's.
        unsafe { self.about.GetDisplayName().map(|name| taken(name)) }.unwrap_or_default()
    }

    /// `value` as people read it, or as they typed it. None where there is none.
    fn shown(&self, value: &PROPVARIANT) -> Option<String> {
        let kind = value.vt();
        let is_text = [VT_LPWSTR, VT_BSTR, VT_VECTOR | VT_LPWSTR].contains(&kind);
        // SAFETY: a key and a value that live until the call returns, and a text that is the caller's.
        let text = unsafe {
            if self.typed && is_text {
                // The other way makes one line of several.
                PropVariantToStringAlloc(value).map(|text| taken(text))
            } else {
                PSFormatForDisplayAlloc(&raw const self.key, value, PDFF_NOAUTOREADINGORDER).map(|text| taken(text))
            }
        };
        text.ok().filter(|text| !text.trim().is_empty())
    }

    /// `typed` as a value of its kind; what stands between semicolons is one each, where it has several. No text is no
    /// value.
    ///
    /// # Errors
    ///
    /// When it isn't of its kind.
    fn value(&self, typed: Option<&str>) -> windows::core::Result<PROPVARIANT> {
        let Some(typed) = typed.map(str::trim).filter(|typed| !typed.is_empty()) else {
            return Ok(PROPVARIANT::default());
        };
        // SAFETY: a method of a live object, a text that ends in a zero, and a value that is written to.
        unsafe {
            let several = self.about.GetTypeFlags(PDTF_MULTIPLEVALUES)? == PDTF_MULTIPLEVALUES;
            let mut value = if several {
                InitPropVariantFromStringAsVector(&HSTRING::from(typed))?
            } else {
                PROPVARIANT::from(typed)
            };
            PSCoerceToCanonicalValue(&raw const self.key, &raw mut value)?;
            Ok(value)
        }
    }
}

/// The properties of the file at `path`.
///
/// # Errors
///
/// When there is no such file, or Windows can't open them as `how` says.
fn open(path: &Path, how: GETPROPERTYSTOREFLAGS) -> io::Result<IPropertyStore> {
    // SAFETY: a path that ends in a zero, and no context.
    unsafe { SHGetPropertyStoreFromParsingName(&HSTRING::from(path), None::<&IBindCtx>, how) }.map_err(os_error)
}

/// Opens it to be written. Someone who reads it for a moment, such as Windows for its thumbnail, is waited for, for a second
/// at most.
///
/// # Errors
///
/// Those of [`open`].
fn open_to_write(path: &Path) -> io::Result<IPropertyStore> {
    let held = Some(ERROR_SHARING_VIOLATION.0.cast_signed());
    for _ in 0..10 {
        match open(path, GPS_READWRITE) {
            Err(error) if error.raw_os_error() == held => std::thread::sleep(Duration::from_millis(100)),
            opened => return opened,
        }
    }
    open(path, GPS_READWRITE)
}

/// Whether the contents of the file at `path` are only online. Windows would download them to read its properties.
///
/// # Errors
///
/// When there is no such file.
pub(crate) fn online_only(path: &Path) -> io::Result<bool> {
    Ok(std::fs::metadata(path)?.file_attributes() & ONLINE_ONLY != 0)
}

/// What the files at `paths` have, in the page's order. What they don't have is left out, unless it can be written.
/// Nothing at all where a file is only online. Ends early, with what it has, once `stop` is set.
///
/// # Errors
///
/// When a file isn't there, or can't be read.
pub fn details(paths: &[PathBuf], stop: &AtomicBool) -> io::Result<Vec<Detail>> {
    for path in paths {
        if online_only(path)? {
            return Ok(Vec::new());
        }
    }
    in_sta(|| {
        let mut found: Vec<(Known, Detail)> = LIST
            .iter()
            .filter_map(|(key, section, used)| {
                let mut known = known(key)?;
                known.typed = *used != Use::Shown;
                let detail = Detail {
                    key,
                    section: *section,
                    label: known.label(),
                    value: Value::None,
                    editable: *used != Use::Shown,
                    lines: *used == Use::Lines,
                };
                Some((known, detail))
            })
            .collect();
        for (at, path) in paths.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let store = open(path, GPS_BESTEFFORT)?;
            for (known, detail) in &mut found {
                let value = read(&store, known, detail.key);
                if at == 0 {
                    detail.value = value;
                } else if detail.value != value {
                    detail.value = Value::Several;
                }
            }
            drop(store);
            forbid(path, &mut found);
        }
        let seen = |detail: &Detail| detail.editable || detail.value != Value::None;
        Ok(found.into_iter().map(|(_, detail)| detail).filter(seen).collect())
    })
}

/// What `store` has for `known`, which is `key`.
fn read(store: &IPropertyStore, known: &Known, key: &str) -> Value {
    // SAFETY: a method of a live object, given a key that lives until it returns.
    let Ok(value) = (unsafe { store.GetValue(&raw const known.key) }) else {
        return Value::None;
    };
    // Every file has it, and it says nothing of one that is nowhere else.
    if key == PLACEHOLDER && !u32::try_from(&value).is_ok_and(|state| state & IN_THE_CLOUD != 0) {
        return Value::None;
    }
    known.shown(&value).map_or(Value::None, Value::One)
}

/// Says of what is `found` which of it can't be written to the file at `path`. Only a store that was opened to be
/// written to knows: any other says yes to everything.
fn forbid(path: &Path, found: &mut [(Known, Detail)]) {
    if !found.iter().any(|(_, detail)| detail.editable) {
        return;
    }
    let can = open_to_write(path).and_then(|store| Ok(store.cast::<IPropertyStoreCapabilities>()?));
    for (known, detail) in found {
        // SAFETY: a method of a live object, given a key that lives until it returns.
        let writes = |can: &IPropertyStoreCapabilities| unsafe { can.IsPropertyWritable(&raw const known.key) } == S_OK;
        detail.editable = detail.editable && can.as_ref().is_ok_and(writes);
    }
}

/// Writes `changes` to the file at `path`, all at once: a property's name, and its text, or none to remove it. Gives
/// what couldn't be written. A text that isn't of its property's kind ([`io::ErrorKind::InvalidInput`]) is found before
/// the file is opened, and then nothing is written.
#[must_use]
pub fn write_details(path: &Path, changes: &[(&'static str, Option<String>)]) -> Vec<(&'static str, io::Error)> {
    // An error of Windows' may hold an object of the thread's, so only its number leaves the thread.
    let all = |error: &io::Error| -> Vec<(&'static str, io::Error)> {
        changes.iter().map(|(key, _)| (*key, again(error))).collect()
    };
    match online_only(path) {
        Ok(false) => {}
        Ok(true) => return all(&io::ErrorKind::Unsupported.into()),
        Err(error) => return all(&error),
    }
    let written = in_sta(|| {
        let mut values = Vec::with_capacity(changes.len());
        let mut failed = Vec::new();
        for (key, typed) in changes {
            match known(key).map(|known| (known.value(typed.as_deref()), known.key)) {
                Some((Ok(value), id)) => values.push((*key, id, value)),
                _ => failed.push((*key, io::ErrorKind::InvalidInput.into())),
            }
        }
        if !failed.is_empty() {
            return Ok(failed);
        }
        let store = open_to_write(path)?;
        for (key, id, value) in &values {
            // SAFETY: a method of a live object, given a key and a value that live until it returns.
            if let Err(error) = unsafe { store.SetValue(id, value) } {
                failed.push((*key, os_error(error)));
            }
        }
        if failed.is_empty() {
            // SAFETY: a method of a live object.
            unsafe { store.Commit() }.map_err(os_error)?;
        }
        Ok(failed)
    });
    written.unwrap_or_else(|error| all(&error))
}

/// `error` once more, which can't be cloned.
fn again(error: &io::Error) -> io::Error {
    error
        .raw_os_error()
        .map_or_else(|| error.kind().into(), io::Error::from_raw_os_error)
}

/// What "Remove all properties" removes: what can be written and is there.
#[must_use]
pub fn clearable(details: &[Detail]) -> Vec<&'static str> {
    details
        .iter()
        .filter(|detail| detail.editable && detail.value != Value::None)
        .map(|detail| detail.key)
        .collect()
}
