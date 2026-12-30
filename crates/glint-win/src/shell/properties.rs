//! Items' properties, as Windows' property system reads them.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use crate::time::file_time_ms;
use std::path::Path;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToFileTime};
use windows::Win32::System::Variant::{
    PSTF_UTC, VT_BOOL, VT_DECIMAL, VT_FILETIME, VT_I1, VT_I2, VT_I4, VT_I8, VT_R4, VT_R8, VT_UI1, VT_UI2, VT_UI4,
    VT_UI8,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyStore, PDFF_DEFAULT, PDFF_NOAUTOREADINGORDER, PSFormatForDisplayAlloc,
    PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName,
};
use windows::core::{BSTR, GUID, HSTRING};

/// A property, by its set and its number in the set.
#[derive(Clone, Copy, Debug)]
pub struct PropertyKey(pub(super) PROPERTYKEY);

impl PropertyKey {
    /// A photo's orientation, from its EXIF data (`System.Photo.Orientation`).
    pub const PHOTO_ORIENTATION: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
        pid: 274,
    });
    /// A program's or a library's version (`System.FileVersion`).
    pub const FILE_VERSION: Self = Self(PROPERTYKEY {
        fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee),
        pid: 4,
    });

    /// The property that programs call `name`, as `System.Author`. `None` when nothing on this PC knows it.
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        let mut key = PROPERTYKEY::default();
        // SAFETY: the name is a string ending in a zero that lives until the call returns, and so does `key`.
        unsafe { PSGetPropertyKeyFromName(&HSTRING::from(name), &raw mut key) }.ok()?;
        Some(Self(key))
    }
}

/// What an item says for a property.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The value as Windows writes it for people. Several values are one text.
    pub text: String,
    /// What it is compared by.
    pub order: ShownOrder,
}

/// How a value compares with another item's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShownOrder {
    /// As a number.
    Number(f64),
    /// As a time, in ms since the Unix epoch.
    Time(i64),
    /// By its text.
    Text,
}

/// An item's properties.
#[derive(Clone, Debug)]
pub struct Properties(IPropertyStore);

impl Properties {
    /// The properties of the item at `path`. COM must be initialized on this thread.
    ///
    /// # Errors
    ///
    /// When the item isn't there, or Windows has no properties for it.
    pub fn of(path: &Path) -> Result<Self, CallError> {
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns, and there is no bind
        // context.
        unsafe {
            SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(
                &HSTRING::from(path.as_os_str()),
                None::<&IBindCtx>,
                GPS_DEFAULT,
            )
        }
        .map(Self)
        .named("SHGetPropertyStoreFromParsingName")
    }

    /// The value of `key` as a 16-bit number, as Windows converts it, which makes a value the item lacks 0. `None` when
    /// the value can't be read or converted.
    #[must_use]
    pub fn u16(&self, key: PropertyKey) -> Option<u16> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        u16::try_from(&value).ok()
    }

    /// The value of `key` as text. `None` when the item lacks it, or it can't be read or converted.
    #[must_use]
    #[expect(clippy::disallowed_methods, reason = "text that is shown, not the name of a file")]
    pub fn text(&self, key: PropertyKey) -> Option<String> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        let text = String::from_utf16_lossy(&BSTR::try_from(&value).ok()?);
        (!text.is_empty()).then_some(text)
    }

    /// The value of `key` as Windows shows it, and what it is compared by. `None` when the item lacks it.
    #[must_use]
    #[expect(clippy::disallowed_methods, reason = "text that is shown, not the name of a file")]
    pub fn shown(&self, key: PropertyKey) -> Option<Shown> {
        // SAFETY: a method of a live store, given a key that lives until the call returns.
        let value = unsafe { self.0.GetValue(&raw const key.0) }.ok()?;
        if value.is_empty() {
            return None;
        }
        let how = PDFF_DEFAULT | PDFF_NOAUTOREADINGORDER;
        // SAFETY: the key and the value live until the call returns. It allocates the text with `CoTaskMemAlloc`, for
        // the caller to free.
        let text = unsafe {
            let text = PSFormatForDisplayAlloc(&raw const key.0, &raw const value, how).ok()?;
            CoTaskString::new(text).to_os_string()
        };
        // Windows puts marks for the reading direction into dates.
        let text = text.to_string_lossy().replace(['\u{200e}', '\u{200f}'], "");
        let text = text.trim();
        (!text.is_empty()).then(|| Shown {
            text: text.to_string(),
            order: order_of(&value),
        })
    }
}

