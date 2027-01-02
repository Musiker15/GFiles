//! What the sidebar shows, worked out without a window: Files' sections in Files' order, and the rows they come to
//! with some folded and some folders open.

use crate::place::Glyph;
use glint_model::location::Location;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

/// A section of the sidebar, in Files' order (`SidebarViewModel.cs:90-100`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// The home page: a row of its own, with nothing under it.
    Home,
    /// The folders that are open in the first window, beside a program's dialog.
    Open,
    /// Those that the program's dialogs were used in.
    Used,
    /// What is pinned to Windows' Quick access.
    Pinned,
    /// The libraries of Windows, off by default.
    Library,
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
    /// The searches someone saved.
    Searches,
}

impl Section {
    /// Those that fold and can be switched off: all but the home page, so that there is always a way to somewhere.
    pub const SWITCHED: [Self; 8] = [
        Self::Pinned,
        Self::Library,
        Self::Drives,
        Self::Cloud,
        Self::Network,
        Self::Wsl,
        Self::Tags,
        Self::Searches,
    ];

    /// Whether it folds, moves and can be switched off.
    #[must_use]
    pub fn folds(self) -> bool {
        Self::SWITCHED.contains(&self)
    }

    /// Its name in element ids and in the settings, never shown.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Open => "open",
            Self::Used => "used",
            Self::Pinned => "pinned",
            Self::Library => "library",
            Self::Drives => "drives",
            Self::Cloud => "cloud",
            Self::Network => "network",
            Self::Wsl => "wsl",
            Self::Tags => "tags",
            Self::Searches => "searches",
        }
    }
}

/// What a press on an item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Opens this place in the tab.
    Place(Location),
    /// Opens this folder of a library.
    Library {
        /// The file that holds the library.
        file: PathBuf,
        /// The folder that gets what is saved in it.
        folder: Location,
    },
    /// Finds what has this label.
    Label(String),
    /// Finds what has this tag.
    Tag(String),
    /// Opens this pinned group of folders, in the panes of one tab.
    Group(String),
    /// Folds or unfolds the pinned folders that stand under this name.
    Folders(String),
    /// Opens this connection to a server or a cloud, once it is connected.
    Connection {
        /// Which.
        id: String,
        /// Where it is while it is connected.
        place: Option<Location>,
    },
    /// Opens this folder with a password, which is unlocked.
    Unlocked {
        /// Where it is, encrypted.
        folder: PathBuf,
        /// Where it is while it is open.
        place: Location,
    },
    /// Starts `OneDrive`, which nobody is signed in to.
    OneDrive,
    /// Runs this search again.
    Search {
        /// What was typed.
        query: String,
        /// Where it looks.
        folder: Location,
    },
}

impl Target {
    /// The place it opens. A label, a tag, a group or a search opens none.
    #[must_use]
    pub fn place(&self) -> Option<&Location> {
        match self {
            Self::Place(location) | Self::Library { folder: location, .. } => Some(location),
            Self::Connection { place, .. } => place.as_ref(),
            Self::Unlocked { place, .. } => Some(place),
            Self::Label(_)
            | Self::Tag(_)
            | Self::Group(_)
            | Self::Folders(_)
            | Self::Search { .. }
            | Self::OneDrive => None,
        }
    }

    /// The file or folder whose properties its row can show. A label, a page such as Recent, or a server has none.
    #[must_use]
    pub fn file(&self) -> Option<PathBuf> {
        match self {
            Self::Library { file, .. } => Some(file.clone()),
            _ => self
                .place()
                .filter(|place| place.is_folder_path())
                .map(Location::to_path_buf),
        }
    }

    /// The key of the item with it that stands under `under`.
    #[must_use]
    pub fn key(&self, under: &str) -> String {
        match self {
            Self::Place(location) => format!("{under}/{}", location.fold_key()),
            Self::Library { file, .. } => format!("{under}/{}", Location::from_path(file).fold_key()),
            Self::Label(name) => format!("{under}/label:{name}"),
            Self::Tag(name) => format!("{under}/tag:{name}"),
            Self::Group(id) => format!("{under}/group:{id}"),
            Self::Folders(name) => format!("{under}/folders:{name}"),
            Self::OneDrive => format!("{under}/onedrive"),
            Self::Connection { id, .. } => format!("{under}/connection:{id}"),
            Self::Unlocked { folder, .. } => format!("{under}/unlocked:{}", Location::from_path(folder).fold_key()),
            Self::Search { query, folder } => format!("{under}/search:{}:{query}", folder.fold_key()),
        }
    }
}

