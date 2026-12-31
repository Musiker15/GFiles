//! Unlocking and ejecting a drive from its menu, and formatting it and cleaning it up from there and the palette. Windows does those
//! two, in windows of its own, and asks before it does anything.

use crate::keys;
use fg_views::choices::choices;
use fg_views::{connections, pin_groups, settings};
use glint_core::fsx::{Drive, DriveKind};
use glint_core::host::async_runtime::spawn_blocking;
use glint_explorer::core_bridge;
use glint_explorer::explorer::{self, ClipboardMode, Explorer, NavOptions, TabId};
use glint_explorer::persistence;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::components::menus::{self, Entry, Node, PlaceRows, Run};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Shows Windows' window that formats the drive with this letter, until it is closed.
pub(crate) struct Formats(pub fn(char, &mut Window, &mut App) -> Task<()>);

impl Global for Formats {}

/// Shows Windows' window that asks for the password of the locked drive with this root, until it is closed.
pub(crate) struct Unlocks(pub fn(PathBuf, &mut App) -> Task<()>);

impl Global for Unlocks {}

/// The roots of the drives that Windows is asking for the password of.
#[derive(Default)]
struct Unlocking(HashSet<PathBuf>);

impl Global for Unlocking {}

/// The place that a tab was asked for on a drive that is locked.
pub(crate) struct Wanted {
    pub place: Location,
    pub tab: TabId,
    pub select: Option<Vec<PathBuf>>,
}

/// What the rows in a drive's menu ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wish {
    /// The drive at this place unlocked, and opened.
    Unlock(Location),
    /// This drive ejected.
    Eject(Drive),
    /// The letter taken off this network drive.
    Disconnect(Drive),
    /// The drive with this root formatted.
    Format(PathBuf),
    CleanUp,
    /// This folder on the clipboard.
    Copy(PathBuf),
    /// This pinned folder in the group of that name, in a new one, or in none.
    Group(Location, String),
    NewGroup(Location),
    NoGroup(Location),
}

/// Puts them into the menus of drives.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Formats(crate::properties::format_window));
    cx.set_global(Unlocks(|root, cx| {
        let asking = spawn_blocking(move || fg_actions::unlock_drive(&root));
        cx.background_spawn(async move {
            if let Ok(Err(error)) = core_bridge::call(asking).await {
                glint_core::crash::note(format_args!("couldn't show the window that unlocks a drive: {error}"));
            }
        })
    }));
    menus::also_for_places(
        cx,
        PlaceRows {
            rows,
            chose,
            covers: |cx| {
                let explorer = explorer::explorer(cx).read(cx);
                explorer.active_tab().is_some_and(|tab| settings::shows(tab, cx))
            },
        },
    );
}

/// Whether the command called `name` can do something with the drive shown. None for a command that isn't one of these.
pub(crate) fn can(name: &str, cx: &App) -> Option<bool> {
    let can = |what: fn(&Drive) -> bool| Some(shown(cx).is_some_and(|drive| what(&drive)));
    if name == keys::FormatDrive.name() {
        can(can_be_formatted)
    } else if name == keys::CleanUpDrive.name() {
        can(can_be_cleaned)
    } else {
        None
    }
}

/// Whether it is a disk in this PC that files are written to and deleted from.
fn can_be_cleaned(drive: &Drive) -> bool {
    matches!(drive.kind, DriveKind::Fixed | DriveKind::Removable | DriveKind::Ram)
}

/// Whether to offer to format it: never the drive Windows runs from.
fn can_be_formatted(drive: &Drive) -> bool {
    can_be_cleaned(drive) && !fg_properties::has_windows(Path::new(&drive.path))
}

