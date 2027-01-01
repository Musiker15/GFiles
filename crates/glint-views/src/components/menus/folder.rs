//! The menu of a folder: the one shown (right-click on empty space), a place in the sidebar, a tile of This PC.
//!
//! [`folder_menu`] reads and returns data, like [`item_menu`](super::item::item_menu). In an archive what would
//! change it is greyed out, as it is in a folder Windows keeps this account out of ([`FolderView::no_access`]),
//! where Get access comes first and what needs to read the folder goes, unless the index listed it
//! ([`FolderView::from_index`]). A server's list of shares is no folder on a disk: what needs one goes, and only the
//! server adds to it. So is a phone, whose storages are its own, and what is on it.

use super::data::MenuData;
use super::event::MenuEvent;
use super::item::{
    archive_is_fixed, closed_note, keeper_note, not_in_archive, open_in_menu, read_only_note, windows_menu_row,
};
use super::kinds::on_a_drive;
use super::spec::{Command, Entry, Node, Run, Task, separator, visible_items, when};
use super::{NoCleanup, custom, quick, why_not_clean_up};
use crate::components::arrange::Arranged;
use crate::explorer::{NoAccess, Tab, TabId};
use crate::kit::prelude::*;
use crate::{i18n, notices, t};
use glint_core::shellmenu::Subject;
use glint_model::custom::Menu;
use glint_model::entries::{InArchive, Sort, SortKey};
use glint_model::grid::{TILE_SIZES, TileSize};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_model::habits::habits;
use glint_model::location::Location;
use glint_model::paths::{Keeper, is_folder_path};
use glint_model::sidebar::{SidebarPart, SidebarSection};
use glint_model::store::ViewMode;
use std::path::{Path, PathBuf};

/// What is known of the folder when it is the one open in a pane.
#[derive(Clone, Debug, Default)]
pub struct FolderView {
    /// A search's results are shown.
    pub find: bool,
    /// The archive the folder is in.
    pub archive: Option<InArchive>,
    /// Why Windows keeps the folder closed to this account, if it does.
    pub no_access: Option<NoAccess>,
    /// The index listed the folder though it is closed.
    pub from_index: bool,
    /// The tab, for Get access.
    pub tab: Option<TabId>,
    /// In the Recycle Bin: "Restore all items" or "Restore the N items shown", and the paths it restores.
    pub restore_shown: Option<(SharedString, Vec<PathBuf>)>,
    /// How the folder is shown now: what View, Sort by and Group by tick.
    pub look: Look,
    /// The same where an app offers every column, with what else the list could be sorted and grouped by.
    pub arranged: Option<Arranged>,
}

/// How a pane shows its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub view: ViewMode,
    pub sort: Sort,
    pub group: GroupBy,
    pub hidden: bool,
    pub preview: bool,
    pub tile: TileSize,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            view: ViewMode::List,
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            group: GroupBy::None,
            hidden: false,
            preview: true,
            tile: TileSize::Medium,
        }
    }
}

/// A remote connection whose top folder the menu is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
}

/// What the folder menu reads besides the folder.
#[derive(Clone, Debug, Default)]
pub struct FolderCtx {
    /// The pinned folders.
    pub pinned: Vec<Location>,
    /// The folder is open in a pane (`current`), with what is known of it.
    pub view: Option<FolderView>,
    /// The connection, when the folder is a remote's top.
    pub remote: Option<Connection>,
    /// The lists from [`MenuData`].
    pub data: MenuData,
    /// Files or folders are on the clipboard: Paste as link is offered.
    pub files_on_clipboard: bool,
    /// Whether there are files on it that their program has yet to make: they can be pasted, and not linked.
    pub files_to_come: bool,
    /// Where in the sidebar the menu was opened on it, if it was there.
    pub seat: SidebarSeat,
    /// The pane that the folder can be opened beside, in the same tab: the active one.
    pub beside: Option<usize>,
    /// The rows of the app that embeds the menu, for the end of "New".
    pub own_new: Vec<Node>,
}

/// Where in the sidebar a place is, for what its menu can do with it there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarSeat {
    /// What of the sidebar it is, when it can be hidden there.
    pub part: Option<SidebarPart>,
    /// The pinned place above it in its section, when it is a pinned one itself: it can take that one's place.
    pub above: Option<Location>,
    /// The one below it.
    pub below: Option<Location>,
    /// The other section that it can be put in, when it is a pinned place: Quick access, or back from there.
    pub elsewhere: Option<SidebarSection>,
}

