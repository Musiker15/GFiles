//! Rows that an app embedding these views puts in the menus: of a place, as a folder of the sidebar or a drive's tile, of
//! the items of a list, and of the folder it shows.

use super::spec::{Node, Run, Task};
use crate::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use std::path::{Path, PathBuf};

/// What an app adds to the menu of a place ([`also_for_places`]).
#[derive(Clone, Copy)]
pub struct PlaceRows {
    /// The rows for this place, none for most. Each is an [`Entry::pick`](super::Entry::pick).
    pub rows: fn(&Location, &App) -> Vec<Node>,
    /// Does what a row stands for once it is chosen.
    pub chose: fn(&Run, &mut Window, &mut App),
    /// Whether a page of the app's own is shown where the active tab's place would be.
    pub covers: fn(&App) -> bool,
}

impl Global for PlaceRows {}

/// Has the menu of a place show the app's own rows too, before "Properties". Glint adds none.
pub fn also_for_places(cx: &mut App, own: PlaceRows) {
    cx.set_global(own);
}

/// `nodes`, the menu of `place`, with the app's rows. A menu without "Properties" is of nothing on a disk and stays as
/// it is.
pub(super) fn with_own(nodes: Vec<Node>, place: &Location, cx: &App) -> Vec<Node> {
    let own = cx.try_global::<PlaceRows>().map(|own| (own.rows)(place, cx));
    before_properties(nodes, own.unwrap_or_default())
}

/// Whether the app shows a page of its own over the active tab's place.
pub(super) fn covered(cx: &App) -> bool {
    cx.try_global::<PlaceRows>().is_some_and(|own| (own.covers)(cx))
}

/// `nodes`, the menu of the folder shown, with the app's rows for it.
pub(super) fn with_folders(nodes: Vec<Node>, cx: &App) -> Vec<Node> {
    let own = cx.try_global::<ListRows>().map(|own| (own.folder)(cx));
    before_properties(nodes, own.unwrap_or_default())
}

/// `nodes` with `own` before "Properties", if that is there.
fn before_properties(mut nodes: Vec<Node>, own: Vec<Node>) -> Vec<Node> {
    let properties =
        |node: &Node| matches!(node, Node::Item(entry) if matches!(entry.run, Run::Do(Task::ShowProperties(_))));
    if let Some(at) = nodes.iter().position(properties) {
        nodes.splice(at..at, own);
    }
    nodes
}

/// What an app adds to the menus of a list ([`also_for_lists`]).
#[derive(Clone, Copy)]
pub struct ListRows {
    /// The rows for these items.
    pub items: fn(&[FileEntry], &App) -> ItemRows,
    /// The rows at the end of "New" in the menu of the folder shown.
    pub new: fn(&App) -> Vec<Node>,
    /// The rows before "Properties" in that menu.
    pub folder: fn(&App) -> Vec<Node>,
    /// The rows for these files, dropped on this folder with the right button, before "Cancel".
    pub dropped: fn(&[PathBuf], &Path, &App) -> Vec<Node>,
    /// Does what a row stands for once it is chosen.
    pub chose: fn(&Run, &mut Window, &mut App),
}

impl Global for ListRows {}

/// An app's rows for some items, by where they stand in the menu. Each is an [`Entry::pick`](super::Entry::pick).
#[derive(Clone, Debug, Default)]
pub struct ItemRows {
    /// In place of "Extract here", when there are any.
    pub extract: Vec<Node>,
    /// Behind the ways to open them.
    pub open: Vec<Node>,
    /// Behind what their kind can do.
    pub kinds: Vec<Node>,
    /// Behind copying, moving and compressing.
    pub organize: Vec<Node>,
    /// At the top of "More".
    pub more: Vec<Node>,
}

/// Has the menus of a list show the app's own rows too. Glint adds none.
pub fn also_for_lists(cx: &mut App, own: ListRows) {
    cx.set_global(own);
}

/// The app's rows for `items`.
pub(super) fn for_items(items: &[FileEntry], cx: &App) -> ItemRows {
    cx.try_global::<ListRows>()
        .map(|own| (own.items)(items, cx))
        .unwrap_or_default()
}

/// The app's rows for "New".
pub(super) fn for_new(cx: &App) -> Vec<Node> {
    cx.try_global::<ListRows>().map(|own| (own.new)(cx)).unwrap_or_default()
}

/// The app's rows for `paths` that were dropped on `folder`.
pub(super) fn for_dropped(paths: &[PathBuf], folder: &Path, cx: &App) -> Vec<Node> {
    cx.try_global::<ListRows>()
        .map(|own| (own.dropped)(paths, folder, cx))
        .unwrap_or_default()
}

/// Hands the app the row that was chosen. Each of the two knows its own.
pub(in crate::components) fn chose(run: &Run, window: &mut Window, cx: &mut App) {
    if let Some(own) = cx.try_global::<PlaceRows>().copied() {
        (own.chose)(run, window, cx);
    }
    if let Some(own) = cx.try_global::<ListRows>().copied() {
        (own.chose)(run, window, cx);
    }
}
