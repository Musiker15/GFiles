//! What several items have in common.

use crate::overview::{About, COMPRESSED};
use glint_model::entries::attr;
use std::path::PathBuf;

/// What items are together. `None` where they differ.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Combined {
    /// The type Windows has for all of them.
    pub kind: Option<String>,
    /// The folder all of them are in.
    pub folder: Option<PathBuf>,
    /// Whether they can't be written to.
    pub read_only: Option<bool>,
    /// Whether they are hidden.
    pub hidden: Option<bool>,
    /// Whether their drive keeps them compressed.
    pub compressed: Option<bool>,
    /// How many of them came from the internet.
    pub downloaded: usize,
}

/// What the items of `about` are together.
#[must_use]
pub fn combine(about: &[About]) -> Combined {
    let has = |bit| common(about.iter().map(|item| item.attributes & bit != 0));
    Combined {
        kind: common(about.iter().map(|item| &item.kind)).cloned(),
        folder: common(about.iter().map(|item| item.path.parent()))
            .flatten()
            .map(PathBuf::from),
        read_only: has(attr::READONLY),
        hidden: has(attr::HIDDEN),
        compressed: has(COMPRESSED),
        downloaded: about.iter().filter(|item| item.downloaded).count(),
    }
}

/// What all of `values` are.
fn common<T: PartialEq>(values: impl IntoIterator<Item = T>) -> Option<T> {
    let mut values = values.into_iter();
    let first = values.next()?;
    values.all(|value| value == first).then_some(first)
}