/// "Undo", saying what it takes back.
pub(super) fn undo_label(data: &MenuData) -> SharedString {
    match &data.undo {
        Some(what) => notices::undo::command(what),
        None => t!("Undo"),
    }
}

/// What the parts of a folder's menu share: the folder and what was worked out about where it is.
struct Facts<'a> {
    place: &'a Location,
    folder: &'a str,
    current: bool,
    c: &'a FolderCtx,
    view: Option<&'a FolderView>,
    find: bool,
    archive: Option<InArchive>,
    /// Windows keeps this account out of the folder (the open one).
    shut: Option<Shut>,
    in_archive: bool,
    /// Who alone changes the list of folders that it is: the server that shares them, or the phone whose storages they are.
    keeper: Option<Keeper<'a>>,
}

/// What is known of a folder Windows keeps this account out of.
#[derive(Clone, Copy)]
struct Shut {
    /// Its listing didn't come from the index, so there is nothing to list.
    unlisted: bool,
    /// Glint can ask Windows to give the account access.
    can_get: bool,
}

impl<'a> Facts<'a> {
    /// Works out what the menu's parts share about the folder, given the folder's view if it is the open one.
    fn new(
        place: &'a Location,
        folder: &'a str,
        current: bool,
        c: &'a FolderCtx,
        view: Option<&'a FolderView>,
    ) -> Self {
        let find = view.is_some_and(|v| v.find);
        let archive = view.and_then(|v| v.archive.clone());
        let shut = view.and_then(|v| v.no_access).map(|no_access| Shut {
            unlisted: !view.is_some_and(|v| v.from_index),
            can_get: !no_access.remote && !no_access.refused,
        });
        // A pinned folder can be inside an archive too.
        let in_archive = archive.is_some() || place.in_archive_path();
        Facts {
            place,
            folder,
            current,
            c,
            view,
            find,
            archive,
            shut,
            in_archive,
            keeper: place.keeper(),
        }
    }

    fn pinned(&self) -> bool {
        self.c.pinned.iter().any(|pin| pin.same(self.place))
    }

    fn is_shut(&self) -> bool {
        self.shut.is_some()
    }

    fn unlisted(&self) -> bool {
        self.shut.is_some_and(|shut| shut.unlisted)
    }

    fn can_get(&self) -> bool {
        self.shut.is_some_and(|shut| shut.can_get)
    }

    /// The folder can be read as one on a disk: it isn't in an archive, on a phone or a server's list of shares,
    /// and Windows lets the account in.
    fn reads(&self) -> bool {
        !self.in_archive && !self.is_shut() && !self.place.is_on_device() && self.keeper.is_none()
    }

    /// What Windows' own menu is for here: the empty space in the folder that is open, and any other as an item. None where
    /// Windows can't read it, and in a place that is no folder on a disk.
    fn windows_menu(&self) -> Option<Subject> {
        let of = if self.current { Subject::space } else { Subject::place };
        (self.place.is_folder_path() && self.reads()).then(|| of(self.folder_path()))
    }

    /// Whether the folder open in the pane is in an archive that can be changed.
    fn changeable(&self) -> bool {
        self.archive.as_ref().is_some_and(InArchive::changeable)
    }

    /// Why no files are pasted into the folder and no folder is made in it: as [`Self::why_not`], but an archive that can
    /// be changed takes both.
    fn why_no_paste(&self) -> Option<SharedString> {
        if !self.changeable() {
            return self.why_not();
        }
        self.find.then(why_find)
    }

    /// Why nothing is put in the folder: the first cause that holds (inside an archive, a folder Windows keeps closed,
    /// a server's list of shares or a phone's of its storages, a search's results shown). None when it takes what is put in
    /// it.
    fn why_not(&self) -> Option<SharedString> {
        if self.changeable() {
            Some(not_in_archive())
        } else if self.archive.is_some() {
            Some(archive_is_fixed())
        } else if self.in_archive {
            // A pinned one, of which only the name is known.
            Some(t!("Open the archive to change what is in it"))
        } else if self.is_shut() {
            Some(why_shut())
        } else if let Some(keeper) = self.keeper {
            Some(notices::kept_by(keeper))
        } else if self.find {
            Some(why_find())
        } else {
            None
        }
    }
}

