//! The sidebar's own menus: the one of a section's title, the one of the empty part and the one of a library. A folder's
//! is the window's.

use super::model::{Item, Picture, Row, Section, Target};
use super::{Ask, FilesSidebar, place_of};
use crate::choices::{self, choices};
use crate::clouds::{self, Account};
use crate::connections::{self, State};
use crate::locked;
use crate::pin_groups;
use crate::sidebar::FilesSidebarEvent;
use crate::sources::opens_all;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_model::store::SavedSearch;
use glint_views::components::menus::{self, Entry, MenuViewEvent, Node, OpenMenu, Opens, Optional};
use glint_views::components::sidebar::pins;
use std::path::{Path, PathBuf};

/// What a row of these menus asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wish {
    /// This section shown, or not any more.
    Turn(Section),
    /// This section one place up, or down.
    Move(Section, bool),
    /// All sections where they usually are.
    Reorder,
    /// This pinned group opened, given another name, or taken off.
    Group(String),
    Rename(String),
    Unpin(String),
    /// This group of pinned folders: each of them in a tab, another name, one place up or down, or taken away.
    OpenFolders(String),
    RenameFolders(String),
    MoveFolders(String, bool),
    Ungroup(String),
    Open(Location),
    OpenInTab(Location),
    Properties(PathBuf),
    /// What this finds, listed.
    Show(SavedSearch),
    /// What this finds, opened.
    OpenAll(SavedSearch),
    /// This saved search taken out.
    Forget(Target),
    /// Something of a connection.
    Connection(Ask),
    /// Something of an open folder with a password.
    Locked(locked::Ask),
    /// `OneDrive` started.
    StartOneDrive(Account),
}

/// The menu of a folder of `OneDrive`'s, at `place` if someone is signed in, while it doesn't run.
fn of_one_drive(place: Option<&Location>, cx: &App) -> Vec<Node> {
    let account = place.map_or(Account::Missing, |_| Account::SignedIn);
    let start = Entry::pick(t!("Start OneDrive"), IconName::Cloud, Wish::StartOneDrive(account))
        .disabled(clouds::is_starting(account, cx));
    let mut rows = vec![start.node()];
    if let Some(place) = place {
        rows.push(Entry::pick(t!("Open"), IconName::FolderOpen, Wish::Open(place.clone())).node());
        if !choices(cx).menu_left_out.contains(Optional::NewTab.key()) {
            let tab = Wish::OpenInTab(place.clone());
            rows.push(Entry::pick(t!("Open in new tab"), IconName::SquarePlus, tab).node());
        }
    }
    rows
}

/// The rows that make a connection to a server or a cloud, and give a share a drive letter.
fn one_more() -> [Node; 2] {
    let row = |name, sign, ask| Entry::pick(name, sign, Wish::Connection(ask)).node();
    [
        row(t!("Connect to a server or cloud…"), IconName::PlugZap, Ask::Add),
        row(t!("Map network drive…"), IconName::HardDrive, Ask::Map),
    ]
}

/// The menu of the open folder with a password that is in `folder` on the disk and shown at `place`.
fn of_unlocked(folder: &Path, place: &Location, cx: &App) -> Vec<Node> {
    let row = |name, sign, ask: fn(PathBuf) -> locked::Ask| {
        Entry::pick(name, sign, Wish::Locked(ask(folder.to_path_buf()))).node()
    };
    let mut rows = vec![Entry::pick(t!("Open"), IconName::FolderOpen, Wish::Open(place.clone())).node()];
    if !choices(cx).menu_left_out.contains(Optional::NewTab.key()) {
        let tab = Wish::OpenInTab(place.clone());
        rows.push(Entry::pick(t!("Open in new tab"), IconName::SquarePlus, tab).node());
    }
    rows.extend([
        // For translators: the button that closes a folder with a password, so that it takes the password again.
        row(t!("Lock"), IconName::Lock, locked::Ask::Lock),
        row(t!("Change password…"), IconName::PenLine, locked::Ask::Password),
        row(t!("Remove protection…"), IconName::LockOpen, locked::Ask::Unprotect),
    ]);
    rows
}

/// The menu of the connection `id`, which is at `place` once it is connected.
fn of_connection(id: &str, place: Option<&Location>, cx: &App) -> Vec<Node> {
    let row = |name, sign, ask: fn(String) -> Ask| Entry::pick(name, sign, Wish::Connection(ask(id.into()))).node();
    let mut rows = Vec::new();
    if let Some(place) = place {
        rows.push(Entry::pick(t!("Open"), IconName::FolderOpen, Wish::Open(place.clone())).node());
        if !choices(cx).menu_left_out.contains(Optional::NewTab.key()) {
            let tab = Wish::OpenInTab(place.clone());
            rows.push(Entry::pick(t!("Open in new tab"), IconName::SquarePlus, tab).node());
        }
        rows.push(row(t!("Disconnect"), IconName::Unplug, Ask::Disconnect));
    } else if connections::shown(cx)
        .iter()
        .any(|one| one.id == id && one.state == State::Busy)
    {
        rows.push(row(t!("Stop"), IconName::X, Ask::Disconnect));
    } else {
        rows.push(row(t!("Connect"), IconName::PlugZap, Ask::Connect));
    }
    rows.push(row(t!("Edit connection…"), IconName::PenLine, Ask::Edit));
    rows.push(row(t!("Remove connection…"), IconName::Trash, Ask::Remove));
    rows
}

