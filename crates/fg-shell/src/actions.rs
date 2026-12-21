//! What the window's keys and buttons do: Glint's actions, which the list passes up to the window's root. They follow
//! `glint-ui/src/workspace/chrome/handlers.rs`; where Files does something else, Files' way holds (spec, 13).

use crate::window::FilesWindow;
use fg_views::tab_bar;
use glint_core::shell::Deleting;
use glint_explorer::explorer::{self, ClipboardMode, Explorer, NewItem, Tab};
use glint_explorer::platform::secondary;
use glint_explorer::state;
use glint_kit::actions;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::entries::FileEntry;
use glint_model::paths::into_text;
use glint_views::components::address_bar::AddressBar;
use glint_views::components::{menus, preview, settings};
use glint_views::{clipboard, dialogs};
use std::path::PathBuf;

type Root = Stateful<Div>;

/// Runs `act` on the explorer.
pub(crate) fn explorer(cx: &mut App, act: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    explorer::explorer(cx).update(cx, act);
}

fn selection(cx: &App) -> Vec<PathBuf> {
    explorer::explorer(cx).read(cx).selected_paths()
}

/// Puts all of them on the window's root.
pub(crate) fn on_root(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    let root = tabs(root, cx);
    let root = moving(root, cx);
    files(root, cx)
}

fn tabs(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_action(cx.listener(|_, _: &actions::NewTab, _, cx| explorer(cx, tab_bar::open_new)))
        .on_action(cx.listener(|_, _: &actions::CloseTab, window, cx| tab_bar::close(None, window, cx)))
        .on_action(cx.listener(|_, _: &actions::ReopenClosedTab, _, cx| explorer(cx, Explorer::reopen_closed_tab)))
        .on_action(cx.listener(|_, _: &actions::NextTab, _, cx| explorer(cx, |e, cx| e.cycle_tab(1, cx))))
        .on_action(cx.listener(|_, _: &actions::PreviousTab, _, cx| explorer(cx, |e, cx| e.cycle_tab(-1, cx))))
        .on_action(cx.listener(|_, tab: &actions::GoToTab, _, cx| {
            let nth = tab.index + 1;
            explorer(cx, |e, cx| e.select_tab(nth, cx));
        }))
        .on_action(cx.listener(|_, _: &actions::NewWindow, _, cx| explorer(cx, |e, cx| e.open_in_new_window(None, cx))))
        .on_action(cx.listener(|_, _: &actions::OpenSettings, window, cx| {
            open_settings(window, cx);
        }))
        .on_action(cx.listener(|_, _: &actions::ShowShortcuts, window, cx| dialogs::shortcuts::open(window, cx)))
}

/// Opens Settings. The first window keeps them: what a secondary one changed would be lost with it, so it says so.
fn open_settings(window: &mut Window, cx: &mut App) {
    if secondary::is_secondary() {
        window.push_notification(
            Notification::info(t!("They are kept by the window that was opened first."))
                .title(t!("Settings are in the first window")),
            cx,
        );
    } else {
        settings::open_at(window, cx, None);
    }
}