/// Why Windows doesn't let anything be read or changed in the folder.
fn why_shut() -> SharedString {
    t!("Windows keeps this folder closed")
}

/// Why what is about the folder waits while a search's results are shown in its place.
fn why_find() -> SharedString {
    t!("Not while a search's results are shown")
}

/// What Windows' own menu is for on the empty space of the folder that `tab` shows, where [`folder_menu`] has a row for it.
pub(super) fn space_shown(tab: &Tab) -> Option<Subject> {
    let view = FolderView {
        archive: tab.archive().cloned(),
        no_access: tab.no_access().copied(),
        ..FolderView::default()
    };
    let (folder, ctx) = (tab.location.text(), FolderCtx::default());
    Facts::new(&tab.location, &folder, true, &ctx, Some(&view)).windows_menu()
}

/// The menu of `folder`. `current` is the folder open in a pane (right-click on empty space) rather than a
/// place or a tile.
#[must_use]
pub fn folder_menu(place: &Location, current: bool, c: &FolderCtx) -> Vec<Node> {
    let view = c.view.as_ref().filter(|_| current);
    if place.is_this_pc() {
        let refresh = Entry::task(t!("Refresh"), IconName::RotateCw, Task::RefreshDrives);
        let rows = vec![
            when(!current, || Node::Item(open_entry(place))),
            when(!current, || Node::Item(open_in_new_tab_entry(place))),
            when(!current, separator),
            Some(refresh.hint_of(Command::Refresh).node()),
        ];
        return visible_items(rows.into_iter().flatten().collect());
    }
    // What is there is on a page, not in a folder.
    if place.is_network() {
        let rows = [
            when(!current, || Node::Item(open_entry(place))),
            when(!current, || Node::Item(open_in_new_tab_entry(place))),
        ];
        return visible_items(rows.into_iter().flatten().collect());
    }
    // The Recycle Bin: its items go back, or for good.
    // The rows name the folder by its text.
    let folder = place.text();
    if place.is_recycle_bin() {
        return recycle_bin_menu(place, current, c, view);
    }

    let f = Facts::new(place, &folder, current, c, view);

    let strip = f.strip_entries();
    let mut m: Vec<Option<Node>> = f.top_rows(strip);
    let look = view.map(|v| v.look.clone());
    // How the folder is shown, sorted and grouped: the dock's and the header's choices, by the same actions.
    if let Some(look) = &look {
        m.push(Some(view_menu(look)));
        if let Some(arranged) = view.and_then(|v| v.arranged.as_ref()) {
            m.extend(arranged_menus(arranged).map(Some));
        } else {
            m.push(Some(sort_menu(look.sort)));
            m.push(Some(group_menu(look.group)));
        }
        m.push(Some(separator()));
    }
    f.place_rows(&mut m);

    m.push(Node::more(f.more_rows()));
    m.push(Some(separator()));
    f.end_rows(&mut m);
    visible_items(m.into_iter().flatten().collect())
}

/// Pin to sidebar, or Unpin when it is pinned.
fn pin_entry(pinned: bool, place: &Location) -> Entry {
    Entry::task(
        if pinned {
            t!("Unpin from sidebar")
        } else {
            t!("Pin to sidebar")
        },
        if pinned { IconName::PinOff } else { IconName::Pin },
        Task::TogglePin(place.clone()),
    )
    .active(pinned)
}

/// A pinned place's own name in the sidebar: from the place's menu (in the rail, or a tile), not the folder's.
fn name_pin_row(pinned: bool, current: bool, place: &Location) -> Option<Node> {
    when(pinned && !current, || {
        Node::Item(Entry::task(
            t!("Rename in sidebar…"),
            IconName::PenLine,
            Task::NamePin(place.clone()),
        ))
    })
}

/// A pinned place up or down among the others in the sidebar, or to another section, from its own menu there.
fn move_pin_rows(place: &Location, seat: &SidebarSeat) -> [Option<Node>; 3] {
    let row = |label, icon, target: &Option<Location>| {
        let target = target.clone()?;
        let place = place.clone();
        Some(Entry::task(label, icon, Task::MovePin { place, target }).node())
    };
    let elsewhere = seat.elsewhere.and_then(|section| {
        let label = match section {
            SidebarSection::QuickAccess => t!("Move to Quick access"),
            SidebarSection::Pinned => t!("Move to Pinned"),
            SidebarSection::Network => t!("Move to Network"),
            _ => return None,
        };
        let place = place.clone();
        Some(Entry::task(label, IconName::PanelLeft, Task::PutPin { place, section }).node())
    });
    [
        row(t!("Move up in sidebar"), IconName::ArrowUp, &seat.above),
        row(t!("Move down in sidebar"), IconName::ArrowDown, &seat.below),
        elsewhere,
    ]
}

