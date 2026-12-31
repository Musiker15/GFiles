//! The actions as rows of the context menus.

#[cfg(test)]
use super::chosen;
use super::extract::{self, folder_name};
use super::rules::Shown;
use super::{FileAction, packages, rules, run, shown};
use crate::extensions;
use fg_views::choices::choices;
use glint_explorer::explorer;
use glint_kit::i18n;
use glint_kit::kit::isolate;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::entries::FileEntry;
use glint_views::components::menus::{self, Entry, ItemRows, ListRows, Node, Run};

/// Puts them in the menus of a list.
pub(crate) fn init(cx: &mut App) {
    packages::init(cx);
    menus::also_for_lists(
        cx,
        ListRows {
            items,
            new,
            folder,
            dropped: extract::dropped,
            chose,
        },
    );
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
        FileAction::Convert => "convert",
        FileAction::Protect => "protect",
        FileAction::Rules => "rules",
        FileAction::Duplicate => "duplicate",
        FileAction::InstallPackage | FileAction::RepairPackage | FileAction::UninstallPackage => "packages",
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
    let mut open = rows(&[
        A::PlayAll,
        A::Database,
        A::RunAsAnotherUser,
        A::RunWithPowerShell,
        A::InstallFont,
        A::InstallCertificate,
        A::InstallDriver,
        A::InstallPackage,
        A::Notepad,
    ]);
    let later = rows(&[A::RepairPackage, A::UninstallPackage]);
    // Asked only where the menu has room for them.
    if !later.is_empty()
        && items
            .first()
            .is_some_and(|entry| packages::is_installed(entry, cx) == Some(true))
    {
        open.extend(later);
    }
    let mut kinds = rows(&[A::Convert, A::LockScreen, A::Slideshow]);
    kinds.extend(for_pdfs(shown, &items));
    let mut more = rows(&[A::PinToStart, A::Stream, A::WhoHolds]);
    more.extend(extensions::rows(&items, cx));
    ItemRows {
        extract: extracts(shown, &items),
        open,
        kinds,
        organize: rows(&[
            A::Duplicate,
            A::FolderWithSelection,
            A::Shortcut,
            A::Flatten,
            A::Protect,
            A::Rules,
        ]),
        more,
    }
}

/// What can be done with PDFs, in a menu of its own.
fn for_pdfs(shown: Shown, items: &[&FileEntry]) -> Option<Node> {
    use FileAction as A;
    let row = |(action, label): (FileAction, SharedString)| {
        rules::fits(action, shown, items).then(|| Entry::pick(label, action.icon(), action).node())
    };
    let rows: Vec<Node> = [
        (A::PdfCombine, t!("Combine…")),
        (A::PdfPages, t!("Pages…")),
        (A::PdfSmaller, t!("Make smaller…")),
        (A::PdfLock, t!("Set password…")),
        (A::PdfUnlock, t!("Remove password…")),
    ]
    .into_iter()
    .filter_map(row)
    .collect();
    (!rows.is_empty()).then(|| Node::Menu {
        label: t!("PDF"),
        icon: Some(IconName::FileText),
        disabled: false,
        items: rows,
    })
}

/// The ways to extract `items`, in place of Glint's one.
fn extracts(shown: Shown, items: &[&FileEntry]) -> Vec<Node> {
    use FileAction as A;
    if !rules::fits(A::ExtractFiles, shown, items) {
        return Vec::new();
    }
    let own = match items {
        [one] => t!("Extract to “{name}”", name = isolate(folder_name(&one.path))),
        _ => t!("Extract each to a folder of its own"),
    };
    let own = Entry::pick(own, A::ExtractToFolder.icon(), A::ExtractToFolder).node();
    let mut rows = vec![row(A::ExtractFiles), row(A::ExtractHere), row(A::ExtractSmart), own];
    // Several at once can't lie about in one folder.
    if items.len() > 1 {
        rows.remove(1);
    }
    vec![Node::Menu {
        label: t!("Extract"),
        icon: Some(IconName::ArchiveRestore),
        disabled: false,
        items: rows,
    }]
}

/// The rows for the folder shown.
fn folder(cx: &App) -> Vec<Node> {
    if !has_rows(cx) {
        return Vec::new();
    }
    let rules = FileAction::Rules;
    let wanted = switch(rules).is_none_or(|key| !choices(cx).menu_left_out.contains(key));
    let mut rows = Vec::new();
    if wanted && rules::fits(rules, shown(cx), &[]) {
        rows.push(row(rules));
    }
    rows.extend(extensions::rows(&[], cx));
    rows
}

fn new(cx: &App) -> Vec<Node> {
    if !has_rows(cx) || !shown(cx).folder {
        return Vec::new();
    }
    vec![
        row(FileAction::NewShortcut),
        row(FileAction::NewItem),
        row(FileAction::NewFolders),
        row(FileAction::NewDatabase),
        row(FileAction::NewLocked),
    ]
}

pub(crate) fn chose(picked: &Run, window: &mut Window, cx: &mut App) {
    if let Some(action) = picked.picked::<FileAction>() {
        run(*action, window, cx);
    }
    if let Some(dropped) = picked.picked::<extract::Dropped>() {
        dropped.clone().extract(window, cx);
    }
    extensions::chose(picked, window, cx);
}

/// What the active tab has selected is what its menu is for: a right click selects what it is on.
#[cfg(test)]
pub(crate) fn labels(cx: &App) -> Vec<SharedString> {
    let rows = items(&chosen(cx), cx);
    let all = [rows.extract, rows.open, rows.kinds, rows.organize, rows.more].concat();
    let label = |node| match node {
        Node::Item(entry) => entry.label,
        Node::Menu { label, .. } => label,
        _ => SharedString::default(),
    };
    all.into_iter().map(label).collect()
}