/// The groups that `place` can be in, where it is pinned.
fn of_pinned(place: &Location, cx: &App) -> Option<Node> {
    let pinned = persistence::app(cx).is_some_and(|app| app.pinned.iter().any(|pin| pin.same(place)));
    if !pinned {
        return None;
    }
    let now = pin_groups::of(&choices(cx).pin_groups, place).map(|group| group.name.as_str());
    let each = pin_groups::shown(cx).into_iter().map(|group| {
        let wish = Wish::Group(place.clone(), group.name.clone());
        let here = now == Some(group.name.as_str());
        let row = Entry::pick(isolate(group.name.clone()), IconName::Folders, wish);
        Some(row.checked(here).node())
    });
    let new = Entry::pick(t!("New group…"), IconName::Plus, Wish::NewGroup(place.clone()));
    let out = Entry::pick(t!("Take out of the group"), IconName::X, Wish::NoGroup(place.clone()));
    let rows = each.chain([Some(new.node()), now.map(|_| out.node())]).collect();
    Some(Node::menu(t!("Group in the sidebar"), IconName::Folders, rows))
}

/// The rows in the menu of `place`: the groups of pinned folders, and what [`of_place`] has.
fn rows(place: &Location, cx: &App) -> Vec<Node> {
    of_pinned(place, cx).into_iter().chain(of_place(place, cx)).collect()
}