/// Takes a place Glint put in the sidebar out of it, from the place's own menu there.
fn hide_row(part: Option<&SidebarPart>) -> Option<Node> {
    let part = part?.clone();
    Some(Entry::task(t!("Hide from sidebar"), IconName::EyeOff, Task::HideInSidebar(part)).node())
}

fn copy_path_entry(folder: &str) -> Entry {
    Entry::task(
        t!("Copy path"),
        IconName::ClipboardCopy,
        Task::CopyText {
            text: folder.to_string(),
            paths: 1,
        },
    )
}

fn refresh_entry() -> Entry {
    Entry::command(t!("Refresh"), IconName::RotateCw, Command::Refresh)
}

fn select_all_entry(disabled: bool) -> Entry {
    Entry::command(t!("Select all"), IconName::ListChecks, Command::SelectAll)
        .disabled_because(disabled, Some(&why_shut()))
}

fn undo_entry(c: &FolderCtx) -> Entry {
    Entry::command(undo_label(&c.data), IconName::Undo2, Command::Undo)
        .disabled_because(c.data.undo.is_none(), Some(&t!("Nothing to undo")))
}

/// A Windows share's connection (at its own path, read and write): edited and removed from its top's menu.
fn connection_row(c: &FolderCtx, label: SharedString, icon: IconName, event: fn(String) -> MenuEvent) -> Option<Node> {
    c.remote
        .as_ref()
        .map(|r| Entry::ask(label, icon, event(r.id.clone())).node())
}

/// The Recycle Bin's menu: its items go back, or for good.
fn recycle_bin_menu(place: &Location, current: bool, c: &FolderCtx, view: Option<&FolderView>) -> Vec<Node> {
    let arranged = view.and_then(|v| v.arranged.as_ref()).map(arranged_menus);
    let [sort, group] = arranged.map_or([None, None], |menus| menus.map(Some));
    let m: Vec<Option<Node>> = vec![
        when(!current, || Node::Item(open_entry(place))),
        when(!current, || Node::Item(open_in_new_tab_entry(place))),
        hide_row(c.seat.part.as_ref()),
        view.and_then(|v| v.restore_shown.as_ref()).map(|(label, paths)| {
            Entry::ask(
                label.clone(),
                IconName::RotateCcw,
                MenuEvent::Restore { paths: paths.clone() },
            )
            .node()
        }),
        when(current && view.is_some(), || Node::Item(select_all_entry(false))),
        when(current, || Node::Item(undo_entry(c))),
        when(current, || Node::Item(refresh_entry())),
        sort,
        group,
        Some(separator()),
        Some(
            Entry::ask(t!("Empty the Recycle Bin"), IconName::Trash, MenuEvent::EmptyRecycleBin)
                .danger(true)
                .node(),
        ),
    ];
    visible_items(m.into_iter().flatten().collect())
}

