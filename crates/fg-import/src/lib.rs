//! What GFiles takes over from Files (<https://files.community>): its tags, what has them, the layouts of single folders,
//! and its settings.
//!
//! Everything here only reads. No file, stream or registry key of Files' is written, and none of its processes is
//! touched.

#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod archive;
pub mod by_number;
mod colors;
mod defaults;
mod follow;
mod found;
mod keys;
mod layouts;
mod marks;
mod registry;
mod settings;
mod toolbar;

#[cfg(test)]
mod tests;

pub use archive::read_archive;
pub use colors::{
    Area, BIGGEST_FILE, Colored, Coloring, Colors, Material, NoTheme, PRESETS, Theme, color, free_name, theme_name,
    written,
};
pub use follow::{Followed, FollowedLayouts, follow, follow_layouts};
pub use found::{find, packages, read};
pub use keys::{ALSO, Takes, types_with_alt_gr};
pub use layouts::FolderLayout;
pub use marks::{Marked, Planned, plan, to_export};
pub use settings::{Change, Choices, Group, Mapped, NewTab, PinGroup, Set, WindowLook, Without, habits_of_files, map};
pub use toolbar::{
    ALWAYS, MOST, OCCASIONS, OTHERWISE, Stands, ToolItem, Toolbar, first_toolbar, read_toolbar, write_toolbar,
};

use serde_json::{Map, Value};
use std::io;
use std::path::PathBuf;

/// More is never read of one of Files' files.
const MAX_BYTES: u64 = 64 << 20;

/// A copy of Files on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    /// Its package family's name, such as `FilesStable_1y0xx7n9077q4`.
    pub family: String,
    /// The folder its settings are in.
    pub settings: PathBuf,
}

/// A tag as Files defines it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// What Files writes on a tagged item.
    pub uid: String,
    /// The name people see.
    pub name: String,
    /// `0xRRGGBB`.
    pub color: u32,
}

/// An item Files lists as tagged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tagged {
    /// Where Files last saw it.
    pub path: PathBuf,
    /// Its number on its drive, which stays when it is moved there.
    pub id: Option<u64>,
    /// Its tags, in Files' order.
    pub uids: Vec<String>,
}

/// What was read of Files.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// The file the tags are from, by which Glint remembers what it brought in.
    pub from: PathBuf,
    /// The tags it has.
    pub tags: Vec<Tag>,
    /// What has a tag, or why that can't be told.
    pub tagged: Result<Vec<Tagged>, String>,
    /// The folders with a layout of their own, or why they can't be told.
    pub layouts: Result<Vec<FolderLayout>, String>,
    /// The settings that were ever changed, by Files' names. None when they can't be read: a setting that is only
    /// missing has Files' default, which would be wrong for all of them then.
    pub settings: Option<Map<String, Value>>,
}

/// Why nothing of Files can be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The chosen file isn't an export of Files' settings.
    #[error("not an export of Files' settings")]
    NotAnExport,
    /// Windows couldn't read it.
    #[error(transparent)]
    Unreadable(#[from] io::Error),
}