fn moving(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    root.on_mouse_up(MouseButton::Navigate(NavigationDirection::Back), |_, _, cx| {
        explorer(cx, |e, cx| e.go_back(cx).detach());
    })
    .on_mouse_up(MouseButton::Navigate(NavigationDirection::Forward), |_, _, cx| {
        explorer(cx, |e, cx| e.go_forward(cx).detach());
    })
    .on_action(cx.listener(|_, _: &actions::Back, _, cx| explorer(cx, |e, cx| e.go_back(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::BackOrUp, _, cx| explorer(cx, |e, cx| e.go_back_or_up(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::Forward, _, cx| explorer(cx, |e, cx| e.go_forward(cx).detach())))
    .on_action(cx.listener(|_, _: &actions::Up, _, cx| explorer(cx, |e, cx| e.go_up(cx).detach())))
    .on_action(cx.listener(|this, _: &actions::Refresh, _, cx| this.refresh(cx)))
    .on_action(cx.listener(|this, _: &actions::FocusAddress, window, cx| {
        this.address(cx).update(cx, |bar, cx| bar.focus(window, cx));
    }))
    .on_action(cx.listener(|this, _: &actions::SearchHere, window, cx| {
        this.address(cx).update(cx, |bar, cx| bar.focus_search(window, cx));
    }))
    .on_action(cx.listener(|_, _: &actions::GoToCopied, _, cx| {
        explorer(cx, |_, cx| Explorer::go_to_copied(cx).detach());
    }))
    .on_action(cx.listener(|_, _: &actions::ToggleHidden, _, cx| {
        state::update(cx, |settings| settings.show_hidden = !settings.show_hidden);
    }))
}

fn files(root: Root, cx: &mut Context<FilesWindow>) -> Root {
    let copy = |mode: ClipboardMode, cx: &mut App| {
        let paths = selection(cx);
        explorer(cx, |e, cx| e.copy_to_clipboard(paths, mode, cx).detach());
    };
    root.on_action(cx.listener(move |_, _: &actions::Copy, _, cx| copy(ClipboardMode::Copy, cx)))
        .on_action(cx.listener(move |_, _: &actions::Cut, _, cx| copy(ClipboardMode::Cut, cx)))
        .on_action(cx.listener(|_, _: &actions::Paste, _, cx| explorer(cx, |e, cx| e.paste(None, cx).detach())))
        .on_action(cx.listener(|_, _: &actions::CopyPath, window, cx| copy_paths(window, cx)))
        .on_action(cx.listener(|_, _: &actions::Delete, _, cx| delete(Deleting::ToRecycleBin, cx)))
        .on_action(cx.listener(|_, _: &actions::DeletePermanently, _, cx| delete(Deleting::ForGood, cx)))
        .on_action(cx.listener(|_, _: &actions::Rename, _, cx| explorer(cx, |e, cx| e.begin_rename(None, cx))))
        .on_action(cx.listener(|_, _: &actions::BatchRename, _, cx| explorer(cx, Explorer::batch_rename)))
        .on_action(cx.listener(|_, _: &actions::Undo, _, cx| explorer(cx, |e, cx| e.undo(None, cx).detach())))
        .on_action(cx.listener(|_, _: &actions::NewFolder, _, cx| {
            explorer(cx, |e, cx| e.new_item(NewItem::Folder, cx).detach());
        }))
        .on_action(cx.listener(|_, _: &actions::Properties, window, cx| properties(window, cx)))
        .on_action(cx.listener(|_, _: &actions::QuickLook, window, cx| preview::quick_look::toggle(window, cx)))
}

/// What to select once the selection is deleted, as File Explorer does: the row after it, or else before it
/// (`Workspace::after_deleting`).
fn after_deleting(tab: &Tab) -> Option<PathBuf> {
    let rows: Vec<&FileEntry> = tab.rows.iter().collect();
    let last = rows.iter().rposition(|entry| tab.selection.contains(&entry.path))?;
    rows.get(last + 1)
        .or_else(|| {
            rows.iter()
                .take(last)
                .rev()
                .find(|entry| !tab.selection.contains(&entry.path))
        })
        .map(|entry| entry.path.clone())
}

/// Deletes the selection; in the Recycle Bin, for good and asked first (`Workspace::delete_selection`).
fn delete(how: Deleting, cx: &mut App) {
    let paths = selection(cx);
    if paths.is_empty() {
        return;
    }
    explorer(cx, |e, cx| {
        let Some(tab) = e.active_tab() else { return };
        let next = after_deleting(tab);
        if tab.is_recycle_bin() {
            let entries: Vec<FileEntry> = tab.rows.chosen(&tab.selection).into_iter().cloned().collect();
            e.purge_recycled(&entries, next.as_deref(), cx);
        } else {
            e.delete_paths(paths, how, next, cx).detach();
        }
    });
}

/// The selection's paths as text, one per line, or the folder's with nothing selected (`Workspace::copy_paths`).
fn copy_paths(window: &mut Window, cx: &mut App) {
    let mut paths: Vec<String> = selection(cx).into_iter().map(into_text).collect();
    if paths.is_empty() {
        let explorer = explorer::explorer(cx).read(cx);
        let folder = explorer
            .active_tab()
            .filter(|tab| tab.find.is_none() && tab.location.is_folder_path())
            .map(|tab| tab.location.text().into_owned());
        let Some(folder) = folder else { return };
        paths.push(folder);
    }
    clipboard::copy_paths(&paths, window, cx);
}

/// Windows' properties of the first selected item, or of the folder shown (`Workspace::properties_of_selection`).
fn properties(window: &mut Window, cx: &mut App) {
    let explorer = explorer::explorer(cx).read(cx);
    if explorer.archive_of(None).is_some() || explorer.active_tab().is_some_and(Tab::is_recycle_bin) {
        return;
    }
    let target = selection(cx).into_iter().next().or_else(|| {
        let explorer = explorer::explorer(cx).read(cx);
        let tab = explorer.active_tab()?;
        tab.shows_a_folder().then(|| tab.location.to_path_buf())
    });
    if let Some(path) = target {
        menus::show_properties(&path, window, cx);
    }
}

impl FilesWindow {
    /// Reads the folder shown again; on the home page, what it shows.
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if Self::shows_home(cx) {
            self.home.update(cx, fg_views::home::HomePage::read);
            explorer(cx, |e, cx| e.refresh_drives(cx).detach());
        } else {
            self.address(cx).update(cx, AddressBar::refresh);
        }
    }

    fn address(&self, cx: &App) -> Entity<AddressBar> {
        self.nav.read(cx).address().clone()
    }
}
