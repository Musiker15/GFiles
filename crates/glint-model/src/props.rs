//! Properties of files that Windows knows by name, such as `System.Author`.
//!
//! Hundreds of them exist, and programs add their own. A [`PropId`] stands for one by its name alone: whether this PC
//! knows it is found out where it is shown, so a list keeps a column whose program isn't installed at the moment.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::{Arc, PoisonError, RwLock};

/// The longest name a property can have here. Windows' own have up to 60 characters.
const LONGEST: usize = 128;

/// The most properties one run tells apart. Their names are kept for good, and a damaged file mustn't fill the memory.
const MOST: usize = 1024;

/// A property of our own: what an item takes up on the drive, which a list shows as it shows sizes.
pub const ON_DISK: &str = "GFiles.SizeOnDisk";

/// The names seen in this run. A [`PropId`] is a place among them.
static NAMES: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());

/// A property, by its name.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PropId(u16);

impl PropId {
    /// The property called `name`. `None` for what can't be a name (anything but letters, digits, `.` and `_`), and
    /// once a run has seen more names than any list of columns has.
    #[must_use]
    pub fn new(name: &str) -> Option<Self> {
        if !Self::is_name(name) {
            return None;
        }
        let find = |names: &[&str]| names.iter().position(|known| *known == name);
        if let Some(at) = find(&NAMES.read().unwrap_or_else(PoisonError::into_inner)) {
            return u16::try_from(at).ok().map(Self);
        }
        let mut names = NAMES.write().unwrap_or_else(PoisonError::into_inner);
        // Another thread may have added it since.
        let at = match find(&names) {
            Some(at) => at,
            None if names.len() >= MOST => return None,
            None => {
                names.push(Box::leak(name.into()));
                names.len() - 1
            }
        };
        u16::try_from(at).ok().map(Self)
    }

    /// Whether `name` can be the name of a property. Unlike [`new`](Self::new) it keeps none.
    #[must_use]
    pub fn is_name(name: &str) -> bool {
        let fits = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_');
        !name.is_empty() && name.len() <= LONGEST && name.bytes().all(fits)
    }

    /// Its name, as Windows writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        let names = NAMES.read().unwrap_or_else(PoisonError::into_inner);
        names.get(usize::from(self.0)).copied().unwrap_or_default()
    }
}

/// What a file says for a property.
#[derive(Clone, Debug, PartialEq)]
pub struct PropValue {
    /// The value as it is shown, in Windows' words.
    pub text: Arc<str>,
    /// What a sort goes by.
    pub order: PropOrder,
}

/// How two values of a property compare.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropOrder {
    /// As numbers. What is none has nothing to go by, as what isn't known yet.
    Number(f64),
    /// As sizes, in bytes. They are written as sizes are, and there is no text.
    Bytes(u64),
    /// As times, in ms since the Unix epoch.
    Time(i64),
    /// By [`PropValue::text`], as names compare.
    Text,
}

impl std::fmt::Debug for PropId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PropId").field(&self.name()).finish()
    }
}

impl Serialize for PropId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for PropId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::new(&name).ok_or_else(|| serde::de::Error::custom("not a property's name"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_property_however_often_it_is_asked_for() {
        let author = PropId::new("System.Author").expect("a property");
        assert_eq!(author.name(), "System.Author");
        assert_eq!(PropId::new("System.Author"), Some(author));
        assert_ne!(PropId::new("System.Title"), Some(author));
        assert_eq!(size_of::<PropId>(), 2);
    }

    #[test]
    fn a_property_name_with_a_slash_is_no_column() {
        let long = "a".repeat(129);
        for name in [
            "",
            "System/Author",
            "System Author",
            "System.Autor\u{e4}",
            "System|Author",
            &long,
        ] {
            assert_eq!(PropId::new(name), None, "{name}");
        }
        assert!(PropId::new(&"a".repeat(128)).is_some(), "128 characters are allowed");
        assert_eq!(crate::columns::ColumnId::parse("System/Author"), None);
    }
}