/// The menu of the empty part: a check for each section.
fn all_sections(cx: &App) -> Vec<Node> {
    let sections = Section::SWITCHED.map(|section| {
        Entry::pick(
            FilesSidebar::title(section),
            FilesSidebar::sign(section),
            Wish::Turn(section),
        )
        .checked(!choices(cx).hidden_sections.contains(section.key()))
        .node()
    });
    sections.into_iter().chain(one_more()).collect()
}

/// The menu of the title of `section`.
fn of_section(section: Section, cx: &App) -> Vec<Node> {
    let hide = t!("Hide {section}", section = FilesSidebar::title(section));
    let step = |up: bool, name, sign| {
        let can = FilesSidebar::neighbor(section, up, cx).is_some();
        Entry::pick(name, sign, Wish::Move(section, up)).disabled(!can).node()
    };
    let mut rows = vec![
        step(true, t!("Move up"), IconName::ArrowUp),
        step(false, t!("Move down"), IconName::ArrowDown),
        Entry::pick(hide, IconName::EyeOff, Wish::Turn(section)).node(),
    ];
    if !choices(cx).section_order.is_empty() {
        let back = t!("Usual order of the sections");
        rows.push(Entry::pick(back, IconName::RotateCcw, Wish::Reorder).node());
    }
    if matches!(section, Section::Cloud | Section::Network) {
        rows.splice(0..0, one_more());
    }
    rows
}

fn of_library(file: PathBuf, cx: &App) -> Vec<Node> {
    let place = Location::from_path(&file);
    let mut rows = vec![
        Entry::pick(t!("Open"), IconName::FolderOpen, Wish::Open(place.clone())).node(),
        Entry::pick(t!("Properties"), IconName::Info, Wish::Properties(file)).node(),
    ];
    if !choices(cx).menu_left_out.contains(Optional::NewTab.key()) {
        let tab = Entry::pick(t!("Open in new tab"), IconName::SquarePlus, Wish::OpenInTab(place));
        rows.insert(1, tab.node());
    }
    rows
}

fn of_group(id: &str) -> Vec<Node> {
    let row = |name, sign, wish: fn(String) -> Wish| Entry::pick(name, sign, wish(id.to_string())).node();
    vec![
        row(t!("Open"), IconName::FolderOpen, Wish::Group),
        row(t!("Rename in sidebar…"), IconName::PenLine, Wish::Rename),
        row(t!("Unpin group"), IconName::PinOff, Wish::Unpin),
    ]
}

/// The menu of the group of pinned folders `name`.
fn of_folders(name: &str, cx: &App) -> Vec<Node> {
    let row = |label, sign, wish: fn(String) -> Wish| Entry::pick(label, sign, wish(name.to_string())).node();
    let groups = &choices(cx).pin_groups;
    let at = groups.iter().position(|group| group.name == name);
    let step = |up: bool, label, sign, can: bool| {
        let wish = Wish::MoveFolders(name.to_string(), up);
        Entry::pick(label, sign, wish).disabled(!can).node()
    };
    vec![
        row(t!("Open all in tabs"), IconName::SquarePlus, Wish::OpenFolders),
        row(t!("Rename group…"), IconName::PenLine, Wish::RenameFolders),
        step(true, t!("Move up"), IconName::ArrowUp, at.is_some_and(|at| at > 0)),
        step(
            false,
            t!("Move down"),
            IconName::ArrowDown,
            at.is_some_and(|at| at + 1 < groups.len()),
        ),
        // For translators: the group goes, and its folders stay pinned.
        row(t!("Ungroup"), IconName::Ungroup, Wish::Ungroup),
    ]
}

/// The menu of the saved search `target`, which is `search`.
fn of_search(target: Target, search: SavedSearch) -> Vec<Node> {
    vec![
        Entry::pick(t!("Open"), IconName::Search, Wish::Show(search)).node(),
        Entry::pick(t!("Remove from the sidebar"), IconName::X, Wish::Forget(target)).node(),
    ]
}

