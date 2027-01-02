//! Every sign of the icon set by its name.

use crate::kit::prelude::*;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The sign with this `name` in Lucide's set.
#[must_use]
pub fn sign_named(name: &str) -> Option<IconName> {
    static SIGNS: LazyLock<HashMap<SharedString, IconName>> = LazyLock::new(|| signs().collect());
    SIGNS.get(name).copied()
}

/// What `sign` is called in Lucide's set.
#[must_use]
pub fn name_of_sign(sign: IconName) -> SharedString {
    let path = sign.path();
    let name = path.strip_prefix("icons/").unwrap_or(&path);
    name.strip_suffix(".svg").unwrap_or(name).to_owned().into()
}

fn signs() -> impl Iterator<Item = (SharedString, IconName)> {
    IconName::ALL.iter().map(|icon| (name_of_sign(*icon), *icon))
}

/// The signs whose names have what somebody `typed`, at most `most` of them. Those that begin with it come first.
#[must_use]
pub fn signs_like(typed: &str, most: usize) -> Vec<(SharedString, IconName)> {
    let typed = typed.trim().to_lowercase().replace(' ', "-");
    let mut found: Vec<_> = signs().filter(|(name, _)| name.contains(&typed)).collect();
    found.sort_by_key(|(name, _)| (!name.starts_with(&typed), name.len()));
    found.truncate(most);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_is_found_by_its_name_and_by_a_part_of_it() {
        assert_eq!(name_of_sign(IconName::MapPin), "map-pin");
        assert_eq!(sign_named("map-pin"), Some(IconName::MapPin));
        assert_eq!(sign_named("no such sign"), None);
        let found = signs_like("Map P", 5);
        assert_eq!(found.first().map(|(_, sign)| *sign), Some(IconName::MapPin));
        assert!(found.len() == 5 && signs_like("no such sign", 5).is_empty());
    }
}
