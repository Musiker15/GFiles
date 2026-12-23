//! Rows that an app embedding these views puts in the menu of a place: a folder of the sidebar, a drive's tile.

use super::spec::{Node, Run, Task};
use crate::kit::prelude::*;
use glint_model::location::Location;

/// What an app adds to the menu of a place ([`also_for_places`]).
#[derive(Clone, Copy)]
pub struct PlaceRows {
    /// The rows for this place, none for most. Each is an [`Entry::pick`](super::Entry::pick).
    pub rows: fn(&Location, &App) -> Vec<Node>,
    /// Does what a row stands for once it is chosen.
    pub chose: fn(&Run, &mut Window, &mut App),
}

impl Global for PlaceRows {}

/// Has the menu of a place show the app's own rows too, before "Properties". Glint adds none.
pub fn also_for_places(cx: &mut App, own: PlaceRows) {
    cx.set_global(own);
}

/// `nodes`, the menu of `place`, with the app's rows. A menu without "Properties" is of nothing on a disk and stays as
/// it is.
pub(super) fn with_own(mut nodes: Vec<Node>, place: &Location, cx: &App) -> Vec<Node> {
    let properties =
        |node: &Node| matches!(node, Node::Item(entry) if matches!(entry.run, Run::Do(Task::ShowProperties(_))));
    if let Some(own) = cx.try_global::<PlaceRows>()
        && let Some(at) = nodes.iter().position(properties)
    {
        nodes.splice(at..at, (own.rows)(place, cx));
    }
    nodes
}

/// Hands the app the row that was chosen.
pub(super) fn chose(run: &Run, window: &mut Window, cx: &mut App) {
    if let Some(own) = cx.try_global::<PlaceRows>().copied() {
        (own.chose)(run, window, cx);
    }
}
