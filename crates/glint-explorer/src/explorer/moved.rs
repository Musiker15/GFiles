//! What Glint renamed or moved itself takes along what Glint knows of it: the tabs in it with their Back and Forward, the
//! closed tabs, and all that is saved of it: pins, its own view, saved searches, workspaces and visits. What another
//! program does isn't followed: Windows tells that a folder went, not where to.

use super::history::Visit;
use super::model::Explorer;
use super::tab::{ScrollMemo, Selection, Tab, folder_key};
use super::types::{ExplorerEvent, TabId};
use crate::persistence;
use glint_model::location::{Location, Moves};
use gpui_kit::Context;
use std::path::PathBuf;
use std::sync::Arc;

impl Explorer {
    /// Takes what Glint knows of the items in `moves` along to where they are now.
    pub(super) fn take_along(&mut self, moves: &Moves, cx: &mut Context<Self>) {
        if moves.is_empty() {
            return;
        }
        // The saved state and the explorer each have a copy, and the explorer's is saved over the other one.
        persistence::follow(cx, moves);
        if self.memory.follow(moves) {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
        let closed = self.closed_tabs.iter_mut().flat_map(|closed| &mut closed.folders);
        let homes = self.sets.values_mut().flat_map(|set| set.homes.values_mut());
        let compared = self.compare.pair.iter_mut().flatten();
        for location in closed.map(|folder| &mut folder.location).chain(homes).chain(compared) {
            go_along(location, moves);
        }
        let tabs = self.tabs.iter_mut();
        let along: Vec<TabId> = tabs.filter_map(|(id, tab)| tab.follow(moves).then_some(*id)).collect();
        self.trees.follow(moves);
        for held in &mut self.ops.basket {
            if let Some(there) = moves.text(held) {
                *held = there;
            }
        }
        // A folder that is open further down can have gone where the tab's own stayed.
        let trees = self.tabs.iter_mut();
        let trees: Vec<TabId> = trees
            .filter_map(|(id, tab)| tab.tree.follow(moves).then_some(*id))
            .collect();
        for id in trees {
            // One that isn't on screen is read when it is shown.
            if self.visible_tabs().contains(&id) {
                self.read_branches(id, cx);
            }
        }
        for &id in &along {
            self.freezes.release(id, &self.ops.cut);
            let find = self.tabs.get(&id).and_then(|tab| tab.find.as_ref());
            if let Some((query, scope)) = find.map(|find| (find.query.clone(), find.scope.clone())) {
                self.run_find_again(id, &query, scope, cx).detach();
            } else if self.visible_tabs().contains(&id) {
                // Its items are listed by the paths they had. A tab that isn't on screen is read when it is shown.
                self.reload(Some(id), cx).detach();
            }
            cx.emit(ExplorerEvent::TabChanged(id));
        }
        self.sync_watches();
        // Also for the closed tabs, which are saved with the session.
        self.changed(cx);
    }
}

/// Takes `location` along, and says whether it went.
fn go_along(location: &mut Location, moves: &Moves) -> bool {
    let there = moves.location(location);
    let went = there.is_some();
    if let Some(there) = there {
        *location = there;
    }
    went
}

/// Takes `path` along.
pub(super) fn path_along(path: &mut PathBuf, moves: &Moves) {
    if let Some(there) = moves.path(path) {
        *path = there;
    }
}

impl Tab {
    /// Takes the tab along, with its history. Whether the folder it shows, or the one its search is in, has another path.
    fn follow(&mut self, moves: &Moves) -> bool {
        for visit in self.back.iter_mut().chain(&mut self.forward) {
            visit.follow(moves);
        }
        let was = self.folder_key();
        let mut went = go_along(&mut self.location, moves);
        if let Some(find) = &mut self.find {
            went |= go_along(&mut find.scope, moves);
        }
        for path in &mut self.wanted {
            path_along(path, moves);
        }
        for closed in &mut self.closed {
            closed.follow(moves);
        }
        if went {
            self.selection.follow(moves);
            let now = self.folder_key();
            follow_scroll(&mut self.scroll, &was, &now);
            // The folder of its archive is watched by what the listing says, before it is read again.
            if let Some(archive) = self.listing.as_mut().and_then(|listing| listing.archive.as_mut()) {
                path_along(&mut archive.outer, moves);
            }
            // A read that is under way is of the path it had. One of a folder that the tab is on its way to goes on.
            if !self.loading {
                self.nav.overtake();
            }
        }
        went
    }
}

impl Visit {
    fn follow(&mut self, moves: &Moves) {
        // What was selected can be the item that moved, in a folder that didn't.
        self.selection.follow(moves);
        let was = folder_key(&self.location);
        go_along(&mut self.location, moves);
        follow_scroll(&mut self.scroll, &was, &folder_key(&self.location));
        if let Some(search) = &mut self.search
            && go_along(&mut search.scope, moves)
        {
            // Its results have the paths they had: it is searched for again.
            search.run = None;
        }
    }
}

/// Where the folder `was` was scrolled is where it is as `now`, in a list and in a grid.
fn follow_scroll(scroll: &mut Option<ScrollMemo>, was: &str, now: &str) {
    if let Some(memo) = scroll
        && let Some(shown_as) = memo.key.strip_prefix(was)
        && (shown_as.is_empty() || shown_as.starts_with(':'))
    {
        memo.key = format!("{now}{shown_as}");
    }
}

impl Selection {
    fn follow(&mut self, moves: &Moves) {
        if self.iter().any(|path| moves.path(path).is_some()) {
            let there: Vec<_> = self
                .iter()
                .map(|path| moves.path(path).unwrap_or_else(|| path.into()))
                .collect();
            self.paths = Arc::new(there.iter().map(PathBuf::as_path).collect());
        }
        for path in [&mut self.anchor, &mut self.focus].into_iter().flatten() {
            path_along(path, moves);
        }
    }
}
