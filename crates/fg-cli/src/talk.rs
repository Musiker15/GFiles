//! What a window is asked, and what it answers.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// What `gfiles` asks of a window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ask {
    /// What is open in it.
    State,
    /// Open the folders of these items and select them there.
    Select(Vec<Name>),
    /// Open a new window for each of these folders, or one on the home page for none.
    NewWindows(Vec<Name>),
}

/// What it answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    State(Window),
    /// It is done, or on its way.
    Done,
    /// It isn't, and why.
    Not(String),
}

/// A path. One that isn't valid Unicode goes in Windows' own characters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Name {
    Text(String),
    Units(Vec<u16>),
}

impl From<&Path> for Name {
    fn from(path: &Path) -> Self {
        let units = || Self::Units(path.as_os_str().encode_wide().collect());
        path.to_str().map_or_else(units, |text| Self::Text(text.into()))
    }
}

impl From<&Name> for PathBuf {
    fn from(name: &Name) -> Self {
        match name {
            Name::Text(text) => text.into(),
            Name::Units(units) => OsString::from_wide(units).into(),
        }
    }
}

/// Whose window it is: the first one of its profile, which runs on when it is closed, or a further one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Whose {
    First,
    Further,
}

/// What `gfiles state --json` prints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct State {
    pub windows: Vec<Window>,
}

/// A window of GFiles.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Window {
    /// The process it belongs to.
    pub process: u32,
    /// The profile's name. None for the first one, which has none unless someone gave it one.
    pub profile: Option<String>,
    /// Whether it is on screen. In the notification area it isn't.
    pub visible: bool,
    /// Its lists side by side.
    pub panes: Vec<Pane>,
}

/// A list with its tabs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pane {
    /// Whether the keyboard is in it.
    pub active: bool,
    pub tabs: Vec<Tab>,
}

/// A tab.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Tab {
    /// Whether it is the one in front.
    pub active: bool,
    /// What the tab says.
    pub name: String,
    /// The folder it shows. None in a folder with a password, of which nothing is said.
    pub path: Option<String>,
    /// Whether it shows a folder with a password that is open.
    pub locked: bool,
    /// What is selected in it.
    pub selected: Vec<String>,
}