/// What `value` is compared by.
fn order_of(value: &PROPVARIANT) -> ShownOrder {
    const NUMBERS: [windows::Win32::System::Variant::VARENUM; 12] = [
        VT_I1, VT_I2, VT_I4, VT_I8, VT_UI1, VT_UI2, VT_UI4, VT_UI8, VT_R4, VT_R8, VT_DECIMAL, VT_BOOL,
    ];
    let kind = value.vt();
    if kind == VT_FILETIME {
        // SAFETY: the value lives until the call returns.
        let time = unsafe { PropVariantToFileTime(value, PSTF_UTC) }.ok();
        return time.and_then(file_time_ms).map_or(ShownOrder::Text, ShownOrder::Time);
    }
    if !NUMBERS.contains(&kind) {
        return ShownOrder::Text;
    }
    f64::try_from(value).map_or(ShownOrder::Text, ShownOrder::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn a_program_says_its_version_and_a_text_file_has_none() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let system = std::env::var_os("SystemRoot").expect("Windows says where it is");
        let program = Path::new(&system).join("System32").join("notepad.exe");
        let version = Properties::of(&program).map(|properties| properties.text(PropertyKey::FILE_VERSION));
        let version = version.expect("a program has properties").expect("a version");
        assert!(version.starts_with(|first: char| first.is_ascii_digit()), "{version}");
        let words = Path::new(&system).join("win.ini");
        let none = Properties::of(&words).map(|properties| properties.text(PropertyKey::FILE_VERSION));
        assert_eq!(none.expect("a text file has properties"), None);
    }

    #[test]
    fn an_orientation_a_file_lacks_reads_as_zero_and_a_missing_file_has_no_properties() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let folder = std::env::temp_dir().join(format!("glint-win-properties-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("words.txt");
        std::fs::write(&file, "no picture here").expect("the file is written");
        let orientation = Properties::of(&file).map(|properties| properties.u16(PropertyKey::PHOTO_ORIENTATION));
        let missing = Properties::of(&folder.join("no such.txt"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        assert_eq!(orientation.expect("a text file has properties"), Some(0));
        assert!(missing.is_err());
    }

    #[test]
    fn a_number_is_kept_as_a_number() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let system = std::env::var_os("SystemRoot").expect("Windows says where it is");
        let program = Path::new(&system).join("System32").join("notepad.exe");
        let bytes = std::fs::metadata(&program).expect("notepad is there").len();
        let properties = Properties::of(&program).expect("a program has properties");
        let of = |name| properties.shown(PropertyKey::by_name(name).expect("a property"));
        let size = of("System.Size").expect("a size");
        assert_eq!(
            size.order,
            ShownOrder::Number(glint_num::nearest_f64(bytes)),
            "{size:?}"
        );
        assert!(size.text.starts_with(|first: char| first.is_ascii_digit()), "{size:?}");
        let changed = of("System.DateModified").expect("a date");
        assert!(matches!(changed.order, ShownOrder::Time(at) if at > 0), "{changed:?}");
        assert!(
            changed.text.is_ascii(),
            "no marks for the reading direction: {changed:?}"
        );
        let company = of("System.Company").expect("a company");
        assert_eq!(company.order, ShownOrder::Text, "{company:?}");
    }

    #[test]
    fn an_unknown_property_says_nothing() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        assert!(PropertyKey::by_name("Nothing.Like.This").is_none());
        let system = std::env::var_os("SystemRoot").expect("Windows says where it is");
        let words = Properties::of(&Path::new(&system).join("win.ini")).expect("a text file has properties");
        let author = PropertyKey::by_name("System.Author").expect("a property");
        assert_eq!(words.shown(author), None);
    }
}
