//! Folders with an icon of their own: a change of one is kept for Ctrl+Z, and shown.

use super::model::Explorer;
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::thumbs::folder_icon;
use glint_model::file_types::folder_icons_changed;
use glint_model::paths::{base_name, into_text};
use gpui_kit::Context;
use std::path::Path;

impl Explorer {
    /// Keeps `change`, which the person just made to a folder's icon, for Ctrl+Z, and shows it.
    pub fn remember_icon(&mut self, change: folder_icon::Change, cx: &mut Context<Self>) {
        let folder = change.folder().to_path_buf();
        let name = base_name(&into_text(&folder)).to_owned();
        self.remember_undo(UndoWhat::FolderIcon(name), UndoAction::FolderIcon(change), cx);
        self.show_icon_anew(&folder, cx);
    }

    /// Has the icon of `folder` read again, and the folder that it is in: Windows says nothing of a changed attribute, and
    /// only a folder with one has an icon of its own.
    pub(super) fn show_icon_anew(&mut self, folder: &Path, cx: &mut Context<Self>) {
        folder_icons_changed();
        if let Some(parent) = folder.parent() {
            self.reload_folder(&into_text(parent), cx);
        }
        cx.refresh_windows();
    }
}
