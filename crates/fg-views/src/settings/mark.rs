//! Which tab has the settings. Glint knows no such place: the tab lies on This PC and is remembered here, until it is
//! sent somewhere else.

use super::SettingsTab;
use glint_explorer::explorer::{self, Explorer, Tab, TabId};
use glint_kit::kit::prelude::*;
use glint_model::location::{Location, Place};

/// The tab with the settings, for the window to observe.
pub struct Marked {
    tab: TabId,
    /// How often it was sent somewhere by then ([`Tab::times_sent`]).
    sent: u64,
    /// What it shows, once it was drawn. It goes with the mark.
    view: Option<Entity<SettingsTab>>,
}

impl Global for Marked {}

/// The section asked for and not shown yet.
pub(super) struct Asked(Option<String>);

impl Global for Asked {}

fn is_marked(tab: &Tab, cx: &App) -> bool {
    cx.try_global::<Marked>()
        .is_some_and(|marked| marked.tab == tab.id && marked.sent == tab.times_sent())
}

/// Whether `tab` shows the settings: a search from there shows what it finds instead.
#[must_use]
pub fn shows(tab: &Tab, cx: &App) -> bool {
    tab.find.is_none() && is_marked(tab, cx)
}

/// The tab with the settings, if there is one.
#[must_use]
pub fn tab(explorer: &Explorer, cx: &App) -> Option<TabId> {
    let tab = explorer.tab(cx.try_global::<Marked>()?.tab)?;
    is_marked(tab, cx).then_some(tab.id)
}

/// Brings the settings to the front, in a tab of their own, and there the page with `section` if one is asked for.
pub fn open(section: Option<&str>, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    let there = tab(explorer.read(cx), cx);
    let marked = explorer.update(cx, |e, cx| {
        match there {
            Some(tab) => e.activate_tab(tab, cx),
            None => e.new_tab(Some(Location::Place(Place::ThisPc)), cx),
        }
        if e.active_tab().is_some_and(|tab| tab.find.is_some()) {
            e.clear_find(cx);
        }
        e.active_tab().map(|tab| (tab.id, tab.times_sent()))
    });
    if let Some((tab, sent)) = marked {
        let view = there.and_then(|_| cx.try_global::<Marked>()?.view.clone());
        cx.set_global(Marked { tab, sent, view });
    }
    if let Some(section) = section {
        cx.set_global(Asked(Some(section.to_string())));
    }
}

/// The settings as their tab shows them. None without one.
pub fn view(window: &mut Window, cx: &mut App) -> Option<Entity<SettingsTab>> {
    let marked = cx.try_global::<Marked>()?;
    if let Some(view) = &marked.view {
        return Some(view.clone());
    }
    let view = cx.new(|cx| SettingsTab::new(window, cx));
    cx.global_mut::<Marked>().view = Some(view.clone());
    Some(view)
}

/// [`view`], where the active tab shows the settings and they were drawn.
#[must_use]
pub fn in_front(cx: &App) -> Option<Entity<SettingsTab>> {
    let tab = explorer::explorer(cx).read(cx).active_tab()?;
    if shows(tab, cx) { drawn(cx) } else { None }
}

/// [`view`], if it was drawn.
#[must_use]
pub fn drawn(cx: &App) -> Option<Entity<SettingsTab>> {
    cx.try_global::<Marked>()?.view.clone()
}

/// Lets go of the settings once their tab is gone or shows something else.
pub fn tidy(cx: &mut App) {
    if cx.has_global::<Marked>() && tab(explorer::explorer(cx).read(cx), cx).is_none() {
        cx.remove_global::<Marked>();
    }
}

/// Lets go of the settings: the window is gone.
pub fn let_go(cx: &mut App) {
    if cx.has_global::<Marked>() {
        cx.remove_global::<Marked>();
    }
}

/// The section asked for, once.
pub(super) fn take_asked(cx: &mut App) -> Option<String> {
    // Not taken where there is none: taking it tells who observes it.
    cx.try_global::<Asked>()?.0.as_ref()?;
    cx.global_mut::<Asked>().0.take()
}
