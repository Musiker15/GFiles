//! Files' menus for selecting, and for sorting and grouping (`UserControls/Toolbar.xaml:109-236`), as rows of Glint's
//! menu.

use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_model::entries::{Sort, SortKey};
use glint_model::groups::{GROUP_BYS, GroupBy};
use glint_views::components::command_bar::keys_of;
use glint_views::components::menus::{Entry, Node};

/// What a row of the two menus does to the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Every item is selected.
    All,
    /// What wasn't selected is, and nothing else.
    Invert,
    /// Nothing is selected.
    Clear,
    /// Sorted by this. The direction stays.
    Sort(SortKey),
    /// Sorted up, or down.
    Descending(bool),
    /// Divided by this.
    Group(GroupBy),
}

impl Pick {
    /// Does it.
    pub fn run(self, cx: &mut App) {
        explorer::explorer(cx).update(cx, |e, cx| {
            let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
            let sort = e.active_tab().map_or(
                Sort {
                    key: SortKey::Name,
                    desc: false,
                },
                |tab| tab.sort,
            );
            match self {
                Self::All => e.select_all(&rows, cx),
                Self::Invert => e.invert_selection(&rows, cx),
                Self::Clear => e.select_only(None, cx),
                Self::Sort(key) => e.set_sort(Sort { key, ..sort }, cx),
                Self::Descending(desc) => e.set_sort(Sort { desc, ..sort }, cx),
                Self::Group(by) => e.set_group(by, cx),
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

/// The rows of the button for sorting and grouping: the keys, the direction, and the groups in a menu of their own.
#[must_use]
pub fn sort_rows(sort: Sort, group: GroupBy) -> Vec<Node> {
    let row = |label: SharedString, pick: Pick, on: bool| {
        let mut entry = Entry::pick(label, IconName::Check, pick).checked(on);
        entry.icon = None;
        entry.node()
    };
    let mut rows: Vec<Node> = [
        (SortKey::Name, t!("Name")),
        (SortKey::Modified, t!("Date modified")),
        (SortKey::Type, t!("Type")),
        (SortKey::Size, t!("Size")),
        (SortKey::Taken, t!("Date taken")),
    ]
    .map(|(key, label)| row(label, Pick::Sort(key), sort.key == key))
    .into();
    rows.push(Node::Separator);
    rows.push(row(t!("Ascending"), Pick::Descending(false), !sort.desc));
    rows.push(row(t!("Descending"), Pick::Descending(true), sort.desc));
    rows.push(Node::Separator);
    let groups = GROUP_BYS.iter().map(|spec| {
        let label = glint_model::i18n::translate(i18n::language(), spec.label).to_string();
        Some(row(label.into(), Pick::Group(spec.by), spec.by == group))
    });
    rows.push(Node::menu(t!("Group by"), IconName::Layers, groups.collect()));
    rows
}