impl Facts<'_> {
    /// The folder's path, every unit of it, for what acts on the folder itself.
    fn folder_path(&self) -> PathBuf {
        self.place.to_path_buf()
    }

    /// The strip: Paste, Undo, Copy path, Pin and Refresh.
    fn strip_entries(&self) -> Vec<Entry> {
        let Facts { folder, current, c, .. } = *self;
        let (pinned, why_not) = (self.pinned(), self.why_no_paste());
        let mut strip: Vec<Entry> = Vec::new();
        strip.push(
            if current {
                Entry::command(t!("Paste"), IconName::ClipboardPaste, Command::Paste)
            } else {
                Entry::ask(
                    t!("Paste into folder"),
                    IconName::ClipboardPaste,
                    MenuEvent::PasteInto {
                        folder: self.folder_path(),
                    },
                )
            }
            .disabled_because(why_not.is_some(), why_not.as_ref()),
        );
        if current {
            strip.push(undo_entry(c));
        }
        strip.push(copy_path_entry(folder));
        // A Windows share's connection is in the sidebar already: its top has no pin. Neither has a folder on a phone, which
        // Quick access doesn't take.
        if c.remote.is_none() && (pinned || !self.place.is_on_device()) {
            strip.push(pin_entry(pinned, self.place));
        }
        if current {
            strip.push(refresh_entry());
        }
        strip
    }

    /// The rows before the first line: the strip, access, Open, the connection, New, Paste and Select all.
    fn top_rows(&self, strip: Vec<Entry>) -> Vec<Option<Node>> {
        let Facts {
            place,
            folder,
            current,
            c,
            view,
            ..
        } = *self;
        let (pinned, unlisted, can_get) = (self.pinned(), self.unlisted(), self.can_get());
        let (why_not, why_no_paste) = (self.why_not(), self.why_no_paste());
        // A phone takes an empty folder, and no file that an app makes.
        let new_menu = when(current && !place.is_on_device(), || Node::Menu {
            label: t!("New"),
            icon: Some(IconName::FilePlus),
            disabled: why_not.is_some(),
            items: new_items(folder, c),
        });
        vec![
            Some(Node::Strip(strip)),
            when(can_get, || {
                Node::Item(Entry::task(
                    t!("Get access"),
                    IconName::ShieldCheck,
                    Task::GetAccess(view.and_then(|v| v.tab)),
                ))
            }),
            when(can_get, || Node::Separator),
            when(!current, || Node::Item(open_entry(place))),
            when(!current, || Node::Item(open_in_new_tab_entry(place))),
            c.beside.filter(|_| !current).map(|from| {
                Entry::task(
                    t!("Open side by side"),
                    IconName::Columns2,
                    Task::OpenSideBySide {
                        paths: vec![place.clone()],
                        from,
                    },
                )
                .node()
            }),
            name_pin_row(pinned, current, place),
            hide_row(c.seat.part.as_ref()),
            connection_row(c, t!("Edit the connection…"), IconName::PlugZap, |id| {
                MenuEvent::EditConnection { id }
            }),
            connection_row(c, t!("Remove the connection…"), IconName::Trash, |id| {
                MenuEvent::RemoveConnection { id }
            }),
            when(current, || {
                Node::Item(
                    Entry::command(t!("New folder"), IconName::FolderPlus, Command::NewFolder)
                        .disabled_because(why_no_paste.is_some(), why_no_paste.as_ref()),
                )
            }),
            new_menu,
            when(current && (c.files_on_clipboard || c.files_to_come), || {
                Node::Item(
                    Entry::command(t!("Paste"), IconName::ClipboardPaste, Command::Paste)
                        .disabled_because(why_no_paste.is_some(), why_no_paste.as_ref()),
                )
            }),
            when(current && view.is_some(), || Node::Item(select_all_entry(unlisted))),
            Some(separator()),
        ]
    }

    /// The rows after the view menus: Terminal and the commands the person added, then Search here and Folder sizes.
    fn place_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            place,
            folder,
            current,
            c,
            find,
            keeper,
            ..
        } = *self;
        let (unlisted, reads) = (self.unlisted(), self.reads());
        m.push(when(reads, || {
            Node::Item(Entry::task(
                t!("Open in Terminal"),
                IconName::SquareTerminal,
                Task::OpenTerminal(place.clone()),
            ))
        }));
        // Recent and the Gallery are places with no folder for a program to start in.
        if reads && place.is_folder_path() {
            let rows = custom::rows(&c.data.custom, Menu::Folder, || custom::folder(self.folder_path()));
            if !rows.is_empty() {
                m.extend(rows);
                m.push(Some(separator()));
            }
        }
        m.push(when(reads, || {
            Node::Item(Entry::ask(
                t!("Search here"),
                IconName::Search,
                MenuEvent::SearchText {
                    folder: folder.to_string(),
                },
            ))
        }));
        let has_sizes = current && keeper.is_none() && !place.is_on_device();
        m.push(when(has_sizes, || {
            let why = if unlisted { why_shut() } else { why_find() };
            Node::Item(
                Entry::ask(t!("Folder sizes"), IconName::HardDrive, MenuEvent::FolderSizes)
                    .disabled_because(find || unlisted, Some(&why)),
            )
        }));
        m.push(Some(self.clean_up_row()));
        m.push(Some(separator()));
    }

    /// Clean up…, near the folder's other tools: offered for a folder on a disk, and greyed with the reason for one
    /// it doesn't look in (an archive, a folder Windows keeps closed, a place, Windows' own folder).
    fn clean_up_row(&self) -> Node {
        let why = why_not_clean_up(
            self.place,
            self.in_archive,
            self.is_shut(),
            self.in_archive || self.is_shut(),
        );
        Entry::ask(
            t!("Clean up…"),
            IconName::BrushCleaning,
            MenuEvent::Cleanup {
                folder: self.folder.to_string(),
            },
        )
        .disabled_because(why.is_some(), why.map(NoCleanup::reason).as_ref())
        .node()
    }

    /// What the More submenu holds.
    fn more_rows(&self) -> Vec<Option<Node>> {
        let Facts {
            place,
            current,
            c,
            ref archive,
            ..
        } = *self;
        let (reads, why_not) = (self.reads(), self.why_not());
        // Neither the queue nor a link reaches a phone.
        let is_there = !place.is_on_device();
        let mut more: Vec<Option<Node>> = vec![
            Some(
                match &archive {
                    Some(archive) => Entry::ask(
                        t!("Show the archive in File Explorer"),
                        IconName::FolderSearch,
                        MenuEvent::RevealArchive {
                            archive: archive.outer.clone(),
                        },
                    ),
                    None => Entry::task(
                        t!("Open in File Explorer"),
                        IconName::FolderSearch,
                        Task::OpenInFileExplorer(place.clone()),
                    ),
                }
                .node(),
            ),
            Some(separator()),
        ];
        more.extend(move_pin_rows(place, &c.seat));
        more.push(Some(separator()));
        more.push(when(reads && !c.data.openers.is_empty(), || {
            open_in_menu(Path::new(&*place.os_text()), &c.data)
        }));
        more.push(Some(separator()));
        more.push(when(current && is_there, || {
            Node::Item(
                Entry::ask(
                    t!("Paste with the copy queue"),
                    IconName::ClipboardPaste,
                    MenuEvent::PasteQueued {
                        folder: self.folder_path(),
                    },
                )
                .disabled_because(why_not.is_some(), why_not.as_ref()),
            )
        }));
        more.push(when(c.files_on_clipboard && is_there, || {
            Node::Item(
                Entry::ask(
                    t!("Paste as link"),
                    IconName::Link,
                    MenuEvent::PasteAsLink {
                        folder: self.folder_path(),
                    },
                )
                .disabled_because(why_not.is_some(), why_not.as_ref()),
            )
        }));
        more.push(Some(separator()));
        self.history_rows(&mut more);
        more
    }

    /// What the More submenu holds about the folder's past: the Time Machine scrubber, what was moved or deleted
    /// there, previous versions, and the checks.
    fn history_rows(&self, more: &mut Vec<Option<Node>>) {
        let folder = self.folder;
        let reads = self.reads();
        let folder_path = is_folder_path(folder);
        more.push(when(reads && folder_path, || {
            Node::Item(Entry::ask(
                t!("Time Machine scrubber"),
                IconName::RotateCcwClock,
                MenuEvent::OpenTimeMachine {
                    folder: folder.to_string(),
                },
            ))
        }));
        more.push(when(reads, || {
            Node::Item(Entry::ask(
                t!("Moved and deleted here"),
                IconName::ClockArrowLeft,
                MenuEvent::History {
                    folder: folder.to_string(),
                },
            ))
        }));
        more.push(when(reads && on_a_drive(Path::new(folder)), || {
            Node::Item(Entry::ask(
                t!("Previous versions of this folder"),
                IconName::ArchiveRestore,
                MenuEvent::PreviousVersions {
                    path: folder.to_string(),
                },
            ))
        }));
        more.push(Some(separator()));
        more.push(Some(Node::menu(
            t!("Inspect & check"),
            IconName::ScanSearch,
            vec![when(reads, || {
                Node::Item(Entry::ask(
                    t!("Recent changes"),
                    IconName::FileClock,
                    MenuEvent::Timeline {
                        folder: folder.to_string(),
                    },
                ))
            })],
        )));
    }

    /// The end of the menu: Properties, which Windows has none of for a server, Windows' own menu, and the notes on why
    /// things are greyed out.
    fn end_rows(&self, m: &mut Vec<Option<Node>>) {
        let Facts {
            current,
            view,
            ref archive,
            keeper,
            ..
        } = *self;
        let is_server = matches!(keeper, Some(Keeper::Server(_)));
        // Nor of a folder in an archive that isn't open, whose own file isn't known here.
        let is_inside = archive.is_none()
            && matches!(self.place, Location::Archive { inside, .. } if !inside.trim_matches(['\\', '/']).is_empty());
        m.push(when(!is_server && !is_inside, || {
            if let Some(archive) = archive {
                Entry::task(
                    t!("Archive properties"),
                    IconName::Info,
                    // glint-core shows the properties of a path given as text.
                    Task::ShowProperties(archive.outer.clone()),
                )
            } else {
                let entry = Entry::task(
                    t!("Properties"),
                    IconName::Info,
                    Task::ShowProperties(self.folder_path()),
                );
                if current {
                    entry.hint_of(Command::Properties)
                } else {
                    entry
                }
            }
            .node()
        }));
        m.push(self.windows_menu().map(windows_menu_row));
        let from_index = view.is_some_and(|v| v.from_index);
        let fixed = archive.is_some() && !self.changeable();
        if fixed || from_index || keeper.is_some() {
            m.push(Some(separator()));
        }
        if fixed {
            m.push(Some(read_only_note()));
        }
        if from_index {
            m.push(Some(closed_note()));
        }
        if let Some(keeper) = keeper {
            m.push(Some(keeper_note(keeper)));
        }
    }
}