/// The picture of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    /// A place's own.
    Place(Glyph),
    /// The provider's cloud.
    Cloud,
    /// `OneDrive`'s, while it doesn't run.
    CloudOff,
    /// `OneDrive`'s, while nobody is signed in.
    CloudSignedOut,
    /// `OneDrive`'s, while it starts.
    CloudStarting,
    /// A folder with a password that is open.
    Unlocked,
    /// A connection to a server or a cloud, by how it stands.
    Connection {
        /// To a cloud.
        cloud: bool,
        /// Connected.
        on: bool,
        /// It didn't work.
        failed: bool,
        /// On its way there, or away from it.
        busy: bool,
    },
    /// Several panes.
    Group,
    /// Several folders.
    Folders,
    /// A dot in a label's color (`0xRRGGBB`), or a tag's sign without one.
    Dot(Option<u32>),
    /// A search.
    Search,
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
    /// The folders to offer beside a program's dialog: the open ones, and those it used.
    pub open: Vec<Item>,
    /// See there.
    pub used: Vec<Item>,
    /// The pinned folders.
    pub pinned: Vec<Item>,
    /// Those that stand in a group there, by its name: the groups that show theirs.
    pub grouped: HashMap<String, Vec<Item>>,
    /// The libraries.
    pub library: Vec<Item>,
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
    /// The saved searches.
    pub searches: Vec<Item>,
}

/// The sections in the order `wanted` has their keys in. One that isn't in it comes after the one it usually follows.
#[must_use]
pub fn in_order(wanted: &[String]) -> Vec<Section> {
    let of_key = |key: &String| Section::SWITCHED.into_iter().find(|section| section.key() == key);
    let mut order: Vec<Section> = Vec::new();
    for section in wanted.iter().filter_map(of_key) {
        if !order.contains(&section) {
            order.push(section);
        }
    }
    let mut before = None;
    for section in Section::SWITCHED {
        if !order.contains(&section) {
            let at = before.and_then(|before| order.iter().position(|one| *one == before));
            order.insert(at.map_or(0, |at| at + 1), section);
        }
        before = Some(section);
    }
    order
}

/// The order `wanted` with `section` where `target` is, which makes room. Keys that nothing here has stay at the end.
#[must_use]
pub fn moved(wanted: &[String], section: Section, target: Section) -> Vec<String> {
    let mut order = in_order(wanted);
    let place = |one: Section| order.iter().position(|other| *other == one);
    if let (Some(from), Some(to)) = (place(section), place(target)) {
        let moving = order.remove(from);
        order.insert(to, moving);
    }
    let unknown = |key: &&String| !Section::SWITCHED.iter().any(|section| section.key() == **key);
    let ours = order.iter().map(|section| section.key().to_string());
    ours.chain(wanted.iter().filter(unknown).cloned()).collect()
}

/// The sections to show, in the order `wanted`: without the `hidden` ones, which go by their keys. Cloud and WSL are
/// there only with something in them (`SidebarViewModel.cs:615-634`), and so are the searches, which Files hasn't; the
/// others always are, the home page whatever is hidden.
#[must_use]
pub fn sections<'a>(input: &'a Input, hidden: &BTreeSet<String>, wanted: &[String]) -> Vec<(Section, &'a [Item])> {
    let switched = in_order(wanted)
        .into_iter()
        .filter(|section| !hidden.contains(section.key()));
    [Section::Home, Section::Open, Section::Used]
        .into_iter()
        .chain(switched)
        .map(|section| (section, items_of(input, section)))
        .filter(|(section, items)| {
            !items.is_empty()
                || !matches!(
                    section,
                    Section::Cloud | Section::Wsl | Section::Searches | Section::Open | Section::Used
                )
        })
        .collect()
}

