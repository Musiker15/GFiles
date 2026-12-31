//! The menu of one or more items: a right-click on a file or folder, or the menu key.
//!
//! [`item_menu`] only reads: it is given the items and the facts about the pane they are in ([`ItemCtx`]) and returns
//! the menu as data. Choosing an item is [`Run`](super::spec::Run)'s business.
//!
//! "fixed" below means inside an archive (of which some can be changed a little: "changeable") or listed from the index in a folder Windows keeps closed: nothing changes
//! there, so what would is greyed out or left off, and the menu ends with a note saying why. "kept" adds a server's
//! shares: what is in one changes, but only the server renames, moves and deletes the share itself.

mod more;
mod rows;
mod submenus;

pub(super) use submenus::open_in_menu;
use submenus::{marks_menu, recycled_menu, swatches};

use super::data::MenuData;

use super::ItemRows;
use super::event::MenuEvent;
use super::kinds::{can_backdrop, can_rotate, in_shell, kept_by, on_a_drive, on_disk};
use super::quick;
use super::spec::{Command, Entry, Node, Task, separator, visible_items};
use crate::explorer::is_disk_image;
use crate::explorer::same_item;
use crate::kit::prelude::*;
use crate::{notices, t};
use glint_core::shellmenu::Subject;
use glint_model::entries::{
    CloudState, FileEntry, InArchive, attr, cloud_state, is_archive_file, is_archived, is_browsable, is_closed,
    is_cloud_file, is_on_device, is_recycled,
};
use glint_model::location::Location;
use glint_model::paths::{Keeper, device_name, into_text, same_path};
use std::path::PathBuf;

/// The pictures Windows' text recognition reads.
const TEXT_PICTURES: &[&str] = &["png", "jpg", "jpeg", "jpe", "bmp", "gif", "tif", "tiff", "webp", "avif"];

/// The facts about the pane the items are in. Built by the host from the explorer, the saved state and
/// [`MenuData`]; tests build it by hand.
#[derive(Clone, Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "each is a fact of its own")]
pub struct ItemCtx {
    /// The pane, for "Open in the other pane" and for which side Compare puts a file.
    pub pane: usize,
    /// The folder shown (`path`).
    pub folder: String,
    /// A search's results are shown (`find`).
    pub find: bool,
    /// The archive the folder is in.
    pub archive: Option<InArchive>,
    /// Another pane is shown beside this one.
    pub split: bool,
    /// A folder is opened side by side in this tab. False in dual-pane view, where that is the other pane.
    pub tiles: bool,
    /// The other pane's folder, when there is one to copy or move into: its display name.
    pub other_folder: Option<String>,
    /// That folder is in an archive, which takes copies and no moves.
    pub other_archive: bool,
    /// The files chosen in the other pane, on disk.
    pub other_selected: Vec<FileEntry>,
    /// The other pane's folder and the files in it, when it has no search or archive shown.
    pub other_listing: Option<(String, std::sync::Arc<[FileEntry]>)>,
    /// The pinned folders (`pinned`).
    pub pinned: Vec<Location>,
    /// The editor Settings names (`editorPath`), empty when none is named.
    pub editor_path: PathBuf,
    /// What the editor is called ("Code" for `...\Code.exe`).
    pub editor_name: String,
    /// The lists from [`MenuData`].
    pub data: MenuData,
    /// What was found out about the one target: decides the rows that depend on it.
    pub probed: Option<glint_model::aware::Probed>,
    /// The targets Windows is known to have marked as downloaded from the internet. A file whose mark isn't known
    /// yet isn't in it.
    pub blocked: Vec<PathBuf>,
    /// The app shows the properties of several items together.
    pub properties_together: bool,
    /// The rows of the app that embeds the menu.
    pub own: ItemRows,
}