/// View: how the folder is shown, and what is shown of it. The dock's choices, by the same commands.
fn view_menu(look: &Look) -> Node {
    let choice = |label: SharedString, command: Command, on: bool| {
        let mut entry = Entry::command(label, IconName::Check, command).checked(on);
        entry.icon = None;
        Some(Node::Item(entry))
    };
    let tiles = look.view.zooms();
    let views = if habits().all_layouts {
        // The list with columns is the details here, and the names have its name.
        vec![
            (t!("Details"), Command::ListView, ViewMode::List),
            (t!("List"), Command::NamesView, ViewMode::Names),
            (t!("Cards"), Command::CardsView, ViewMode::Cards),
            (t!("Grid"), Command::GridView, ViewMode::Grid),
            (t!("Photos"), Command::PhotosView, ViewMode::Photos),
            (t!("Columns"), Command::ColumnsView, ViewMode::Columns),
            (t!("Tree"), Command::TreeView, ViewMode::Tree),
        ]
    } else {
        vec![
            (t!("List"), Command::ListView, ViewMode::List),
            (t!("Grid, with thumbnails"), Command::GridView, ViewMode::Grid),
            (t!("Columns"), Command::ColumnsView, ViewMode::Columns),
        ]
    };
    let mut items: Vec<Option<Node>> = views
        .into_iter()
        .map(|(label, command, view)| choice(label, command, look.view == view))
        .collect();
    // Tile sizes are for the grid and the photos.
    if tiles {
        items.push(Some(Node::Heading(t!("Tile size"))));
        items.push(Some(Node::Item(Entry::command(
            t!("Larger tiles"),
            IconName::ZoomIn,
            Command::GridLarger,
        ))));
        items.push(Some(Node::Item(Entry::command(
            t!("Smaller tiles"),
            IconName::ZoomOut,
            Command::GridSmaller,
        ))));
        for spec in TILE_SIZES {
            let mut entry = Entry::task(
                SharedString::from(glint_model::i18n::translate(i18n::language(), spec.label).to_string()),
                IconName::Check,
                Task::TileSize(spec.size),
            )
            .checked(spec.size == look.tile);
            entry.icon = None;
            items.push(Some(Node::Item(entry)));
        }
    }
    items.push(Some(separator()));
    items.push(choice(t!("Show hidden files"), Command::ToggleHidden, look.hidden));
    items.push(choice(t!("Preview pane"), Command::TogglePreview, look.preview));
    Node::menu(t!("View"), IconName::LayoutGrid, items)
}

