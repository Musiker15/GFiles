//! Which two files Ctrl+M compares (`Workspace::compare_pair` and `compare_selected` in
//! `glint-ui/src/workspace/commands.rs`).

use glint_explorer::explorer::{self, same_item};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::entries::FileEntry;
use glint_model::paths::into_text;
use glint_views::components::menus;
use glint_views::dialogs;

/// The two selected here, the one selected here against the one selected in the other pane, or its namesake in the
/// other pane's folder. The first pane's is on the left.
pub(crate) fn pair(cx: &App) -> Option<(String, String)> {
    let explorer = explorer::explorer(cx).read(cx);
    let here = explorer.active_pane();
    let files_chosen = |tab: &explorer::Tab| -> Vec<FileEntry> {
        let chosen = tab.rows.chosen(&tab.selection).into_iter();
        chosen.filter(|e| !e.dir && menus::on_disk(e)).cloned().collect()
    };
    let tab = explorer.active_tab()?;
    let text = |entry: &FileEntry| into_text(entry.path.clone());
    let own = files_chosen(tab);
    if own.len() == 2 && tab.selection.len() == 2 {
        return Some((text(&own[0]), text(&own[1])));
    }
    let [one] = own.as_slice() else { return None };
    let there = explorer.other_pane(here)?;
    let other = explorer.pane_tab(there)?;
    let ordered = |a: &FileEntry, b: &FileEntry| {
        if explorer.reads_before(here, there) {
            (text(a), text(b))
        } else {
            (text(b), text(a))
        }
    };
    if let [theirs] = files_chosen(other).as_slice()
        && !same_item(&one.path, &theirs.path)
    {
        return Some(ordered(one, theirs));
    }
    if other.archive().is_some() || tab.location.same(&other.location) {
        return None;
    }
    let mut entries = other.entries().iter();
    let namesake = entries.find(|e| !e.dir && e.lower == one.lower && menus::on_disk(e))?;
    Some(ordered(one, namesake))
}

/// Compares the pair, or says how to choose one.
pub(crate) fn selected(window: &mut Window, cx: &mut App) {
    if let Some((left, right)) = pair(cx) {
        dialogs::compare_files::open(window, cx, left, right);
    } else {
        window.push_notification(
            Notification::info(t!("Or one in each pane, side by side (Ctrl+Shift+S)."))
                .title(t!("Select two files to compare")),
            cx,
        );
    }
}