fn items_of(input: &Input, section: Section) -> &[Item] {
    match section {
        Section::Home => &[],
        Section::Open => &input.open,
        Section::Used => &input.used,
        Section::Pinned => &input.pinned,
        Section::Library => &input.library,
        Section::Drives => &input.drives,
        Section::Cloud => &input.cloud,
        Section::Network => &input.network,
        Section::Wsl => &input.wsl,
        Section::Tags => &input.tags,
        Section::Searches => &input.searches,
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

/// The rows, from the top, in the order `wanted` and without the `hidden` sections: `folded` sections show their title alone, and the items in
/// `open`, by key, what is in them.
#[must_use]
pub fn rows<S: std::hash::BuildHasher, T: std::hash::BuildHasher>(
    input: &Input,
    hidden: &BTreeSet<String>,
    wanted: &[String],
    folded: &HashSet<Section, S>,
    open: &HashMap<String, Children, T>,
) -> Vec<Row> {
    let mut rows = Vec::new();
    // The first section after the home page stands apart from it too.
    let mut apart = false;
    for (section, items) in sections(input, hidden, wanted) {
        let shown = section != Section::Home && !folded.contains(&section) && !items.is_empty();
        rows.push(Row::Heading {
            section,
            open: shown,
            gap: apart,
        });
        if shown {
            for item in items {
                push_item(&mut rows, section.key(), 1, item, open);
                if let Target::Folders(name) = &item.target
                    && let Some(folders) = input.grouped.get(name)
                {
                    if let Some(Row::Item { open, .. }) = rows.last_mut() {
                        *open = true;
                    }
                    let under = item.target.key(section.key());
                    for folder in folders {
                        push_item(&mut rows, &under, 2, folder, open);
                    }
                }
            }
        }
        apart = shown || section == Section::Home;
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
    let key = item.target.key(under);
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
            open: Vec::new(),
            used: Vec::new(),
            pinned: vec![item("C:\\pin")],
            grouped: HashMap::new(),
            library: vec![item("C:\\library")],
            drives: vec![item("C:\\")],
            cloud: vec![item("C:\\cloud")],
            network: vec![item("Z:\\")],
            wsl: vec![item("\\\\wsl.localhost\\Debian")],
            tags: vec![],
            searches: vec![item("C:\\found")],
        }
    }

    fn order(input: &Input) -> Vec<Section> {
        sections(input, &BTreeSet::new(), &[])
            .into_iter()
            .map(|(section, _)| section)
            .collect()
    }

    #[test]
    fn sections_come_in_files_order() {
        use Section::{Cloud, Drives, Home, Library, Network, Pinned, Searches, Tags, Wsl};
        assert_eq!(
            order(&full()),
            [Home, Pinned, Library, Drives, Cloud, Network, Wsl, Tags, Searches],
            "libraries come after what is pinned"
        );
    }

    fn headings(hidden: &[&str]) -> Vec<(Section, bool)> {
        let hidden = hidden.iter().map(|key| (*key).to_string()).collect();
        rows(&full(), &hidden, &[], &HashSet::new(), &HashMap::new())
            .into_iter()
            .filter_map(|row| match row {
                Row::Heading { section, gap, .. } => Some((section, gap)),
                Row::Item { .. } | Row::Note { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_hidden_section_is_gone_with_its_gap() {
        use Section::{Drives, Home, Tags};
        let hidden = ["pinned", "library", "cloud", "network", "wsl", "searches"];
        assert_eq!(headings(&hidden), [(Home, false), (Drives, true), (Tags, true)]);
        let rows = rows(
            &full(),
            &hidden.map(String::from).into(),
            &[],
            &HashSet::new(),
            &HashMap::new(),
        );
        assert_eq!(rows.len(), 4, "its items are gone too: {rows:?}");
    }

    #[test]
    fn what_goes_with_a_dialog_comes_first_and_cant_be_hidden() {
        let input = Input {
            used: vec![item("C:\\letters")],
            ..full()
        };
        let all = Section::SWITCHED.map(|section| section.key().to_string()).into();
        let left: Vec<Section> = sections(&input, &all, &[])
            .into_iter()
            .map(|(section, _)| section)
            .collect();
        assert_eq!(left, [Section::Home, Section::Used]);
    }

    #[test]
    fn with_every_section_hidden_home_is_left() {
        let mut all = Section::SWITCHED.map(Section::key).to_vec();
        all.push("home");
        assert_eq!(headings(&all), [(Section::Home, false)]);
    }

    #[test]
    fn cloud_wsl_and_searches_appear_only_with_entries() {
        use Section::{Drives, Home, Library, Network, Pinned, Tags};
        assert_eq!(order(&Input::default()), [Home, Pinned, Library, Drives, Network, Tags]);
    }

    #[test]
    fn a_folded_section_shows_its_title_alone_and_leaves_no_gap_after_it() {
        let rows = rows(
            &full(),
            &BTreeSet::new(),
            &[],
            &HashSet::from([Section::Drives]),
            &HashMap::new(),
        );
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
        let closed = rows(&input, &BTreeSet::new(), &[], &HashSet::new(), &HashMap::new());
        let Some(Row::Item { key, .. }) = closed.iter().find(|row| matches!(row, Row::Item { .. })) else {
            panic!("the drive is there: {closed:?}");
        };
        let inside = Children::Ready(vec![("Users".into(), Location::parse("C:\\Users"))]);
        let open = rows(
            &input,
            &BTreeSet::new(),
            &[],
            &HashSet::new(),
            &HashMap::from([(key.clone(), inside)]),
        );
        let users = open.iter().find_map(|row| match row {
            Row::Item { key, depth, item, .. } if item.name == "Users" => Some((key.clone(), *depth)),
            _ => None,
        });
        let (users, depth) = users.unwrap();
        assert_eq!(depth, 2);
        assert!(users.starts_with(key.as_str()) && users != *key, "{users} under {key}");
    }

    #[test]
    fn a_section_takes_the_place_of_the_one_it_is_moved_to() {
        use Section::{Cloud, Drives, Library, Network, Pinned, Searches, Tags, Wsl};
        assert_eq!(in_order(&[]), Section::SWITCHED);
        let up = moved(&[], Tags, Library);
        assert_eq!(
            in_order(&up),
            [Pinned, Tags, Library, Drives, Cloud, Network, Wsl, Searches]
        );
        let down = moved(&up, Pinned, Drives);
        assert_eq!(
            in_order(&down),
            [Tags, Library, Drives, Pinned, Cloud, Network, Wsl, Searches]
        );
        // One that came with a newer version follows the one it usually does, and what this one doesn't know stays.
        let kept: Vec<String> = ["later", "tags", "drives", "tags"].map(String::from).into();
        assert_eq!(
            in_order(&kept),
            [Pinned, Library, Tags, Searches, Drives, Cloud, Network, Wsl]
        );
        assert_eq!(moved(&kept, Tags, Drives).last().map(String::as_str), Some("later"));
    }
}