/// Sort by: the columns the list's header sorts by, then which way.
fn sort_menu(sort: Sort) -> Node {
    let mut items: Vec<Option<Node>> = Vec::new();
    for (key, label) in [
        (SortKey::Name, t!("Name")),
        (SortKey::Modified, t!("Date modified")),
        (SortKey::Type, t!("Type")),
        (SortKey::Size, t!("Size")),
        (SortKey::Taken, t!("Date taken")),
    ] {
        let mut entry = Entry::task(label, IconName::Check, Task::SortBy(key)).checked(sort.key == key);
        entry.icon = None;
        items.push(Some(Node::Item(entry)));
    }
    items.push(Some(separator()));
    for (desc, label) in [(false, t!("Ascending")), (true, t!("Descending"))] {
        let mut entry = Entry::task(label, IconName::Check, Task::SortOrder { desc }).checked(sort.desc == desc);
        entry.icon = None;
        items.push(Some(Node::Item(entry)));
    }
    Node::menu(t!("Sort by"), IconName::ArrowUpDown, items)
}

/// Group by: what the list's headers divide it by.
fn group_menu(group: GroupBy) -> Node {
    let items = GROUP_BYS
        .iter()
        .map(|spec| {
            let mut entry = Entry::task(
                SharedString::from(glint_model::i18n::translate(i18n::language(), spec.label).to_string()),
                IconName::Check,
                Task::GroupBy(spec.by),
            )
            .checked(group == spec.by);
            entry.icon = None;
            Some(Node::Item(entry))
        })
        .collect();
    Node::menu(t!("Group by"), IconName::ListTree, items)
}

