//! Files dragged over the grid and dropped on it: the tile or folder under them, and what the drop does.

use super::{DropOver, FileGrid, FileGridEvent};
use crate::components::file_list::{drop_path_in, lego};
use crate::drops;
use crate::explorer::{Explorer, droppable, is_bin};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use glint_model::entries::InArchive;
use glint_model::location::Location;
use std::path::{Path, PathBuf};

impl lego::Host for FileGrid {
    fn hover(&mut self) -> &mut Option<lego::Hover> {
        &mut self.lego_hover
    }

    fn armed(&mut self, path: PathBuf, recipe: glint_model::file_lego::LegoRecipe) {
        self.drop_over = Some(DropOver::Lego { path, recipe });
    }
}

impl FileGrid {
    /// The tile under a window position, if the pointer is over one (not between them, not in the gutter).
    pub(super) fn tile_at(&self, at: Point<Pixels>, count: usize) -> Option<usize> {
        let view = self.view()?;
        let index = view.body.contains(&at).then(|| view.plan.at(view.in_content(at)))?;
        index.filter(|&index| index < count)
    }

    /// What a drop of `dragged` at `at` would go into: the folder tile under the pointer, else the folder shown. `None`
    /// where nothing can be dropped, or where it would do nothing.
    pub(super) fn drop_under(&self, at: Point<Pixels>, dragged: &[PathBuf], cx: &App) -> Option<(PathBuf, DropOver)> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let over = self
            .tile_at(at, tab.rows.len())
            .and_then(|i| tab.rows.get(i))
            .and_then(|entry| drop_path_in(entry, tab));
        let (dest, over) = match over {
            Some(path) => (path.to_path_buf(), DropOver::Tile(path.to_path_buf())),
            // Nothing can be dropped into an archive that can't be changed, into a folder Windows keeps closed, or
            // into This PC, a search's results, the Gallery or Recent, which are no folder.
            None if !tab.is_this_pc()
                && tab.find.is_none()
                && tab.archive().is_none_or(InArchive::changeable)
                && !tab.is_closed()
                && !tab.location.is_gallery()
                && !tab.location.is_recent() =>
            {
                (tab.location.to_path_buf(), DropOver::Pane)
            }
            None => return None,
        };
        // Where they all are already, or into one of them: nothing to do there.
        let nothing = !dragged.is_empty() && !is_bin(&dest) && !dragged.iter().any(|path| droppable(path, &dest));
        (!nothing).then_some((dest, over))
    }

    /// The words on the drag's picture for a drop into `dest`.
    pub(super) fn drop_words(&self, dest: &Path, cx: &App) -> Under {
        // The fixed names ("This PC", "Recycle Bin"...) are translated; a folder's name is as it is.
        drops::into_folder(self.explorer.read(cx).tab_name(&Location::from_path(dest)), dest, cx)
    }

    /// Files dragged over the grid moved (every grid hears every move): answer what a drop at the pointer would
    /// do, and light the place it would go.
    pub(super) fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        if !drops::are_over(event, cx) {
            self.lego_hover = None;
            if self.drop_over.take().is_some() {
                cx.notify();
            }
            return;
        }
        let dragged = drops::dragged(event);

        // File Lego first: a file's tile may take what is dragged, once the pointer has dwelt on it.
        let hovered_file = {
            let explorer = self.explorer.read(cx);
            explorer.pane_tab(self.pane).and_then(|tab| {
                self.tile_at(event.event.position, tab.rows.len())
                    .and_then(|i| tab.rows.get(i))
                    .filter(|e| !e.dir)
                    .cloned()
            })
        };
        let active_lego = lego::under(self, hovered_file, dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            lego::accept(name, &recipe, cx);
            let over = Some(DropOver::Lego { path, recipe });
            if self.drop_over != over {
                self.drop_over = over;
                cx.notify();
            }
            return;
        }

        let target = self.drop_under(event.event.position, dragged, cx);
        if let Some((dest, _)) = &target {
            drops::answer(cx, Answer::Accept(self.drop_words(dest, cx)));
        }
        let over = target.map(|(_, over)| over);
        if self.drop_over != over {
            self.drop_over = over;
            cx.notify();
        }
    }

    /// Files were dropped at `at`: executes a ready File Lego recipe if hovering a matching file
    /// tile, or copies, moves or links them into the folder under the pointer.
    pub(super) fn files_dropped(&mut self, drop: &ExternalPaths, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lego = match self.drop_over.take() {
            Some(DropOver::Lego { path, .. }) => Some(path),
            _ => None,
        };
        self.lego_hover = None;
        cx.notify();
        let paths = drop.paths();
        if let Some(lego_path) = lego {
            let entry = {
                let explorer = self.explorer.read(cx);
                explorer
                    .pane_tab(self.pane)
                    .and_then(|tab| self.tile_at(at, tab.rows.len()).and_then(|i| tab.rows.get(i)).cloned())
            };
            if let Some(entry) = entry
                && entry.path.as_os_str().eq_ignore_ascii_case(&lego_path)
                && let Some(fresh) = lego::recipe(paths, &entry)
            {
                cx.emit(FileGridEvent::FileLego(fresh));
                return;
            }
        }
        let Some((dest, _)) = self.drop_under(at, paths, cx) else {
            return;
        };
        let Some(action) = drops::action(paths, &dest, cx) else {
            return;
        };
        let paths = paths.to_vec();
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
    }
}
