//! What a press and a resting pointer mean in the list and the grid beyond selecting: which press is the second of a
//! double click, what one click opens, and the item the pointer rests on. How an app wants them is in
//! [`Habits`](glint_model::habits::Habits).

use crate::explorer::{Explorer, TabId};
use crate::kit::prelude::*;
use glint_model::entries::{FileEntry, is_recycled};
use glint_model::habits::habits;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the pointer rests on an item before it is selected, where resting selects.
pub(crate) const SELECTS_AFTER: Duration = Duration::from_secs(1);

/// What a press was on: an item or the empty part, in a folder a tab was sent to.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Spot {
    tab: TabId,
    sent: u64,
    item: Option<PathBuf>,
}

impl Spot {
    /// `item` (or the empty part) in what `pane` shows now.
    pub(crate) fn in_pane(pane: usize, item: Option<&Path>, explorer: &Explorer) -> Option<Self> {
        explorer.pane_tab(pane).map(|tab| Self {
            tab: tab.id,
            sent: tab.times_sent(),
            item: item.map(Path::to_path_buf),
        })
    }

    fn folder(&self) -> (TabId, u64) {
        (self.tab, self.sent)
    }
}

/// The last press with the left button. Windows counts quick presses at one place as clicks of one sequence whatever
/// is under them: the first may have opened a folder, and the next ones are then on one of its items.
#[derive(Default)]
pub(crate) struct LastPress {
    on: Option<Spot>,
    /// The tab and the folder the sequence began in.
    began: Option<(TabId, u64)>,
}

impl LastPress {
    /// A press on `spot`. Whether it is the second or a later one of a sequence that began in this folder, and the one
    /// before was on `spot` too.
    pub(crate) fn again(&mut self, spot: Option<Spot>, event: &MouseDownEvent) -> bool {
        let folder = spot.as_ref().map(Spot::folder);
        if event.click_count < 2 || self.on.is_none() {
            self.began = folder;
        }
        let twice = event.click_count >= 2 && spot.is_some() && self.on == spot && self.began == folder;
        self.on = spot;
        twice
    }

    /// Whether a press on `spot` goes on with a sequence that began in another folder.
    pub(crate) fn began_elsewhere(&self, spot: Option<&Spot>, event: &MouseDownEvent) -> bool {
        event.click_count >= 2 && self.on.is_some() && self.began != spot.map(Spot::folder)
    }

    /// Whether the button went down on `spot`, and the tab hasn't gone anywhere since.
    pub(crate) fn was_on(&self, spot: Option<&Spot>) -> bool {
        spot.is_some() && self.on.as_ref() == spot
    }

    /// What was pressed was dragged, or a rectangle was drawn: the next press is a first one.
    pub(crate) fn forget(&mut self) {
        *self = Self::default();
    }
}

/// What a view keeps of the pointer between its events.
#[derive(Default)]
pub(crate) struct Pointed {
    pub(crate) last_press: LastPress,
    /// The pointer rests on an item: the wait before it is looked at ahead (`aware::rest_on`).
    pub(crate) resting: Option<Task<()>>,
    /// And, where resting selects, the wait before it is selected.
    pub(crate) selecting: Option<Task<()>>,
    /// The item both waits are for.
    over: Option<PathBuf>,
    /// In the grid: the right button went down and nothing was dragged with it. Let go, it opens a menu.
    pub(crate) menu_waits: bool,
}

impl Pointed {
    /// The pointer came to the item at `path`, or left it. Whether the waits are to begin, for this item. The next item
    /// may hear of the pointer before the one it left does: that one no longer stops anything.
    pub(crate) fn comes_to(&mut self, path: &Path, hovered: bool) -> bool {
        if hovered || self.over.as_deref() == Some(path) {
            self.resting = None;
            self.selecting = None;
            self.over = hovered.then(|| path.to_path_buf());
        }
        hovered
    }
}

/// Whether one click opens `entry`. An item in the Recycle Bin is only looked at, and a window that answers a
/// program's dialog hands over what is opened: both take a double click whatever the habit.
pub(crate) fn one_click_opens(entry: &FileEntry, explorer: &Explorer) -> bool {
    let habits = habits();
    let wanted = if entry.dir {
        habits.click_opens_folders
    } else {
        habits.click_opens_files
    };
    wanted && explorer.choosing().is_none() && !is_recycled(entry)
}

/// Whether the press `event` on `spot` is one too many: where one click opens folders, whoever double-clicks out of
/// habit has the second press land in the folder the first one opened. It does nothing there, and nor do more of them.
pub(crate) fn one_too_many(last: &LastPress, spot: Option<&Spot>, event: &MouseDownEvent) -> bool {
    habits().click_opens_folders && last.began_elsewhere(spot, event)
}

/// The press `event` on `entry`: opens it once the button is let go, unless it is dragged first. Only the first press
/// at a place does, so whoever double-clicks out of habit opens nothing in the folder the first click opened.
pub(crate) fn opens_when_let_go(entry: &FileEntry, event: &MouseDownEvent, explorer: &Explorer) -> bool {
    let held = event.modifiers;
    let plain = !held.control && !held.shift && !held.platform;
    plain && event.click_count < 2 && one_click_opens(entry, explorer)
}

/// Whether the press `event` on the empty part, the second of a double click, goes to the folder above. A button on
/// the empty part (a search's "Try again") has kept the window from doing anything else with a press on it.
pub(crate) fn goes_up(event: &MouseDownEvent, window: &Window) -> bool {
    let held = event.modifiers;
    habits().blank_goes_up && !held.control && !held.shift && !held.platform && !window.default_prevented()
}

/// Selects `path` in what `pane` shows, where the pointer has rested on it: with Ctrl it is added, with Shift
/// everything up to it is selected. Not while a menu is open, a name is typed or files are dragged over the window.
pub(crate) fn select_rested(
    pane: usize,
    path: &Path,
    explorer: &Entity<Explorer>,
    window: &Window,
    cx: &mut Context<impl Sized>,
) {
    if crate::components::menus::showing(cx) || cx.has_active_drag() {
        return;
    }
    let held = window.modifiers();
    explorer.update(cx, |explorer, cx| {
        let Some(tab) = explorer.pane_tab(pane).filter(|tab| tab.renaming.is_none()) else {
            return;
        };
        explorer.select_rested(tab.id, path, held.control || held.platform, held.shift, cx);
    });
}

#[cfg(test)]
pub(super) mod tests;
