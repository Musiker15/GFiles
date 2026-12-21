//! What the sidebar shows, worked out without a window: Files' sections in Files' order, and the rows they come to
//! with some folded and some folders open.

use crate::place::Glyph;
use glint_model::location::Location;
use std::collections::{HashMap, HashSet};

/// A section of the sidebar, in Files' order (`SidebarViewModel.cs:90-100`; its Library section is off by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// The home page: a row of its own, with nothing under it.
    Home,
    /// What is pinned to Windows' Quick access.
    Pinned,
    /// The drives of this PC.
    Drives,
    /// `OneDrive`, Proton Drive and the like.
    Cloud,
    /// Network drives.
    Network,
    /// Linux distributions.
    Wsl,
    /// Labels and tags.
    Tags,
}

impl Section {
    /// Its name in element ids and in the settings, never shown.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Pinned => "pinned",
            Self::Drives => "drives",
            Self::Cloud => "cloud",
            Self::Network => "network",
            Self::Wsl => "wsl",
            Self::Tags => "tags",
        }
    }
}

/// What a press on an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Opens this place in the tab.
    Place(Location),
    /// Finds what has this label.
    Label(String),
    /// Finds what has this tag.
    Tag(String),
}

/// The picture of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// A place's own.
    Place(Glyph),
    /// The provider's cloud.
    Cloud,
    /// A dot in a label's color (`0xRRGGBB`), or a tag's sign without one.
    Dot(Option<u32>),
}

/// One item of a section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// What it is called.
    pub name: String,
    /// The picture before the name.
    pub picture: Picture,
    /// What a press on it does.
    pub target: Target,
    /// It can show the folders in it.
    pub opens: bool,
}

/// Everything the sidebar is made of.
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// The pinned folders.
    pub pinned: Vec<Item>,
    /// The drives that are neither network drives nor Linux.
    pub drives: Vec<Item>,
    /// The cloud providers' folders.
    pub cloud: Vec<Item>,
    /// The network drives.
    pub network: Vec<Item>,
    /// The Linux distributions.
    pub wsl: Vec<Item>,
    /// Labels, then tags.
    pub tags: Vec<Item>,
}

/// The sections to show, in Files' order. Cloud and WSL are there only with something in them
/// (`SidebarViewModel.cs:615-634`); the others always are.
#[must_use]
pub fn sections(input: &Input) -> Vec<(Section, &[Item])> {
    [
        Section::Home,
        Section::Pinned,
        Section::Drives,
        Section::Cloud,
        Section::Network,
        Section::Wsl,
        Section::Tags,
    ]
    .into_iter()
    .map(|section| (section, items_of(input, section)))
    .filter(|(section, items)| !items.is_empty() || !matches!(section, Section::Cloud | Section::Wsl))
    .collect()
}

fn items_of(input: &Input, section: Section) -> &[Item] {
    match section {
        Section::Home => &[],
        Section::Pinned => &input.pinned,
        Section::Drives => &input.drives,
        Section::Cloud => &input.cloud,
        Section::Network => &input.network,
        Section::Wsl => &input.wsl,
        Section::Tags => &input.tags,
    }
}

/// The folders in an open item, as far as they are known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Children {
    /// Asked for, not answered yet.
    Loading,
    /// The folders, by name and place.
    Ready(Vec<(String, Location)>),
    /// It couldn't be listed.
    Failed,
}

/// One line of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A section's title, or the home page's row.
    Heading {
        /// Which section.
        section: Section,
        /// Its items are shown.
        open: bool,
        /// Air stands before it: it follows a section whose items are shown (`FlatSidebarItem.cs:33-35`).
        gap: bool,
    },
    /// An item, or a folder in one.
    Item {
        /// Its name in element ids: the section and the way to it, so a folder in two places has two.
        key: String,
        /// How deep it is: 1 for a section's own items.
        depth: usize,
        /// The item.
        item: Item,
        /// The folders in it are shown.
        open: bool,
    },
    /// Stands for the folders of an open item that aren't there: still being read, or not to be had.
    Note {
        /// As the item's it stands under.
        key: String,
        /// As deep as the folders would be.
        depth: usize,
        /// They couldn't be read; otherwise they are on their way.
        failed: bool,
    },
}

impl Row {
    /// What tells it from the other rows, whatever comes or goes around it.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Heading { section, .. } => section.key().to_string(),
            Self::Item { key, .. } => key.clone(),
            Self::Note { key, .. } => format!("note:{key}"),
        }
    }
}

