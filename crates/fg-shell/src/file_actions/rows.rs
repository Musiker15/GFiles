//! The actions as rows of the context menus.

#[cfg(test)]
use super::chosen;
use super::{FileAction, rules, run, shown};
use fg_views::choices::choices;
use glint_explorer::explorer;
use glint_kit::i18n;
use glint_kit::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_views::components::menus::{self, Entry, ItemRows, ListRows, Node, Run};

/// Puts them in the menus of a list.
pub(crate) fn init(cx: &mut App) {
    menus::also_for_lists(cx, ListRows { items, new, chose });
}

/// The word an action's row is switched off by in the settings, for those that can be.
pub(crate) fn switch(action: FileAction) -> Option<&'static str> {
    use fg_views::settings::OWN_MENU_ENTRIES as OWN;
    let key = match action {
        FileAction::Shortcut => "create-shortcut",
        FileAction::FolderWithSelection => "folder-with-selection",
        FileAction::Flatten => "flatten",
        FileAction::PinToStart => "pin-to-start",
        FileAction::Stream => "create-stream",
        _ => return None,
    };
    debug_assert!(OWN.contains(&key), "{key} has a switch");
    Some(key)
}

fn row(action: FileAction) -> Node {
    Entry::pick(i18n::translate(action.words()), action.icon(), action).node()
}

/// Whether a window has any: one that answers a program's dialog only chooses.
fn has_rows(cx: &App) -> bool {
    explorer::explorer(cx).read(cx).choosing().is_none()
}

fn items(items: &[FileEntry], cx: &App) -> ItemRows {
    use FileAction as A;
    if !has_rows(cx) {
        return ItemRows::default();
    }
    let (shown, items) = (shown(cx), items.iter().collect::<Vec<_>>());
    let left_out = &choices(cx).menu_left_out;
    let rows = |actions: &[FileAction]| -> Vec<Node> {
        let there = actions.iter().filter(|action| {
            // One song has "Open" already.
            let more = **action != A::PlayAll || items.len() > 1;
            more && rules::fits(**action, shown, &items) && switch(**action).is_none_or(|key| !left_out.contains(key))
        });
        there.map(|action| row(*action)).collect()
    };
    ItemRows {
        open: rows(&[
            A::PlayAll,
            A::RunAsAnotherUser,
            A::RunWithPowerShell,
            A::InstallFont,
            A::InstallCertificate,
            A::InstallDriver,
            A::Notepad,
        ]),
        kinds: rows(&[A::LockScreen, A::Slideshow]),
        organize: rows(&[A::FolderWithSelection, A::Shortcut, A::Flatten]),
        more: rows(&[A::PinToStart, A::Stream]),
    }
}

fn new(cx: &App) -> Vec<Node> {
    if !has_rows(cx) || !shown(cx).folder {
        return Vec::new();
    }
    vec![row(FileAction::NewShortcut), row(FileAction::NewItem)]
}

fn chose(picked: &Run, window: &mut Window, cx: &mut App) {
    if let Some(action) = picked.picked::<FileAction>() {
        run(*action, window, cx);
    }
}

/// What the active tab has selected is what its menu is for: a right click selects what it is on.
#[cfg(test)]
pub(crate) fn labels(cx: &App) -> Vec<SharedString> {
    let rows = items(&chosen(cx), cx);
    let all = [rows.open, rows.kinds, rows.organize, rows.more].concat();
    let label = |node| match node {
        Node::Item(entry) => entry.label,
        _ => SharedString::default(),
    };
    all.into_iter().map(label).collect()
}