/// The menu of a tag that `search` finds the files of.
fn of_tag(search: SavedSearch, cx: &App) -> Vec<Node> {
    let all =
        opens_all(cx).then(|| Entry::pick(t!("Open all"), IconName::FolderOpen, Wish::OpenAll(search.clone())).node());
    std::iter::once(Entry::pick(t!("Show all"), IconName::Search, Wish::Show(search)).node())
        .chain(all)
        .collect()
}

impl FilesSidebar {
    /// Opens the menu of `row`, or of the empty part without one, at this point of the window.
    pub(super) fn open_menu(
        &mut self,
        row: Option<&Row>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (rows, name) = match row {
            None
            | Some(Row::Heading {
                section: Section::Home, ..
            }) => (all_sections(cx), t!("Sections of the sidebar")),
            // They go with the dialog, and nothing of them is kept.
            Some(Row::Heading {
                section: Section::Open | Section::Used,
                ..
            }) => return,
            Some(Row::Heading { section, .. }) => (of_section(*section, cx), Self::title(*section)),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        target: Target::Library { file, .. },
                        ..
                    },
                ..
            }) => (of_library(file.clone(), cx), name.clone().into()),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        target: Target::Group(id),
                        ..
                    },
                ..
            }) => (of_group(id), name.clone().into()),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        target: Target::Folders(_),
                        ..
                    },
                ..
            }) => (of_folders(name, cx), name.clone().into()),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        target: Target::Connection { id, place },
                        ..
                    },
                ..
            }) => (of_connection(id, place.as_ref(), cx), name.clone().into()),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        target: Target::Unlocked { folder, place },
                        ..
                    },
                ..
            }) => (of_unlocked(folder, place, cx), name.clone().into()),
            Some(Row::Item {
                item:
                    Item {
                        name,
                        picture: Picture::CloudOff | Picture::CloudSignedOut | Picture::CloudStarting,
                        target,
                        ..
                    },
                ..
            }) => (of_one_drive(target.place(), cx), name.clone().into()),
            Some(Row::Item { item, .. }) if Self::finds(item, cx).is_some() => {
                let rows = Self::finds(item, cx).map(|search| match &item.target {
                    target @ Target::Search { .. } => of_search(target.clone(), search),
                    _ => of_tag(search, cx),
                });
                let rows = rows.unwrap_or_default();
                (rows, item.name.clone().into())
            }
            Some(row) => {
                if let Some(place) = place_of(row) {
                    cx.emit(FilesSidebarEvent::ContextMenu(place, at));
                }
                return;
            }
        };
        self.menu = Some(OpenMenu::open(rows, name, at, Opens::Down, window, cx, Self::heard));
        cx.notify();
    }

    fn heard(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let MenuViewEvent::Chose(run) = event else { return };
        match run.picked::<Wish>().cloned() {
            Some(Wish::Turn(section)) => choices::change(cx, |choices| {
                if !choices.hidden_sections.remove(section.key()) {
                    choices.hidden_sections.insert(section.key().into());
                }
            }),
            Some(Wish::Move(section, up)) => Self::move_beside(section, up, cx),
            Some(Wish::Group(id)) => {
                explorer::explorer(cx).update(cx, |e, cx| e.open_pinned(&id, cx));
                cx.emit(FilesSidebarEvent::Opened);
            }
            Some(Wish::Rename(id)) => pins::ask_group_name(window, cx, &id),
            Some(Wish::Unpin(id)) => explorer::explorer(cx).update(cx, |e, cx| e.unpin_set(&id, cx)),
            Some(Wish::OpenFolders(name)) => Self::open_group(&name, cx),
            Some(Wish::RenameFolders(name)) => pin_groups::ask_other(&name, window, cx),
            Some(Wish::MoveFolders(name, up)) => {
                pin_groups::change(cx, |groups| pin_groups::step(groups, &name, up));
            }
            Some(Wish::Ungroup(name)) => pin_groups::dissolve(cx, &name),
            Some(Wish::Reorder) => choices::change(cx, |choices| choices.section_order.clear()),
            Some(Wish::Open(folder)) => Self::open_place(&folder, cx),
            Some(Wish::OpenInTab(folder)) => {
                explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_tab(folder, cx));
            }
            Some(Wish::Properties(file)) => menus::ask_for_properties(vec![file], window, cx),
            Some(Wish::Show(search)) => cx.emit(FilesSidebarEvent::Search(search)),
            Some(Wish::Forget(target)) => Self::forget(&target, window, cx),
            Some(Wish::Connection(ask)) => cx.emit(FilesSidebarEvent::Connection(ask)),
            Some(Wish::Locked(ask)) => cx.emit(FilesSidebarEvent::Locked(ask)),
            Some(Wish::StartOneDrive(account)) => clouds::start(account, cx),
            Some(Wish::OpenAll(search)) => cx.emit(FilesSidebarEvent::OpenAll(search)),
            None => {}
        }
    }
}