/// The rows, from the top: `folded` sections show their title alone, and the items in `open`, by key, what is in them.
#[must_use]
pub fn rows<S: std::hash::BuildHasher, T: std::hash::BuildHasher>(
    input: &Input,
    folded: &HashSet<Section, S>,
    open: &HashMap<String, Children, T>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut after_items = false;
    for (section, items) in sections(input) {
        let shown = section != Section::Home && !folded.contains(&section) && !items.is_empty();
        rows.push(Row::Heading {
            section,
            open: shown,
            // The first section after the home page stands apart from it too.
            gap: after_items || section == Section::Pinned,
        });
        if shown {
            for item in items {
                push_item(&mut rows, section.key(), 1, item, open);
            }
        }
        after_items = shown;
    }
    rows
}

fn push_item<T: std::hash::BuildHasher>(
    rows: &mut Vec<Row>,
    under: &str,
    depth: usize,
    item: &Item,
    open: &HashMap<String, Children, T>,
) {
    let key = match &item.target {
        Target::Place(location) => format!("{under}/{}", location.fold_key()),
        Target::Label(name) => format!("{under}/label:{name}"),
        Target::Tag(name) => format!("{under}/tag:{name}"),
    };
    let children = open.get(&key);
    rows.push(Row::Item {
        key: key.clone(),
        depth,
        item: item.clone(),
        open: children.is_some(),
    });
    match children {
        None => {}
        Some(Children::Loading) => rows.push(Row::Note {
            key,
            depth: depth + 1,
            failed: false,
        }),
        Some(Children::Failed) => rows.push(Row::Note {
            key,
            depth: depth + 1,
            failed: true,
        }),
        Some(Children::Ready(folders)) => {
            for (name, location) in folders {
                let folder = Item {
                    name: name.clone(),
                    picture: Picture::Place(Glyph::Folder),
                    target: Target::Place(location.clone()),
                    opens: true,
                };
                push_item(rows, &key, depth + 1, &folder, open);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> Item {
        Item {
            name: path.to_string(),
            picture: Picture::Place(Glyph::Folder),
            target: Target::Place(Location::parse(path)),
            opens: true,
        }
    }

    fn full() -> Input {
        Input {
            pinned: vec![item("C:\\pin")],
            drives: vec![item("C:\\")],
            cloud: vec![item("C:\\cloud")],
            network: vec![item("Z:\\")],
            wsl: vec![item("\\\\wsl.localhost\\Debian")],
            tags: vec![],
        }
    }

    fn order(input: &Input) -> Vec<Section> {
        sections(input).into_iter().map(|(section, _)| section).collect()
    }

    #[test]
    fn sections_come_in_files_order() {
        use Section::{Cloud, Drives, Home, Network, Pinned, Tags, Wsl};
        assert_eq!(order(&full()), [Home, Pinned, Drives, Cloud, Network, Wsl, Tags]);
    }

    #[test]
    fn cloud_and_wsl_appear_only_with_entries() {
        use Section::{Drives, Home, Network, Pinned, Tags};
        assert_eq!(order(&Input::default()), [Home, Pinned, Drives, Network, Tags]);
    }

    #[test]
    fn a_folded_section_shows_its_title_alone_and_leaves_no_gap_after_it() {
        let rows = rows(&full(), &HashSet::from([Section::Drives]), &HashMap::new());
        let at = rows
            .iter()
            .position(|row| {
                matches!(
                    row,
                    Row::Heading {
                        section: Section::Drives,
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(
            rows[at],
            Row::Heading {
                section: Section::Drives,
                open: false,
                gap: true
            }
        );
        assert_eq!(
            rows[at + 1],
            Row::Heading {
                section: Section::Cloud,
                open: true,
                gap: false
            }
        );
    }

    #[test]
    fn an_open_folder_shows_what_is_in_it_a_step_deeper_under_a_key_of_its_own() {
        let input = Input {
            drives: vec![item("C:\\")],
            ..Input::default()
        };
        let closed = rows(&input, &HashSet::new(), &HashMap::new());
        let Some(Row::Item { key, .. }) = closed.iter().find(|row| matches!(row, Row::Item { .. })) else {
            panic!("the drive is there: {closed:?}");
        };
        let inside = Children::Ready(vec![("Users".into(), Location::parse("C:\\Users"))]);
        let open = rows(&input, &HashSet::new(), &HashMap::from([(key.clone(), inside)]));
        let users = open.iter().find_map(|row| match row {
            Row::Item { key, depth, item, .. } if item.name == "Users" => Some((key.clone(), *depth)),
            _ => None,
        });
        let (users, depth) = users.unwrap();
        assert_eq!(depth, 2);
        assert!(users.starts_with(key.as_str()) && users != *key, "{users} under {key}");
    }
}