/// What the menu's parts share: the items and what was worked out about them.
struct Facts<'a> {
    targets: &'a [FileEntry],
    c: &'a ItemCtx,
    one: Option<&'a FileEntry>,
    paths: Vec<String>,
    folders: Vec<&'a FileEntry>,
    archived: Option<InArchive>,
    closed: bool,
    fixed: bool,
    why_fixed: Option<SharedString>,
    /// The phone, the camera or the player that the items are on: only Windows' shell reaches them there.
    device: Option<&'a str>,
    /// Who alone changes one of the items: the server that shares it, or the phone whose storage it is.
    keeper: Option<Keeper<'a>>,
    kept: bool,
    why_kept: Option<SharedString>,
    why_no_other: Option<SharedString>,
    rotatable: Vec<&'a FileEntry>,
    /// The files whose "downloaded from the internet" mark can be taken off.
    blocked: Vec<&'a FileEntry>,
    /// Set when every item is a cloud-synced file on this device.
    cloud: Option<Cloud>,
    pair: Option<(&'a FileEntry, &'a FileEntry)>,
    other_chosen: Option<&'a FileEntry>,
    namesake: Option<&'a FileEntry>,
    n: usize,
    archive_file: Option<&'a FileEntry>,
    folder_one: Option<&'a FileEntry>,
}

/// What a cloud-synced selection is, as far as its menu goes.
#[derive(Clone, Copy)]
struct Cloud {
    /// Always kept on this device.
    kept: bool,
    /// Online only already.
    freed: bool,
}

impl<'a> Facts<'a> {
    /// Whether the archive that they are in can be changed: they can be renamed and deleted in it, and folders take files.
    fn changeable(&self) -> bool {
        self.archived.as_ref().is_some_and(InArchive::changeable)
    }

    /// Works out what the menu's parts share from the items and the pane they are in.
    fn new(targets: &'a [FileEntry], c: &'a ItemCtx) -> Self {
        let one: Option<&FileEntry> = match targets {
            [only] => Some(only),
            _ => None,
        };
        let paths: Vec<String> = targets.iter().map(path_text).collect();
        // Archives open like folders: in a new tab too.
        let folders: Vec<&FileEntry> = targets.iter().filter(|e| e.dir || is_archive_file(e)).collect();
        // Inside an archive little changes, and in some nothing: what can't be done is greyed out, and opening a file
        // extracts it.
        let archived = targets.iter().any(is_archived).then(|| c.archive.clone()).flatten();
        // Listed from the index (Windows keeps their folder closed): nothing changes, and only folders open.
        let closed = targets.iter().any(is_closed);
        let fixed = archived.is_some() || closed;
        let changeable = archived.as_ref().is_some_and(InArchive::changeable);
        // Why what changes things is greyed out: the first cause that holds.
        let why_fixed: Option<SharedString> = if changeable {
            Some(not_in_archive())
        } else if archived.is_some() {
            Some(archive_is_fixed())
        } else if closed {
            Some(t!("Windows keeps this folder closed"))
        } else {
            None
        };
        let on_device = targets.iter().find(|e| is_on_device(e));
        let device = on_device.and_then(|e| e.path.to_str()).and_then(device_name);
        let in_reach = !fixed && device.is_none();
        let keeper = targets.iter().find_map(kept_by);
        let kept = fixed || keeper.is_some();
        let why_kept = why_fixed.clone().or_else(|| keeper.map(notices::kept_by));
        let why_no_other = Some(t!("The other pane shows nothing that can take items"));
        let rotatable: Vec<&FileEntry> = if fixed {
            Vec::new()
        } else {
            targets.iter().filter(|e| can_rotate(e)).collect()
        };
        // Windows marks downloaded files, not folders, and inside an archive or a closed folder the mark stays.
        let blocked: Vec<&FileEntry> = if fixed {
            Vec::new()
        } else {
            targets
                .iter()
                .filter(|e| !e.dir && c.blocked.contains(&e.path))
                .collect()
        };
        // OneDrive and other cloud-synced items: always kept on this device (or not), or freed up.
        let cloud = (!fixed && targets.iter().all(|e| on_disk(e) && is_cloud_file(e))).then(|| Cloud {
            kept: targets.iter().all(|e| e.attrs & attr::PINNED != 0),
            freed: targets
                .iter()
                .all(|e| !e.dir && cloud_state(e) == Some(CloudState::Online)),
        });
        // Two files side by side: the two chosen in this pane, the one chosen here against the one chosen in the
        // other pane, or its namesake in the other pane.
        let pair = match targets {
            [a, b] if in_reach && !a.dir && !b.dir => Some((a, b)),
            _ => None,
        };
        let other_chosen = match (one, c.other_selected.as_slice()) {
            (Some(e), [chosen]) if c.split && !e.dir && in_reach && !same_item(&e.path, &chosen.path) => Some(chosen),
            _ => None,
        };
        let namesake_entry = one.filter(|e| !e.dir && in_reach && c.split).and_then(|e| {
            let (other_path, entries) = c.other_listing.as_ref()?;
            if same_path(&c.folder, other_path) {
                return None;
            }
            entries.iter().find(|o| !o.dir && o.lower == e.lower && on_disk(o))
        });
        let namesake = namesake_entry.filter(|n| !other_chosen.is_some_and(|chosen| same_item(&chosen.path, &n.path)));

        let n = targets.len();
        let archive_file = one.filter(|e| is_archive_file(e));
        let folder_one = one.filter(|e| e.dir);
        Facts {
            targets,
            c,
            one,
            paths,
            folders,
            archived,
            closed,
            fixed,
            why_fixed,
            device,
            keeper,
            kept,
            why_kept,
            why_no_other,
            rotatable,
            blocked,
            cloud,
            pair,
            other_chosen,
            namesake,
            n,
            archive_file,
            folder_one,
        }
    }

