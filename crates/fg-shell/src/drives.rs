//! Formatting a drive and cleaning it up, from its menu and the palette. Windows does both, in windows of its own, and
//! asks before it does anything.

use crate::{file_actions, keys};
use glint_core::fsx::{Drive, DriveKind};
use glint_explorer::explorer::{self, Explorer};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::components::menus::{self, Entry, Node, PlaceRows, Run};
use glint_views::components::palette;
use std::path::{Path, PathBuf};

/// Shows Windows' window that formats the drive with this letter, until it is closed.
pub(crate) struct Formats(pub fn(char, &mut Window, &mut App) -> Task<()>);

impl Global for Formats {}

/// What the rows in a drive's menu ask for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wish {
    /// The drive with this root formatted.
    Format(PathBuf),
    CleanUp,
}

/// Puts both into the menus of drives and has the palette offer them on one that can take them.
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Formats(crate::properties::format_window));
    menus::also_for_places(cx, PlaceRows { rows, chose });
    palette::only_when(cx, |name, cx| {
        let can = |what: fn(&Drive) -> bool| shown(cx).is_some_and(|drive| what(&drive));
        if name == keys::FormatDrive.name() {
            can(can_be_formatted)
        } else if name == keys::CleanUpDrive.name() {
            can(can_be_cleaned)
        } else if let Some(can) = file_actions::can(name, cx) {
            can
        } else if name == keys::Redo.name() {
            explorer::explorer(cx).read(cx).next_redo().is_some()
        } else {
            true
        }
    });
}

/// Whether it is a disk in this PC that files are written to and deleted from.
fn can_be_cleaned(drive: &Drive) -> bool {
    matches!(drive.kind, DriveKind::Fixed | DriveKind::Removable | DriveKind::Ram)
}

/// Whether to offer to format it: never the drive Windows runs from.
fn can_be_formatted(drive: &Drive) -> bool {
    can_be_cleaned(drive) && !fg_properties::has_windows(Path::new(&drive.path))
}

/// The rows in the menu of `place`, when it is a drive.
fn rows(place: &Location, cx: &App) -> Vec<Node> {
    let root = place.to_path_buf();
    let drives = explorer::explorer(cx).read(cx).drives().clone();
    let Some(drive) = drives.iter().find(|drive| Path::new(&drive.path) == root) else {
        return Vec::new();
    };
    let format = || Entry::pick(t!("Format the drive…"), IconName::HardDrive, Wish::Format(root.clone())).node();
    let clean = || Entry::pick(t!("Clean up the drive"), IconName::BrushCleaning, Wish::CleanUp).node();
    [can_be_formatted(drive).then(format), can_be_cleaned(drive).then(clean)]
        .into_iter()
        .flatten()
        .collect()
}

fn chose(run: &Run, window: &mut Window, cx: &mut App) {
    match run.picked::<Wish>() {
        Some(Wish::Format(root)) => format(root.clone(), window, cx),
        Some(Wish::CleanUp) => clean_up(cx),
        None => {}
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
