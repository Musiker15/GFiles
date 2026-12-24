//! The properties Windows' property system knows: its own, and those the programs on this PC added.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use windows::Win32::System::Variant::VT_FILETIME;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyDescription, IPropertyDescriptionList, PDEF_VIEWABLE, PSEnumeratePropertyDescriptions,
};
use windows::core::{Interface, PWSTR};

/// The narrowest and the widest column a property starts with, in px.
const WIDTHS: (f32, f32) = (60., 400.);

/// A property that a list can show.
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    /// The name programs call it by, as `System.Author`.
    pub name: String,
    /// The name people read, in Windows' language.
    pub label: String,
    /// How wide its column starts, in px.
    pub width: f32,
    /// Whether it says a time.
    pub time: bool,
}

/// Every property that Windows shows to people. COM must be initialized on this thread.
///
/// # Errors
///
/// When Windows doesn't list them.
pub fn all() -> Result<Vec<Known>, CallError> {
    let mut list = std::ptr::null_mut();
    // SAFETY: the interface asked for is the one the pointer is taken as below, and `list` lives across the call.
    unsafe { PSEnumeratePropertyDescriptions(PDEF_VIEWABLE, &IPropertyDescriptionList::IID, &raw mut list) }
        .named("PSEnumeratePropertyDescriptions")?;
    // SAFETY: the call succeeded, so `list` is an `IPropertyDescriptionList` with a reference that is ours to release.
    let list = unsafe { IPropertyDescriptionList::from_raw(list) };
    // SAFETY: a method of a live list.
    let count = unsafe { list.GetCount() }.named("IPropertyDescriptionList::GetCount")?;
    // SAFETY: a method of a live list, with a place below its count.
    let at = |i| unsafe { list.GetAt::<IPropertyDescription>(i) }.ok();
    Ok((0..count).filter_map(at).filter_map(|one| known(&one)).collect())
}

/// What a list needs of `property`. `None` for one without a name for people: a column can't say what it holds then.
fn known(property: &IPropertyDescription) -> Option<Known> {
    // SAFETY: methods of a live description.
    let (name, label) = unsafe { (property.GetCanonicalName().ok()?, property.GetDisplayName().ok()?) };
    let label = said(label)?;
    // SAFETY: as above.
    let (kind, characters) = unsafe { (property.GetPropertyType(), property.GetDefaultColumnWidth()) };
    Some(Known {
        name: said(name)?,
        label,
        // Windows counts characters.
        width: glint_num::nearest_f32(f64::from(characters.unwrap_or(0)) * 7. + 24.).clamp(WIDTHS.0, WIDTHS.1),
        time: kind.is_ok_and(|kind| kind == VT_FILETIME.0),
    })
}

/// A text the property system allocated, unless it is empty.
fn said(text: PWSTR) -> Option<String> {
    // SAFETY: the description's methods allocate the text with `CoTaskMemAlloc`, for the caller to free.
    let text = unsafe { CoTaskString::new(text) }.to_os_string().into_string().ok()?;
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn windows_knows_its_authors() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let all = all().expect("Windows lists its properties");
        assert!(all.len() > 100, "{}", all.len());
        let of = |name: &str| all.iter().find(|known| known.name == name).expect("a property");
        let author = of("System.Author");
        assert!(!author.label.is_empty() && author.label != author.name, "{author:?}");
        assert!(
            (WIDTHS.0..=WIDTHS.1).contains(&author.width) && !author.time,
            "{author:?}"
        );
        assert!(of("System.DateCreated").time);
        assert!(all.iter().all(|known| (WIDTHS.0..=WIDTHS.1).contains(&known.width)));
    }
}
