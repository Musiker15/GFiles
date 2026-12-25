//! The rows of a tree: how far each is indented, the arrow that opens a folder in place, and the keys that do.

use super::cells::RowCtx;
use super::{FileList, Frame};
use crate::explorer::{Explorer, Rows, Tab, can_branch};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::num::nearest_f32;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// How much further in each level is, and how wide the arrow's column is, which files have too.
const STEP: Pixels = px(16.);
const ARROW: Pixels = px(16.);
/// Between the arrow and the picture, as between the other parts of a name's cell.
const GAP: Pixels = px(8.);

/// The sizes of a folder's subfolders, by name.
type SizesByName = Arc<HashMap<String, u64>>;

/// The folders open in a tree. A cheap clone.
#[derive(Clone)]
pub(crate) struct Open(Rc<HashMap<PathBuf, Option<SizesByName>>>);

impl Open {
    /// Those of `tab`, each with its subfolders' sizes, where they are known.
    pub(super) fn of(tab: &Tab, explorer: &Explorer) -> Self {
        let sizes = |path: &Path| {
            explorer
                .size_run(&Location::from_path(path))
                .map(|run| run.sizes.clone())
        };
        let open = tab.open_branches();
        Self(Rc::new(open.map(|path| (path.to_path_buf(), sizes(path))).collect()))
    }

    fn has(&self, entry: &FileEntry) -> bool {
        entry.dir && self.0.contains_key(&entry.path)
    }

    /// Says of a row how deep it is, and whether it is open, to a screen reader.
    pub(super) fn said(&self, line: Stateful<Div>, entry: &FileEntry, depth: usize) -> Stateful<Div> {
        let line = line.role(Role::TreeItem).aria_level(depth + 1);
        if can_branch(entry) {
            line.aria_expanded(self.has(entry))
        } else {
            line
        }
    }
}

impl Frame {
    /// How far into the row `i` its picture is, beside where a list has it.
    pub(super) fn indent(&self, i: usize) -> Pixels {
        match &self.tree {
            Some(_) => STEP * nearest_f32(self.rows.depth(i)) + ARROW + GAP,
            None => px(0.),
        }
    }

    /// The sizes of the folders beside `entry`, by name: those of the open folder it is in, or of the folder shown. Both
    /// may have a folder of one name.
    pub(super) fn sizes_for(&self, entry: &FileEntry) -> Option<&HashMap<String, u64>> {
        let open = self.tree.as_ref().and_then(|open| open.0.get(entry.path.parent()?));
        match open {
            Some(sizes) => sizes.as_deref(),
            None => self.sizes.as_ref().map(|sizes| &*sizes.by_name),
        }
    }
}

impl FileList {
    /// What stands before a row's picture in a tree: the air of its depth, and a folder's arrow.
    pub(super) fn branch_cell(open: &Open, row: &RowCtx, cx: &mut Context<Self>) -> AnyElement {
        let RowCtx { frame, entry, i, t, .. } = *row;
        let air = STEP * nearest_f32(frame.rows.depth(i));
        let cell = row_start()
            .flex_none()
            .h_full()
            .w(air + ARROW)
            .items_center()
            .justify_end();
        if !can_branch(entry) {
            return cell.into_any_element();
        }
        let is_open = open.has(entry);
        let sign = if is_open {
            IconName::ChevronDown
        } else if crate::i18n::is_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        };
        let path = entry.path.clone();
        let arrow = div()
            .id(("file-list-branch", i))
            .role(Role::Button)
            .aria_label(if is_open { t!("Collapse") } else { t!("Expand") })
            .test_support()
            .flex()
            .items_center()
            .justify_center()
            .size(ARROW)
            .rounded(theme::size::RADIUS_ROW)
            .hover(|arrow| arrow.bg(t.foreground.opacity(0.08)))
            .child(icon(sign).size(rems(0.875)).text_color(t.muted_foreground))
            // The press is the arrow's alone: the row isn't selected, and a second one doesn't go into the folder.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.arrow_down(&path, window, cx);
                }),
            );
        cell.child(arrow).into_any_element()
    }

    /// The arrow of the folder at `path` was pressed.
    fn arrow_down(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        self.press = None;
        self.pointed.last_press.forget();
        self.explorer.update(cx, |explorer, cx| {
            if let Some(tab) = explorer.pane_tab(self.pane).map(|tab| tab.id) {
                explorer.toggle_branch(tab, path, cx);
            }
        });
    }

    /// Right opens the folder the keyboard is on, or goes to the first item in it; Left closes it, or goes to the folder
    /// the item is in. The other way round where the tree is drawn from the right. Whether the pane shows a tree.
    pub(super) fn branch_key(&mut self, key: &str, rows: &Rows, at: Option<usize>, cx: &mut Context<Self>) -> bool {
        let explorer = self.explorer.read(cx);
        let Some(tab) = explorer.pane_tab(self.pane).filter(|tab| tab.shows_tree()) else {
            return false;
        };
        let Some((at, entry)) = at.and_then(|at| Some((at, rows.get(at)?))) else {
            return true;
        };
        let (id, path) = (tab.id, entry.path.clone());
        let inward = (key == "right") != crate::i18n::is_rtl();
        let is_open = tab.has_branch(&path);
        let goes_to = |to: usize, list: &mut Self, cx: &mut Context<Self>| list.go(rows, to, false, false, cx);
        match (inward, is_open) {
            (true, false) if can_branch(entry) => {
                self.explorer
                    .update(cx, |explorer, cx| explorer.open_branch(id, &path, cx));
            }
            (true, true) if rows.depth(at + 1) > rows.depth(at) => goes_to(at + 1, self, cx),
            (false, true) => self
                .explorer
                .update(cx, |explorer, cx| explorer.close_branch(id, &path, cx)),
            (false, false) => {
                if let Some(parent) = rows.parent_row(at) {
                    goes_to(parent, self, cx);
                }
            }
            _ => {}
        }
        true
    }
}
