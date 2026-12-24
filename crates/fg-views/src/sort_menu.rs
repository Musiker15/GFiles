//! Files' menus for selecting, and for sorting and grouping (`UserControls/Toolbar.xaml:109-236`), as rows of Glint's
//! menu.

use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::arrange::{Arrange, Arranged};
use glint_views::components::command_bar::keys_of;
use glint_views::components::menus::{Entry, Node, Run};

/// What a row of the two menus does to the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Every item is selected.
    All,
    /// What wasn't selected is, and nothing else.
    Invert,
    /// Nothing is selected.
    Clear,
    /// The list sorted or grouped another way.
    Arrange(Arrange),
}

impl Pick {
    /// Does it.
    pub fn run(self, cx: &mut App) {
        explorer::explorer(cx).update(cx, |e, cx| {
            let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
            match self {
                Self::All => e.select_all(&rows, cx),
                Self::Invert => e.invert_selection(&rows, cx),
                Self::Clear => e.select_only(None, cx),
                Self::Arrange(how) => how.run(e, cx),
            }
        });
    }
}

/// The rows of the selection button. `selected` says whether anything is.
#[must_use]
pub fn selection_rows(selected: bool) -> Vec<Node> {
    let mut all = Entry::pick(t!("Select all"), IconName::ListChecks, Pick::All);
    all.hint = keys_of(&glint_kit::actions::SelectAll).map(SharedString::from);
    vec![
        all.node(),
        Entry::pick(t!("Invert selection"), IconName::SquareDashedMousePointer, Pick::Invert).node(),
        Entry::pick(t!("Clear selection"), IconName::X, Pick::Clear)
            .disabled(!selected)
            .node(),
    ]
}

/// The rows of the button for sorting and grouping: the columns, the direction and where the folders stand, and the
/// groups in a menu of their own.
#[must_use]
pub fn sort_rows(arranged: &Arranged) -> Vec<Node> {
    let run = |how| Run::pick(Pick::Arrange(how));
    let mut rows = arranged.sort_rows(run);
    rows.push(Node::Separator);
    let groups = arranged.group_rows(run).into_iter().map(Some).collect();
    rows.push(Node::menu(t!("Group by"), IconName::Layers, groups));
    rows
}
