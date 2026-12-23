//! Entries that an app leaves out of the context menus, because the person who uses it doesn't want them there. What
//! they do stays in the command palette, on the toolbar and on its keys. Glint leaves out none.

use super::event::MenuEvent;
use super::spec::{Command, Entry, Node, Run, Task, visible_items};
use crate::kit::prelude::*;
use std::collections::BTreeSet;

/// An entry that can be left out, or a group of them that only makes sense together. In the order the menus have them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Optional {
    /// "Copy path".
    CopyPath,
    /// "Pin to sidebar", and "Unpin from sidebar".
    Pin,
    /// The labels' dots, and the "Marks" menu.
    Marks,
    /// "Open in new tab".
    NewTab,
    /// "Open in the other pane", and "Open side by side".
    OtherPane,
    /// "Open in Terminal".
    Terminal,
    /// "Move or copy to".
    CopyTo,
    /// "Compress to".
    Compress,
    /// "Open in new window".
    NewWindow,
}

impl Optional {
    /// Each of them.
    pub const ALL: [Self; 9] = [
        Self::CopyPath,
        Self::Pin,
        Self::Marks,
        Self::NewTab,
        Self::OtherPane,
        Self::Terminal,
        Self::CopyTo,
        Self::Compress,
        Self::NewWindow,
    ];

    /// The word it is kept by in a settings file.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::CopyPath => "copy-path",
            Self::Pin => "pin",
            Self::Marks => "marks",
            Self::NewTab => "new-tab",
            Self::OtherPane => "other-pane",
            Self::Terminal => "terminal",
            Self::CopyTo => "copy-to",
            Self::Compress => "compress",
            Self::NewWindow => "new-window",
        }
    }

    /// The one kept by the word `key`.
    #[must_use]
    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.key() == key)
    }

    /// The one that an entry which does `run` belongs to.
    fn doing(run: &Run) -> Option<Self> {
        match run {
            Run::Command(Command::CopyPath) | Run::Do(Task::CopyText { .. }) => Some(Self::CopyPath),
            Run::Command(Command::OpenInNewTab) | Run::Do(Task::OpenInNewTabs(_)) => Some(Self::NewTab),
            Run::Do(Task::TogglePin(_)) => Some(Self::Pin),
            Run::Do(Task::OpenInOtherPane { .. } | Task::OpenSideBySide { .. }) => Some(Self::OtherPane),
            Run::Do(Task::OpenTerminal(_)) => Some(Self::Terminal),
            Run::Ask(event) => match event {
                MenuEvent::OpenInNewWindow { .. } => Some(Self::NewWindow),
                MenuEvent::ChooseSendTo { .. } => Some(Self::CopyTo),
                MenuEvent::Compress { .. } | MenuEvent::CompressWithPassword { .. } => Some(Self::Compress),
                MenuEvent::EditTags { .. }
                | MenuEvent::SetLabel { .. }
                | MenuEvent::EditComment { .. }
                | MenuEvent::CopyMarks { .. }
                | MenuEvent::PasteMarks { .. }
                | MenuEvent::ClearMarks { .. }
                | MenuEvent::ImportMarks { .. }
                | MenuEvent::ExportMarks { .. } => Some(Self::Marks),
                _ => None,
            },
            Run::Command(_) | Run::Do(_) | Run::Pick(_) | Run::Nothing => None,
        }
    }
}

struct LeftOut(BTreeSet<Optional>);

impl Global for LeftOut {}

/// Leaves these out of every context menu from now on.
pub fn leave_out(cx: &mut App, left_out: BTreeSet<Optional>) {
    cx.set_global(LeftOut(left_out));
}

/// `nodes` without what the app leaves out.
pub(super) fn as_chosen(nodes: Vec<Node>, cx: &App) -> Vec<Node> {
    match cx.try_global::<LeftOut>() {
        Some(LeftOut(left_out)) if !left_out.is_empty() => without(nodes, left_out),
        _ => nodes,
    }
}

/// `nodes` without the entries of `left_out`, and without the submenus, headings and lines that have nothing left.
pub(super) fn without(nodes: Vec<Node>, left_out: &BTreeSet<Optional>) -> Vec<Node> {
    visible_items(nodes.into_iter().filter_map(|node| keep(node, left_out)).collect())
}

fn keep(node: Node, left_out: &BTreeSet<Optional>) -> Option<Node> {
    let stays = |entry: &Entry| Optional::doing(&entry.run).is_none_or(|one| !left_out.contains(&one));
    let kept = |entries: Vec<Entry>| entries.into_iter().filter(stays).collect();
    match node {
        Node::Item(entry) => stays(&entry).then_some(Node::Item(entry)),
        Node::Strip(entries) => Some(Node::Strip(kept(entries))),
        Node::Swatches(entries) => Some(Node::Swatches(kept(entries))),
        Node::Menu {
            label,
            icon,
            disabled,
            items,
        } => Some(Node::Menu {
            label,
            icon,
            disabled,
            items: without(items, left_out),
        }),
        Node::Heading(_) | Node::Separator | Node::Head(_) => Some(node),
    }
}

