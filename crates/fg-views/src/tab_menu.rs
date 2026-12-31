//! The menus of the tab bar: what can be done with a tab, and with the window's tabs and panes (Files' button for tab
//! actions, `UserControls/TabBar/TabBar.xaml:97-230`).

use crate::tab_bar::{can_leave, close, close_beside, in_bar, new_window};
use crate::{commands, kept_tabs};
use glint_explorer::explorer::{self, Explorer, TabId};
use glint_kit::kit::prelude::*;
use glint_kit::{i18n, t};
use glint_views::components::command_bar::keys_of;
use glint_views::components::menus::{Entry, Node};

/// What a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Duplicate(TabId),
    /// The tab stands first and stays (`true`), or is one like the others again.
    Keep(TabId, bool),
    /// Asks for its name.
    Name(TabId),
    /// The tab goes into a window of its own.
    Window(TabId),
    Close(TabId),
    /// All tabs but this one go.
    Others(TabId),
    /// Those before it go.
    Before(TabId),
    /// Those after it go.
    After(TabId),
    /// The panes of the tab are pinned to the sidebar as a group.
    Pin(TabId),
    /// This group isn't any more.
    Unpin(TabId),
    /// A command, by its code.
    Command(&'static str),
}

impl Pick {
    pub(crate) fn run(self, window: &mut Window, cx: &mut App) {
        let explorer = explorer::explorer(cx);
        match self {
            Self::Duplicate(id) => explorer.update(cx, |e, cx| e.duplicate_tab(id, cx)),
            Self::Keep(id, pinned) => explorer.update(cx, |e, cx| e.pin_tab(id, pinned, cx)),
            Self::Name(id) => kept_tabs::ask_name(Some(id), window, cx),
            Self::Window(id) => new_window(id, None, window, cx),
            Self::Close(id) => close(Some(id), window, cx),
            Self::Others(id) => explorer.update(cx, |e, cx| e.close_other_tabs(id, cx)),
            Self::Before(id) => explorer.update(cx, |e, cx| close_beside(Some(id), true, e, cx)),
            Self::After(id) => explorer.update(cx, |e, cx| close_beside(Some(id), false, e, cx)),
            Self::Pin(id) => explorer.update(cx, |e, cx| {
                e.pin_set(id, cx);
            }),
            Self::Unpin(id) => explorer.update(cx, |e, cx| {
                if let Some(pin) = e.set_of(id).and_then(|set| set.pin.clone()) {
                    e.unpin_set(&pin, cx);
                }
            }),
            Self::Command(code) => {
                if let Some(command) = commands::of(code) {
                    window.dispatch_action((command.action)(), cx);
                }
            }
        }
    }
}

/// A row for the command `code`, with its key. None where the app has no such command.
fn command(code: &'static str, cx: &App) -> Option<Node> {
    let command = commands::of(code)?;
    let mut row = Entry::pick(i18n::translate(command.what), command.sign, Pick::Command(code));
    row.hint = keys_of(&*(command.action)()).map(SharedString::from);
    let can = commands::can(&[command], cx).contains(&true);
    Some(row.disabled(!can).node())
}

/// The rows of the menu of the tab `id`, whose neighbors are below each other (`aside`) or beside.
pub(crate) fn of_tab(id: TabId, aside: bool, cx: &App) -> Vec<Node> {
    let e: &Explorer = explorer::explorer(cx).read(cx);
    let tabs = in_bar(e).map(|(tabs, _)| tabs.to_vec()).unwrap_or_default();
    let at = tabs.iter().position(|tab| *tab == id).unwrap_or(0);
    let closes = |tabs: &[TabId]| tabs.iter().any(|&tab| !e.is_pinned(tab));
    let (before, after) = (closes(&tabs[..at]), tabs.get(at + 1..).is_some_and(closes));
    let more = before || after;
    let row = |label: SharedString, sign: IconName, pick: Pick, can: bool| {
        Entry::pick(label, sign, pick).disabled(!can).node()
    };
    let mut rows: Vec<Node> = command("NewTab", cx).into_iter().collect();
    rows.push(row(t!("Duplicate tab"), IconName::CopyPlus, Pick::Duplicate(id), true));
    let pinned = e.is_pinned(id);
    rows.push(if pinned {
        row(t!("Unpin tab"), IconName::PinOff, Pick::Keep(id, false), true)
    } else {
        row(t!("Pin tab"), IconName::Pin, Pick::Keep(id, true), true)
    });
    rows.push(row(t!("Rename tab…"), IconName::PenLine, Pick::Name(id), true));
    rows.push(row(
        t!("Move tab to a new window"),
        IconName::AppWindow,
        Pick::Window(id),
        can_leave(id, cx),
    ));
    if let Some(set) = e.set_of(id) {
        rows.push(if set.pin.is_some() {
            row(t!("Unpin group"), IconName::PinOff, Pick::Unpin(id), true)
        } else {
            row(t!("Pin group to the sidebar"), IconName::Pin, Pick::Pin(id), true)
        });
    }
    rows.push(Node::Separator);
    rows.push(row(t!("Close tab"), IconName::X, Pick::Close(id), true));
    if aside {
        let above = (t!("Close tabs above"), IconName::ArrowUpToLine);
        let below = (t!("Close tabs below"), IconName::ArrowDownToLine);
        rows.push(row(above.0, above.1, Pick::Before(id), before));
        rows.push(row(below.0, below.1, Pick::After(id), after));
    } else {
        rows.extend(beside(id, before, after, row));
    }
    rows.push(row(t!("Close other tabs"), IconName::X, Pick::Others(id), more));
    rows.push(Node::Separator);
    rows.extend(command("ReopenClosedTab", cx));
    rows
}

/// The rows that close the tabs on each side of the tab `id`, made by `row`: whether there are any `before` it and `after`.
fn beside(id: TabId, before: bool, after: bool, row: impl Fn(SharedString, IconName, Pick, bool) -> Node) -> [Node; 2] {
    // Before is on the right where the text runs from there.
    let (left, right) = if i18n::is_rtl() {
        ((Pick::After(id), after), (Pick::Before(id), before))
    } else {
        ((Pick::Before(id), before), (Pick::After(id), after))
    };
    [
        row(t!("Close tabs to the left"), IconName::ArrowLeftToLine, left.0, left.1),
        row(
            t!("Close tabs to the right"),
            IconName::ArrowRightToLine,
            right.0,
            right.1,
        ),
    ]
}

/// The rows of the button for tab actions.
pub(crate) fn of_window(cx: &App) -> Vec<Node> {
    let one = |code| command(code, cx);
    let mut rows: Vec<Node> = ["NewWindow", "ToggleCompactOverlay"]
        .into_iter()
        .filter_map(one)
        .collect();
    rows.push(Node::Separator);
    rows.extend(
        ["SplitPaneVertically", "SplitPaneHorizontally", "CloseActivePane"]
            .into_iter()
            .filter_map(one),
    );
    rows.push(Node::Separator);
    rows.extend(
        ["DuplicateSelectedTab", "ReopenClosedTab", "CloseOtherTabsSelected"]
            .into_iter()
            .filter_map(one),
    );
    rows
}