    /// Whether a tool can work on the items where they are: they are in no archive, no closed folder and on no phone.
    fn in_reach(&self) -> bool {
        !self.fixed && self.device.is_none()
    }

    /// Whether another app opens a copy of the item, as it can't reach the item itself.
    fn opens_a_copy(&self) -> bool {
        self.archived.is_some() || self.device.is_some()
    }

    /// The other pane shows a folder that can take items.
    fn other(&self) -> bool {
        self.c.other_folder.is_some()
    }

    /// The items' paths, for the events that act on the items themselves.
    fn target_paths(&self) -> Vec<PathBuf> {
        self.targets.iter().map(|e| e.path.clone()).collect()
    }

    /// The one item is a folder or an archive, which open in place.
    fn browses(&self) -> bool {
        self.one.is_some_and(|e| e.dir || is_archive_file(e))
    }

    /// The app Windows opens the one item in, when Open hands it to an app and the probe has returned the app's
    /// name. Glint opens folders and archives itself and mounts disk images, a program runs, a shortcut opens its
    /// target (whose app isn't known), and a file in an archive or a closed folder isn't opened where it is.
    fn opens_in(&self) -> Option<&str> {
        self.one
            .filter(|e| {
                !e.dir
                    && on_disk(e)
                    && !is_archive_file(e)
                    && !is_disk_image(e)
                    && !is_program(&e.name)
                    && !matches!(e.ext(), "lnk" | "url")
            })
            .and(self.c.probed.as_ref())
            .and_then(|probed| probed.opens_with.as_deref())
    }

    /// The one item is pinned to the sidebar.
    fn pinned(&self) -> bool {
        self.one.is_some_and(|e| {
            let place = Location::from_path(&e.path);
            self.c.pinned.iter().any(|pin| pin.same(&place))
        })
    }
}