/// Sort by and Group by, where an app offers every column.
fn arranged_menus(arranged: &Arranged) -> [Node; 2] {
    let run = |how| Run::Do(Task::Arrange(how));
    let menu = |label, icon, items: Vec<Node>| Node::menu(label, icon, items.into_iter().map(Some).collect());
    [
        menu(t!("Sort by"), IconName::ArrowUpDown, arranged.sort_rows(run)),
        menu(t!("Group by"), IconName::ListTree, arranged.group_rows(run)),
    ]
}

fn open_entry(place: &Location) -> Entry {
    Entry::task(t!("Open"), IconName::FolderOpen, Task::Navigate(place.clone()))
}

fn open_in_new_tab_entry(place: &Location) -> Entry {
    Entry::task(
        t!("Open in new tab"),
        IconName::SquarePlus,
        Task::OpenInNewTabs(vec![place.clone()]),
    )
}

/// What New makes in `folder`, the open one: the quick folders, a text document, and the kinds of file Windows' New
/// menu has (Word, Excel, a zip…). Each kind shows its own icon (File Explorer's picture of it, from the kind's PNG),
/// or a plain new-file icon when it has none.
fn new_items(folder: &str, c: &FolderCtx) -> Vec<Node> {
    let data = &c.data;
    let mut items = quick::folder_rows(&data.quick_folders, folder, data.now);
    if !items.is_empty() {
        items.push(Node::Separator);
    }
    items.push(Node::Item(Entry::ask(
        t!("Text document"),
        IconName::FileText,
        MenuEvent::NewTextDocument,
    )));
    if !data.new_kinds.is_empty() {
        items.push(Node::Separator);
    }
    items.extend(data.new_kinds.iter().map(|kind| {
        Node::Item(
            Entry::ask(
                SharedString::from(kind.name.clone()),
                IconName::FilePlus,
                MenuEvent::NewOfKind { ext: kind.ext.clone() },
            )
            .with_picture(kind.icon.as_deref()),
        )
    }));
    if !c.own_new.is_empty() {
        items.push(Node::Separator);
    }
    items.extend(c.own_new.iter().cloned());
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::newmenu::NewKind;

    fn kind(ext: &str, name: &str, icon: Option<&glint_core::thumbs::Pixels>) -> NewKind {
        NewKind {
            ext: ext.into(),
            name: name.into(),
            icon: icon.cloned().map(std::sync::Arc::new),
            by_app: false,
        }
    }

    #[test]
    fn each_kind_in_the_new_menu_carries_its_own_icon() {
        let png = glint_core::thumbs::Pixels {
            width: 1,
            height: 1,
            bgra: vec![0, 0, 0, 255],
        };
        let data = MenuData {
            new_kinds: vec![
                kind(".docx", "Microsoft Word Document", Some(&png)),
                kind(".zip", "Zip", None),
            ],
            ..MenuData::default()
        };
        let c = FolderCtx {
            data,
            ..FolderCtx::default()
        };
        let nodes = new_items("C:\\x", &c);
        let entries: Vec<&Entry> = nodes
            .iter()
            .filter_map(|node| match node {
                Node::Item(entry) => Some(entry),
                _ => None,
            })
            .collect();
        assert_eq!(entries.len(), 3, "text document, then the two kinds");
        // The text document keeps its icon.
        assert!(entries[0].picture.is_none());
        assert!(entries[1].picture.is_some(), "Word has the picture File Explorer shows");
        assert_eq!(entries[1].icon, Some(IconName::FilePlus));
        // A kind with no icon falls back to the new-file icon.
        assert!(entries[2].picture.is_none());
    }
}