/// The rows for `place` itself: "Copy" for a folder (`Actions/Sidebar/CopyItemAction.cs`), and those that fit for a drive.
fn of_place(place: &Location, cx: &App) -> Vec<Node> {
    let root = place.to_path_buf();
    let drives = explorer::explorer(cx).read(cx).drives().clone();
    let Some(drive) = drives.iter().find(|drive| Path::new(&drive.path) == root) else {
        let copy = Entry::pick(t!("Copy"), IconName::Copy, Wish::Copy(root)).node();
        return vec![copy];
    };
    let format = || Entry::pick(t!("Format the drive…"), IconName::HardDrive, Wish::Format(root.clone())).node();
    let clean = || Entry::pick(t!("Clean up the drive"), IconName::BrushCleaning, Wish::CleanUp).node();
    let eject = || Entry::pick(t!("Eject"), IconName::Unplug, Wish::Eject(drive.clone())).node();
    let disconnect = || Entry::pick(t!("Disconnect"), IconName::Unplug, Wish::Disconnect(drive.clone())).node();
    let unlock = || Entry::pick(t!("Unlock…"), IconName::LockOpen, Wish::Unlock(place.clone())).node();
    [
        drive.locked.then(unlock),
        drive.is_ejectable().then(eject),
        // The drive of a connection to a server is Windows' to it, but only the connection knows what it still has to send.
        (drive.kind == DriveKind::Network && !connections::is_at(place, cx)).then(disconnect),
        can_be_formatted(drive).then(format),
        can_be_cleaned(drive).then(clean),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn chose(run: &Run, window: &mut Window, cx: &mut App) {
    match run.picked::<Wish>() {
        Some(Wish::Unlock(place)) => {
            let tab = explorer::explorer(cx).read(cx).active_tab().map(|tab| tab.id);
            if let Some(tab) = tab {
                let place = place.clone();
                unlock(
                    Wanted {
                        place,
                        tab,
                        select: None,
                    },
                    cx,
                );
            }
        }
        Some(Wish::Eject(drive)) => fg_views::eject::eject(drive, window, cx),
        Some(Wish::Disconnect(drive)) => crate::network_drive::disconnect(drive, window, cx),
        Some(Wish::Format(root)) => format(root.clone(), window, cx),
        Some(Wish::CleanUp) => clean_up(cx),
        Some(Wish::Group(place, name)) => pin_groups::add(name, vec![place.clone()], window, cx),
        Some(Wish::NewGroup(place)) => pin_groups::ask_new(vec![place.clone()], window, cx),
        Some(Wish::NoGroup(place)) => pin_groups::leave(place, cx),
        Some(Wish::Copy(folder)) => {
            let folder = vec![folder.clone()];
            crate::actions::explorer(cx, |e, cx| {
                e.copy_to_clipboard(folder, ClipboardMode::Copy, cx).detach();
            });
        }
        None => {}
    }
}

/// Has Windows ask for the password of the drive that `wanted` is on. Once that has it, the tab goes there, unless it has
/// gone somewhere else meanwhile.
pub(crate) fn unlock(wanted: Wanted, cx: &mut App) {
    let Wanted { place, tab, select } = wanted;
    let folder = place.to_path_buf();
    let Some(root) = folder.ancestors().last().map(Path::to_path_buf) else {
        return;
    };
    let Some(&Unlocks(ask)) = cx.try_global() else { return };
    // Windows asks for it already.
    if !cx.default_global::<Unlocking>().0.insert(root.clone()) {
        return;
    }
    let explorer = explorer::explorer(cx);
    let before = explorer.read(cx).tab(tab).map(|tab| tab.location.clone());
    let asked = ask(root.clone(), cx);
    cx.spawn(async move |cx| {
        asked.await;
        let read = cx.update(|cx| {
            cx.default_global::<Unlocking>().0.remove(&root);
            explorer.update(cx, Explorer::refresh_drives)
        });
        read.await;
        cx.update(|cx| {
            explorer.update(cx, |e, cx| {
                let drive = e.drives().iter().find(|drive| Path::new(&drive.path) == root);
                let is_open = drive.is_some_and(|drive| !drive.locked);
                let still_there = e.tab(tab).map(|tab| &tab.location) == before.as_ref();
                if is_open && still_there {
                    let options = NavOptions {
                        select,
                        ..NavOptions::in_tab(tab)
                    };
                    e.navigate(place, options, cx);
                }
            });
        });
    })
    .detach();
}

/// Reads the drives again when the folder shown is on one that they have as locked: it was unlocked somewhere else.
pub(crate) fn look_at_locked(cx: &mut App) {
    if shown(cx).is_some_and(|drive| drive.locked) {
        crate::actions::explorer(cx, |e, cx| e.refresh_drives(cx).detach());
    }
}

/// The drive that the folder shown is on.
fn shown(cx: &App) -> Option<Drive> {
    let explorer = explorer::explorer(cx).read(cx);
    let folder = explorer
        .active_tab()
        .filter(|tab| tab.shows_a_folder())?
        .location
        .to_path_buf();
    let on = |drive: &&Drive| folder.starts_with(&drive.path);
    explorer.drives().iter().find(on).cloned()
}

/// Formats the drive shown, if it can be.
pub(crate) fn format_shown(window: &mut Window, cx: &mut App) {
    if let Some(drive) = shown(cx).filter(can_be_formatted) {
        format(PathBuf::from(drive.path), window, cx);
    }
}

/// Cleans up, if the drive shown can be.
pub(crate) fn clean_up_shown(cx: &mut App) {
    if shown(cx).as_ref().is_some_and(can_be_cleaned) {
        clean_up(cx);
    }
}

/// Windows' page about what takes up space.
pub(crate) fn clean_up(cx: &App) {
    cx.open_url("ms-settings:storagesense");
}

/// Has Windows show its window for the drive. Once that is closed, what is shown of the drive is read again.
fn format(root: PathBuf, window: &mut Window, cx: &mut App) {
    let letter = root.to_str().and_then(|root| root.chars().next());
    let (Some(letter), Some(&Formats(show))) = (letter, cx.try_global()) else {
        return;
    };
    let closed = show(letter, window, cx);
    cx.spawn(async move |cx| {
        closed.await;
        cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| read_again(e, &root, cx)));
    })
    .detach();
}

/// Reads the drives again, and each tab that shows the one with this root: its folder may be gone.
fn read_again(explorer: &mut Explorer, root: &Path, cx: &mut Context<Explorer>) {
    explorer.refresh_drives(cx).detach();
    let on_it: Vec<_> = explorer
        .tabs()
        .filter(|tab| tab.shows_a_folder() && tab.location.to_path_buf().starts_with(root))
        .map(|tab| tab.id)
        .collect();
    for tab in on_it {
        explorer.reload(Some(tab), cx).detach();
    }
}