#[cfg(test)]
mod tests {
    use super::super::folder::folder_menu;
    use super::super::item::item_menu;
    use super::super::tests::{ctx, english, find, has_submenu, labels, text};
    use super::super::{FolderCtx, FolderView, ItemCtx};
    use super::*;
    use crate::explorer::fake::folder;
    use glint_model::location::Location;
    use glint_model::marks::default_labels;

    /// Every menu there is something to leave out of: of a file, of a folder, of several, of the open folder and of one
    /// in the sidebar. With two panes, as "Open in the other pane" needs, and with labels.
    fn menus() -> Vec<Vec<Node>> {
        let mut c = ctx();
        c.data.labels = default_labels();
        let split = ItemCtx {
            split: true,
            ..c.clone()
        };
        let place = Location::from_path("C:\\x");
        let shown = FolderCtx {
            view: Some(FolderView::default()),
            ..FolderCtx::default()
        };
        let docs = folder("C:\\x", "docs");
        vec![
            item_menu(&[text("a.txt")], &c),
            item_menu(std::slice::from_ref(&docs), &c),
            item_menu(std::slice::from_ref(&docs), &split),
            item_menu(&[docs, folder("C:\\x", "more")], &c),
            item_menu(&[text("a.txt"), text("b.txt")], &c),
            folder_menu(&place, true, &shown),
            folder_menu(&place, false, &FolderCtx::default()),
        ]
    }

    /// Every entry of `nodes`, those of strips and submenus too.
    fn entries(nodes: &[Node]) -> Vec<Entry> {
        let mut all = Vec::new();
        for node in nodes {
            match node {
                Node::Item(entry) => all.push(entry.clone()),
                Node::Strip(entries) | Node::Swatches(entries) => all.extend(entries.iter().cloned()),
                Node::Menu { items, .. } => all.extend(entries(items)),
                Node::Heading(_) | Node::Separator | Node::Head(_) => {}
            }
        }
        all
    }

    fn assert_no_empty_part(nodes: &[Node]) {
        let shown = labels(nodes);
        for (i, node) in nodes.iter().enumerate() {
            let next = nodes.get(i + 1);
            match node {
                Node::Strip(entries) | Node::Swatches(entries) => assert!(!entries.is_empty(), "{shown:?}"),
                Node::Menu { items, .. } => {
                    assert!(!items.is_empty(), "{shown:?}");
                    assert_no_empty_part(items);
                }
                Node::Heading(_) => assert!(
                    next.is_some_and(|next| !matches!(next, Node::Heading(_) | Node::Separator)),
                    "{shown:?}"
                ),
                Node::Separator => assert!(
                    i > 0 && next.is_some_and(|next| !matches!(next, Node::Heading(_) | Node::Separator)),
                    "{shown:?}"
                ),
                Node::Item(_) | Node::Head(_) => {}
            }
        }
    }

    #[test]
    fn each_entry_goes_from_every_menu_it_is_in() {
        let _guard = english();
        for one in Optional::ALL {
            let of_it = |nodes: &[Node]| {
                let all = entries(nodes);
                all.iter()
                    .filter(|entry| Optional::doing(&entry.run) == Some(one))
                    .count()
            };
            let mut were = 0;
            for menu in menus() {
                were += of_it(&menu);
                assert_eq!(of_it(&without(menu, &[one].into())), 0, "{one:?}");
            }
            assert!(were > 0, "{one:?} is in none of these menus");
            assert_eq!(Optional::of(one.key()), Some(one));
        }
        // By what they are called, too.
        let all: BTreeSet<_> = Optional::ALL.into();
        for menu in menus().into_iter().map(|menu| without(menu, &all)) {
            for gone in [
                "Copy path",
                "Pin to sidebar",
                "Open in new tab",
                "Open in the other pane",
                "Open side by side",
                "Open in Terminal",
                "Open in new window",
                "Red",
            ] {
                assert!(find(&menu, gone).is_none(), "{gone}");
            }
            for gone in ["Move or copy to", "Compress to", "Marks"] {
                assert!(!has_submenu(&menu, gone), "{gone}");
            }
        }
        assert_eq!(Optional::of("later"), None);
    }

    #[test]
    fn nothing_else_goes_with_it() {
        let _guard = english();
        for one in Optional::ALL {
            for menu in menus() {
                let mut left = entries(&menu);
                left.retain(|entry| Optional::doing(&entry.run) != Some(one));
                assert_eq!(entries(&without(menu, &[one].into())), left, "{one:?}");
            }
        }
        for menu in menus() {
            assert_eq!(labels(&without(menu.clone(), &BTreeSet::new())), labels(&menu));
        }
    }

    #[test]
    fn with_all_left_out_no_menu_has_an_empty_part() {
        let _guard = english();
        for menu in menus() {
            let left = without(menu, &Optional::ALL.into());
            assert_ne!(left, Vec::new());
            assert_no_empty_part(&left);
        }
        let only = vec![
            Node::Heading("More".into()),
            Node::menu(
                "Share".into(),
                IconName::Share2,
                vec![Some(
                    Entry::command("Copy path".into(), IconName::Copy, Command::CopyPath).node(),
                )],
            ),
            Node::Separator,
            Entry::command("Copy path".into(), IconName::Copy, Command::CopyPath).node(),
        ];
        assert_eq!(without(only, &[Optional::CopyPath].into()), Vec::new());
    }
}