/// The menu for `targets` (never empty).
pub fn item_menu(targets: &[FileEntry], c: &ItemCtx) -> Vec<Node> {
    if targets.is_empty() {
        return Vec::new();
    }
    if targets.iter().any(is_recycled) {
        return visible_items(recycled_menu(targets).into_iter().flatten().collect());
    }
    let f = Facts::new(targets, c);

    // Quick-action icon bar at the top, in Windows 11's order.
    let strip = f.quick_strip();
    let mut m: Vec<Option<Node>> = Vec::new();
    m.push(Some(Node::Strip(strip)));
    // The labels' dots, right under the strip; an item that can't be marked has none, nor has a PC with no labels.
    if !f.kept && f.in_reach() && !c.data.labels.is_empty() {
        m.push(Some(swatches(&f.paths, &c.data)));
    }

    f.lead_open_rows(&mut m);
    f.lead_app_rows(&mut m);
    m.extend(c.own.open.iter().cloned().map(Some));
    f.custom_rows(&mut m);

    // A section is a heading, the kind's most used rows, and "More … tools" with the rest. A mixed selection
    // gets each kind's section; what can't apply to anything chosen isn't there.
    m.extend(f.kind_sections());
    m.extend(c.own.kinds.iter().cloned().map(Some));
    m.push(Some(separator()));

    f.organize_rows(&mut m);
    f.compress_and_compare_rows(&mut m);
    m.extend(c.own.organize.iter().cloned().map(Some));

    let mut more: Vec<Option<Node>> = c.own.more.iter().cloned().map(Some).collect();
    f.more_file_rows(&mut more);
    f.more_tool_rows(&mut more);
    m.push(Node::more(more));
    m.push(Some(separator()));

    f.end_rows(&mut m);
    visible_items(m.into_iter().flatten().collect())
}

/// The row a marks file's menu is given after the rows it leads with: Import marks… from that file.
pub(super) fn import_marks_row(path: &str, name: &str) -> Option<Node> {
    if !super::kinds::is_marks_file(name) {
        return None;
    }
    let entry = Entry::ask(
        t!("Import marks…"),
        IconName::FileUp,
        MenuEvent::ImportMarks {
            source: Some(path.to_string()),
        },
    );
    Some(Node::Item(entry))
}

/// Why something is greyed out in an archive that can be changed.
pub(super) fn not_in_archive() -> SharedString {
    t!("Not possible inside an archive")
}

/// Why everything that changes something is greyed out in an archive that can't be.
pub(super) fn archive_is_fixed() -> SharedString {
    t!("This archive can't be changed")
}

/// The note that ends a menu in an archive that can't be changed: why what changes things is greyed out.
pub(super) fn read_only_note() -> Node {
    Entry::note(t!("Read-only: inside an archive"), IconName::PencilOff).node()
}

/// The row that Windows' own menu for `subject` hangs from.
pub(super) fn windows_menu_row(subject: Subject) -> Node {
    Entry::task(t!("Show more options"), IconName::Ellipsis, Task::WindowsMenu(subject)).node()
}

/// In a folder listed from the index: why nothing opens or changes.
pub(super) fn closed_note() -> Node {
    Entry::note(t!("Read-only: Windows keeps this folder closed"), IconName::FolderLock).node()
}

/// The note that ends the menu of a server's shares and of a phone's storages, and of the list of them: why what changes
/// them is greyed out.
pub(super) fn keeper_note(keeper: Keeper<'_>) -> Node {
    let icon = match keeper {
        Keeper::Server(_) => IconName::Server,
        Keeper::Device(_) => IconName::Smartphone,
    };
    Entry::note(notices::list_of(keeper), icon).node()
}

/// Whether Windows' own menu has these: on disk or on a phone (not in an archive or the Recycle Bin), and all
/// in one folder.
pub fn shell_menu_fits(targets: &[FileEntry]) -> bool {
    let Some(first) = targets.first() else { return false };
    let folder = first.path.parent();
    targets.iter().all(in_shell)
        && targets.iter().all(|t| match (t.path.parent(), folder) {
            (Some(a), Some(b)) => same_item(a, b),
            (a, b) => a == b,
        })
}

/// A program or script Windows can run as administrator: `/\.(exe|bat|cmd|com|msc)$/i`.
fn is_program(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".exe", ".bat", ".cmd", ".com", ".msc"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn entry_node(entry: Entry) -> Node {
    Node::Item(entry)
}

/// The path of `entry` for the events, which carry paths as text.
fn path_text(entry: &FileEntry) -> String {
    into_text(entry.path.clone())
}
