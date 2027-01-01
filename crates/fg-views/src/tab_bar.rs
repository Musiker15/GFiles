//! Files' tab bar: the window's tabs side by side in the title bar, each with its place's picture, its name and a
//! button that closes it, and "+" after the last. Below each other at the side of the window they are the same tabs
//! ([`crate::tab_column`]). Measures are Files v4.4's (`UserControls/TabBar/TabBar.xaml`) and
//! `WinUI`'s where Files sets none (`controls/dev/TabView/TabView_themeresources.xaml`).

use crate::choices::{Choices, Chosen, NewTab, choices};
use crate::drops::{self, Held, OPENS_TAB};
use crate::sidebar::asks_for_menu;
use crate::split::fits;
use crate::{closing, kept_tabs, place, profiles, settings, tab_column, tab_menu, tab_names, tab_search};
use fg_theme::{FilesPalette, palette};
use glint_explorer::explorer::{self, Explorer, Tab, TabId};
use glint_explorer::persistence;
use glint_explorer::platform::secondary;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::entries::InArchive;
use glint_model::location::{Location, Place};
use glint_model::mosaic::{Mosaic, Side, Spot};
use glint_views::components::hop::{self, Kind, Mark};
use glint_views::components::menus::{MenuViewEvent, Node, OpenMenu, Opens};
use std::cell::Cell;
use std::rc::Rc;

/// The air above the tabs (`TabBar.xaml:75-78`).
const ABOVE: Pixels = px(10.);
/// `TabViewItemMinHeight`.
const TAB_HEIGHT: Pixels = px(32.);
/// The whole bar's height: the tabs, and the room over them that drags the window.
pub const HEIGHT: Pixels = px(42.);
/// How high the title bar is while the tabs are at the side: as high as Windows' own.
const HEIGHT_WITHOUT: Pixels = px(32.);
/// `TabViewItemMinWidth`: narrower than this the bar scrolls.
const TAB_LEAST: Pixels = px(100.);
/// `TabViewItemMaxWidth`: as wide as a tab gets, and is while there is room.
const TAB_MOST: Pixels = px(240.);
/// A pinned tab is its picture alone, or with the name it was given up to this wide.
const PINNED: Pixels = px(40.);
const PINNED_NAMED_MOST: Pixels = px(140.);
/// `OverlayCornerRadius`, at the top corners only (`Styles/TabBarStyles.xaml:65, 144`).
const TAB_RADIUS: Pixels = px(8.);
/// `TabViewItemHeaderIconSize`, and the room after it (`TabViewItemHeaderIconMargin`).
const PICTURE: Pixels = px(16.);
const PICTURE_GAP: Pixels = px(10.);
/// `TabViewItemHeaderFontSize`.
const TEXT: Pixels = px(12.);
/// `TabViewItemHeaderCloseButtonWidth` and `Height`, and the glyph (`TabViewItemHeaderCloseFontSize`).
const CLOSE_WIDTH: Pixels = px(32.);
const CLOSE_HEIGHT: Pixels = px(24.);
const CLOSE_GLYPH: Pixels = px(12.);
/// The line between two tabs: `TabViewItemSeparatorMargin` leaves 16 of the tab's 32 px.
const SEPARATOR_HEIGHT: Pixels = px(16.);
/// The "+" (`TabBar.xaml:237-256`).
const PLUS: Pixels = px(30.);
/// How wide the button with the profile's name gets.
const NAME_MOST: Pixels = px(140.);
/// What stays free after the "+" to drag the window by (`TabBar.xaml.cs:433-439`).
const DRAG_ROOM: Pixels = px(40.);
/// The corners of a tab among others below each other: those of the sidebar's rows.
const ROW_RADIUS: Pixels = px(4.);
/// The line that shows where a dragged tab would go.
const GAP_LINE: Pixels = px(2.);
/// What the window's own buttons take at the end of the bar (Files' fallback, `TabBar.xaml.cs:433-439`).
pub const CAPTION_ROOM: Pixels = px(138.);

/// The tab bar of a window: the tabs of the explorer's first pane.
pub struct TabBar {
    scroll: ScrollHandle,
    /// The tab that was on screen at the last frame, and how it stood: another one is scrolled to.
    shown: Option<(TabId, Stands)>,
    /// The tab that dragged files are over.
    held: Held<TabId>,
    /// The gap a dragged tab would go into: before the tab of this number, or after the last.
    gap: Option<usize>,
    /// The tab that is dragged.
    dragged: Option<TabId>,
    /// The tab clicked last. A tab that opens under the pointer gets the second click of two alone.
    clicked: Option<TabId>,
    /// The menu of a tab, or that of the button for tab actions.
    menu: Option<OpenMenu>,
    /// In place of the tabs, in a window that answers a program's dialog: it has one.
    lead: Option<AnyView>,
    /// How the tabs stood at the last frame.
    stood: Stands,
    /// Where that button is.
    actions: Rc<Cell<Bounds<Pixels>>>,
    /// Where the button with the profile is.
    profile: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: [Subscription; 2],
}

/// How the tabs stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    /// Beside each other in the title bar.
    Above,
    /// Below each other at the side of the window.
    Aside,
    /// The same, with so little room that a tab is its picture alone.
    Narrow,
}

/// Whether a tab is pinned, and what of it a pinned one shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pinned {
    No,
    Icon,
    /// With the name that a person gave it.
    IconAndName,
}

/// What one tab shows.
pub(crate) struct TabView {
    pub(crate) id: TabId,
    /// Its place in element ids.
    key: usize,
    pub(crate) name: SharedString,
    /// The folder that tells it from another tab of its name.
    behind: Option<SharedString>,
    /// Its whole path, or its name where it has none.
    pub(crate) path: SharedString,
    pub(crate) glyph: place::Glyph,
    pub(crate) active: bool,
    pinned: Pinned,
    /// Whether a line stands between it and the next one.
    separated: bool,
}

impl TabView {
    /// What is drawn of it where the tabs stand so: its picture, or that and its name, with a button to close it or without.
    fn shows(&self, stands: Stands) -> Pinned {
        match (stands, self.pinned) {
            (Stands::Narrow, _) => Pinned::Icon,
            (Stands::Aside, Pinned::Icon) => Pinned::IconAndName,
            (_, pinned) => pinned,
        }
    }

    /// Its name, and the folder that tells it from another of that name.
    fn said(&self) -> SharedString {
        match &self.behind {
            Some(behind) => format!("{} \u{b7} {behind}", self.name).into(),
            None => self.name.clone(),
        }
    }

    /// The same as it is drawn: the folder is dimmed.
    fn words(&self, p: &FilesPalette) -> StyledText {
        let words = self.said();
        let dim = HighlightStyle {
            color: Some(p.text_secondary),
            font_weight: Some(FontWeight::NORMAL),
            ..HighlightStyle::default()
        };
        let behind = self.behind.is_some().then_some((self.name.len()..words.len(), dim));
        StyledText::new(words).with_highlights(behind)
    }
}

/// A tab that is dragged, and what follows the pointer then: its picture and its name.
#[derive(Clone)]
struct DraggedTab {
    id: TabId,
    name: SharedString,
    glyph: place::Glyph,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row_start()
            .h(TAB_HEIGHT)
            .max_w(TAB_MOST)
            .px(px(8.))
            .gap(PICTURE_GAP)
            .rounded(TAB_RADIUS)
            .border_1()
            .border_color(p.card_stroke)
            .bg(theme::tokens(cx).popover)
            .text_size(TEXT)
            .text_color(p.text)
            .child(div().flex_none().child(place::picture(self.glyph, PICTURE, cx)))
            .child(div().min_w_0().truncate().child(self.name.clone()))
    }
}

/// The gap that a tab let go `at` a point takes among `tabs`, in their order: before the first whose middle the pointer
/// hasn't passed, or after the last.
fn gap_at(at: Point<Pixels>, tabs: &[Bounds<Pixels>], stands: Stands, rtl: bool) -> usize {
    let before = |tab: &Bounds<Pixels>| match stands {
        Stands::Above if rtl => at.x > tab.center().x,
        Stands::Above => at.x < tab.center().x,
        Stands::Aside | Stands::Narrow => at.y < tab.center().y,
    };
    tabs.iter().position(before).unwrap_or(tabs.len())
}

/// Where a tab may go among others of which the first `pinned` are pinned, let go in `gap`: a pinned one stays among
/// those, and any other behind them.
pub(crate) fn gap_for(gap: usize, is_pinned: bool, pinned: usize) -> usize {
    if is_pinned { gap.min(pinned) } else { gap.max(pinned) }
}

/// The number of the pane with the window's tabs: the other one of a tab that has two is only a folder of it.
#[must_use]
pub fn list_pane(explorer: &Explorer) -> usize {
    explorer.lists().first().copied().unwrap_or(0)
}

/// The window's tabs, and the one shown.
#[must_use]
pub fn in_bar(explorer: &Explorer) -> Option<(&[TabId], TabId)> {
    let pane = explorer.panes().get(list_pane(explorer))?;
    Some((&pane.tabs, pane.active))
}

/// Whether `id` is the tab shown.
fn is_front(explorer: &Explorer, id: TabId) -> bool {
    in_bar(explorer).is_some_and(|(_, front)| front == id)
}

/// What a new tab opens that is opened for no folder: the home page, as in Files, or what Settings say.
fn opened_new(explorer: &Explorer, choices: &Choices) -> Location {
    let home = Location::Place(Place::ThisPc);
    match choices.new_tab {
        NewTab::HomePage => home,
        NewTab::Here => explorer.current_location().clone(),
        // An empty text is the home page too.
        NewTab::Picked => Location::parse(&choices.new_tab_folder),
    }
}

/// Opens a tab as Files' "+" does, on what `opened_new` says, with a second pane on it where every new tab is to have
/// two.
pub fn open_new(explorer: &mut Explorer, cx: &mut Context<Explorer>) {
    if explorer.choosing().is_some() {
        // The window of a program's dialog has one tab, which stays where it is.
        return;
    }
    let choices = choices(cx).clone();
    let opened = opened_new(explorer, &choices);
    explorer.new_tab_or_home_page(opened.clone(), cx);
    if choices.two_panes && explorer.has_room_for_two() {
        let side = if choices.panes_over { Side::Bottom } else { Side::End };
        let first = explorer.active_pane();
        let spot = Spot::Beside(first, side);
        if fits(Mosaic::of(first), &spot, cx) {
            explorer.tile_folder_or_home_page(opened, &spot, cx);
            explorer.focus_pane(first, cx);
        }
    }
}

/// Closes the tabs `before` the tab `id`, or the one shown, or those after it. The pinned ones stay.
pub fn close_beside(id: Option<TabId>, before: bool, explorer: &mut Explorer, cx: &mut Context<Explorer>) {
    let Some((tabs, active)) = in_bar(explorer) else { return };
    let id = id.unwrap_or(active);
    let Some(at) = tabs.iter().position(|tab| *tab == id) else {
        return;
    };
    let gone = if before { &tabs[..at] } else { &tabs[at + 1..] };
    let gone: Vec<TabId> = gone.iter().copied().filter(|&tab| !explorer.is_pinned(tab)).collect();
    // Shown first, so that closing the others never brings up one that is about to go.
    if gone.contains(&active) {
        explorer.activate_tab(id, cx);
    }
    for tab in gone {
        explorer.close_tab(Some(tab), cx);
    }
}

/// How a window is asked to begin on a place that isn't a folder: the home page, whose own name is empty, by Windows' for
/// This PC.
const PLACES: [(Place, &str); 5] = [
    (Place::ThisPc, "shell:MyComputerFolder"),
    (Place::RecycleBin, "shell:RecycleBinFolder"),
    (Place::Recent, "shell:Recent"),
    (Place::Gallery, "shell:Gallery"),
    (Place::Network, "shell:NetworkPlacesFolder"),
];

/// What a window is asked for that is to show `location`.
#[must_use]
pub fn asked_for(location: &Location) -> Location {
    let place = PLACES.iter().find(|(place, _)| *location == Location::Place(*place));
    place.map_or_else(|| location.clone(), |(_, name)| Location::from_path(name))
}

/// What a window that was started on `folder` shows.
#[must_use]
pub fn place_of_start(folder: &Location) -> Location {
    let place = PLACES.iter().find(|(_, name)| folder.text() == *name);
    place.map_or_else(|| folder.clone(), |(place, _)| Location::Place(*place))
}

/// Whether the tab `id` can go into a window of its own, which is given one folder or place: the last one stays, and so
/// does what would be lost, which is a search, the settings, all but one of several panes and a pin.
pub(crate) fn can_leave(id: TabId, cx: &App) -> bool {
    let e = explorer::explorer(cx).read(cx);
    let alone = in_bar(e).is_none_or(|(tabs, _)| tabs.len() < 2);
    let whole = |tab: &Tab| tab.find.is_none() && !settings::shows(tab, cx);
    !alone && !e.is_pinned(id) && e.set_of(id).is_none() && e.tab(id).is_some_and(whole)
}

/// The tab `id` gets a window of its own, with its corner at `at` in this one or in the middle, and is closed here once
/// that window has started. The last one stays, and so does one that would lose something.
pub fn new_window(id: TabId, at: Option<Point<Pixels>>, window: &mut Window, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    if !can_leave(id, cx) {
        return;
    }
    let Some(folder) = explorer.read(cx).tab(id).map(|tab| asked_for(&tab.location)) else {
        return;
    };
    let at = at.map(|at| secondary::screen_point(window, at));
    secondary::open_window(window, cx, &folder, at, move |_, cx| {
        explorer.update(cx, |e, cx| {
            // Another one may have been closed since.
            if in_bar(e).is_some_and(|(tabs, _)| tabs.len() > 1) {
                e.close_tab(Some(id), cx);
            }
        });
    });
}

/// Closes the tab `id`, or the one shown, with its second pane. The last one takes its window with it, as in Files, asked first if
/// something still runs ([`closing`]).
pub fn close(id: Option<TabId>, window: &mut Window, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    let bar = in_bar(explorer.read(cx)).map(|(tabs, active)| (tabs.len(), active));
    let Some((tabs, active)) = bar else { return };
    if tabs < 2 {
        closing::close(window, cx);
    } else {
        explorer.update(cx, |explorer, cx| explorer.close_tab(Some(id.unwrap_or(active)), cx));
    }
}

impl TabBar {
    /// The bar for the app's explorer (`explorer::init` must have run). It draws again whenever the explorer changes.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let explorer = explorer::explorer(cx);
        Self {
            scroll: ScrollHandle::new(),
            shown: None,
            held: Held::default(),
            gap: None,
            dragged: None,
            clicked: None,
            menu: None,
            lead: None,
            stood: Stands::Above,
            actions: Rc::default(),
            profile: Rc::default(),
            _subscriptions: [
                cx.observe(&explorer, |_, explorer, cx| {
                    if let Some((_, front)) = in_bar(explorer.read(cx)) {
                        tab_search::used(front, cx);
                    }
                    cx.notify();
                }),
                cx.observe_global::<Chosen>(|_, cx| cx.notify()),
            ],
        }
    }

    pub(crate) fn views(cx: &App) -> Vec<TabView> {
        let explorer = explorer::explorer(cx).read(cx);
        let Some((tabs, front)) = in_bar(explorer) else {
            return Vec::new();
        };
        let mut alone: Vec<(String, Location)> = Vec::new();
        let mut views: Vec<TabView> = tabs
            .iter()
            .filter_map(|&id| {
                // Files names both panes (`NavigationHelpers.cs:170`), and has the first one's icon.
                let folders = explorer.set_of(id).map_or_else(|| vec![id], |set| set.laid.panes());
                let folders: Vec<&Tab> = folders.into_iter().filter_map(|id| explorer.tab(id)).collect();
                // A pinned group may have a name of its own.
                let pin = explorer.set_of(id).and_then(|set| set.pin.as_ref());
                let kept = persistence::pinned_sets(cx).iter().find(|kept| Some(&kept.id) == pin);
                let given = kept.and_then(|kept| kept.name.clone());
                let names = folders.iter().map(|tab| place::tab_name(explorer, tab, cx));
                let own = explorer.given_name(id).map(str::to_owned);
                let by_person = own.is_some();
                let pinned = match (explorer.is_pinned(id), by_person) {
                    (false, _) => Pinned::No,
                    (true, false) => Pinned::Icon,
                    (true, true) => Pinned::IconAndName,
                };
                let name = own
                    .or(given)
                    .map_or_else(|| names.collect::<Vec<_>>().join(" | ").into(), SharedString::from);
                let paths = folders.iter().map(|tab| {
                    if tab.location.is_folder_path() && !settings::shows(tab, cx) {
                        tab.location.text().into_owned()
                    } else {
                        place::tab_name(explorer, tab, cx).to_string()
                    }
                });
                let path = paths.collect::<Vec<_>>().join(" | ").into();
                // A tab with two panes says where both are already, one with a name was told apart by whoever gave it, and
                // the settings are nowhere.
                alone.push(match &folders[..] {
                    [tab] if !by_person && !settings::shows(tab, cx) => (name.to_string(), tab.location.clone()),
                    _ => (format!("{name}|{}", id.0), Location::Place(Place::ThisPc)),
                });
                Some(TabView {
                    id,
                    key: usize::try_from(id.0).unwrap_or(usize::MAX),
                    name,
                    behind: None,
                    path,
                    glyph: place::tab_glyph(explorer, folders.first()?, cx),
                    active: id == front,
                    pinned,
                    separated: false,
                })
            })
            .collect();
        for (view, behind) in views.iter_mut().zip(tab_names::told_apart(&alone)) {
            view.behind = behind.map(SharedString::from);
        }
        // No line beside the tab shown, whose fill ends there, nor after the last.
        let actives: Vec<bool> = views.iter().map(|view| view.active).collect();
        for (view, pair) in views.iter_mut().zip(actives.windows(2)) {
            view.separated = pair.iter().all(|active| !active);
        }
        views
    }

    fn close_button(view: &TabView, p: &FilesPalette) -> impl IntoElement + use<> {
        let id = view.id;
        Button::new(("fg-tab-close", view.key))
            .ghost()
            .flex_none()
            .w(CLOSE_WIDTH)
            .h(CLOSE_HEIGHT)
            .icon(icon(IconName::X).size(CLOSE_GLYPH).text_color(p.text_secondary))
            .accessibility_label(t!("Close tab"))
            .tooltip(t!("Close tab"))
            .on_click(move |_, window, cx| {
                // Not the tab's own click under it, which would show the tab first.
                cx.stop_propagation();
                close(Some(id), window, cx);
            })
    }

    /// The folder tab `id` is on, for files dropped on it: with two panes, the one the keyboard is in, or was. `None`
    /// where the tab shows no folder of its own that can be written to.
    fn folder_of(id: TabId, cx: &App) -> Option<(SharedString, Location)> {
        let explorer = explorer::explorer(cx).read(cx);
        let tab = explorer.tab(explorer.set_of(id).map_or(id, |set| set.active));
        let takes = |tab: &&Tab| tab.archive().is_none_or(InArchive::changeable);
        let tab = tab.filter(|tab| tab.find.is_none() && takes(tab) && !tab.is_closed())?;
        Some((place::name(explorer, &tab.location), tab.location.clone()))
    }

    /// Files are dragged somewhere. Over a tab they may go into its folder, and it comes to the front after a while,
    /// also where they can't: what is in it may take them.
    fn over_tab(&mut self, id: TabId, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        let at = event.event.position;
        // The ones scrolled out of sight hear of it too.
        if !event.bounds.contains(&at) || !self.scroll.bounds().contains(&at) {
            self.held.leave(&id, cx);
            return;
        }
        let takes = Self::folder_of(id, cx).is_some_and(|(name, folder)| drops::answer(&folder, &name, event, cx));
        let model = explorer::explorer(cx);
        let front = is_front(model.read(cx), id);
        let opens = (!front).then_some(move |_: &mut Self, cx: &mut Context<Self>| {
            model.update(cx, |explorer, cx| explorer.activate_tab(id, cx));
        });
        self.held.enter(id, takes, OPENS_TAB, opens, cx);
    }

    /// A tab is dragged somewhere: over the bar it finds its gap, if that isn't where it is.
    fn over_bar(&mut self, event: &DragMoveEvent<DraggedTab>, cx: &mut Context<Self>) {
        let at = event.event.position;
        let dragged = event.drag(cx).id;
        self.dragged = Some(dragged);
        let explorer = explorer::explorer(cx).read(cx);
        let tabs = in_bar(explorer).map(|(tabs, _)| tabs).unwrap_or_default();
        let here = tabs.iter().position(|&tab| tab == dragged);
        let gap = event.bounds.contains(&at).then(|| {
            let bounds: Vec<Bounds<Pixels>> = (0..tabs.len())
                .filter_map(|tab| self.scroll.bounds_for_item(tab))
                .collect();
            // Beside the list, on the "+", is its end, also while some of the tabs are scrolled out of it.
            let list = self.scroll.bounds();
            let is_past = match self.stood {
                Stands::Above if glint_kit::i18n::is_rtl() => at.x < list.left(),
                Stands::Above => at.x > list.right(),
                Stands::Aside | Stands::Narrow => at.y > list.bottom(),
            };
            if is_past {
                return tabs.len();
            }
            // Those are where the tabs lie unscrolled.
            gap_at(
                at - self.scroll.offset(),
                &bounds,
                self.stood,
                glint_kit::i18n::is_rtl(),
            )
        });
        let pinned = tabs.iter().filter(|&&tab| explorer.is_pinned(tab)).count();
        let gap = gap.map(|gap| gap_for(gap, explorer.is_pinned(dragged), pinned));
        let gap = gap.filter(|&gap| here.is_some_and(|here| gap != here && gap != here + 1));
        if self.gap != gap {
            self.gap = gap;
            cx.notify();
        }
    }

    /// A tab is let go on the bar: it goes into the gap shown, if there is one, and comes to the front, as in Files.
    fn put(&mut self, dragged: &DraggedTab, cx: &mut Context<Self>) {
        let (id, gap) = (dragged.id, self.gap.take());
        explorer::explorer(cx).update(cx, |explorer, cx| {
            if let Some(gap) = gap {
                explorer.place_tab(id, list_pane(explorer), gap, cx);
            }
            if !is_front(explorer, id) {
                explorer.activate_tab(id, cx);
            }
        });
        cx.notify();
    }

    /// The button was let go outside the bar while a tab was dragged. Outside the window the tab gets one of its own there.
    fn let_go(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let inside = Bounds::new(point(px(0.), px(0.)), window.viewport_size()).contains(&at);
        if let Some(id) = self.dragged.take().filter(|_| !inside) {
            new_window(id, Some(at), window, cx);
        }
    }

    fn show_menu(
        &mut self,
        rows: Vec<Node>,
        name: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu = Some(OpenMenu::open(
            rows,
            name,
            at,
            Opens::Down,
            window,
            cx,
            |this, event, window, cx| {
                this.menu = None;
                cx.notify();
                let MenuViewEvent::Chose(run) = event else { return };
                if let Some(pick) = run.picked::<tab_menu::Pick>() {
                    pick.run(window, cx);
                } else if let Some(ask) = run.picked::<profiles::Ask>() {
                    profiles::ask(ask, window, cx);
                }
            },
        ));
        cx.notify();
    }

    /// Files' button for tab actions, before the tabs.
    fn actions_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let button = Button::new("fg-tab-actions")
            .ghost()
            .w(PLUS)
            .h(PLUS)
            .icon(icon(IconName::PanelsTopLeft).size(PICTURE))
            .accessibility_label(t!("Tab actions"))
            .tooltip(t!("Tab actions"));
        Self::with_rows(button, t!("Tab actions"), &self.actions, tab_menu::of_window, cx)
    }

    /// The name of this window's profile, `name`, with the menu of all of them.
    fn profile_button(&self, name: SharedString, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let says = t!("Profile: {name}", name = name);
        let button = Button::new("fg-profile")
            .ghost()
            .h(PLUS)
            .max_w(NAME_MOST)
            .px(px(8.))
            .icon(icon(IconName::User).size(PICTURE))
            .label(name)
            .accessibility_label(says.clone())
            .tooltip(says);
        Self::with_rows(button, t!("Profiles"), &self.profile, profiles::rows, cx)
    }

    /// `button`, called `name`, with a menu of `rows` under it, where it is drawn at `place`.
    fn with_rows(
        button: Button,
        name: SharedString,
        place: &Rc<Cell<Bounds<Pixels>>>,
        rows: fn(&App) -> Vec<Node>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let place = place.clone();
        let drawn = place.clone();
        let probe = canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| {})
            .absolute()
            .inset_0();
        let called = name.clone();
        let show = cx.listener(move |this, _, window, cx| {
            let under = place.get();
            let start = if glint_kit::i18n::is_rtl() {
                under.right()
            } else {
                under.left()
            };
            let rows = rows(cx);
            this.show_menu(rows, called.clone(), point(start, under.bottom()), window, cx);
        });
        let button = crate::hop::button(button, name, true, show).child(probe);
        // The title bar drags the window; the button is its own.
        div().occlude().flex_none().mr(px(4.)).child(button)
    }

    /// The line where a dragged tab would go, at the start of a tab or at its end.
    fn gap_line(&self, at_start: bool, p: &FilesPalette) -> impl IntoElement + use<> {
        let line = div().absolute().rounded(GAP_LINE / 2.).bg(p.accent);
        if self.stood != Stands::Above {
            let line = line.left_0().right_0().h(GAP_LINE);
            return if at_start { line.top_0() } else { line.bottom_0() };
        }
        let line = line.top_0().bottom_0().w(GAP_LINE);
        if at_start == glint_kit::i18n::is_rtl() {
            line.right_0()
        } else {
            line.left_0()
        }
    }

    pub(crate) fn show(id: TabId, cx: &mut App) {
        explorer::explorer(cx).update(cx, |explorer, cx| {
            // The tab shown keeps the keyboard in the pane it is in.
            if !is_front(explorer, id) {
                explorer.activate_tab(id, cx);
            }
        });
    }

    /// The tab as a target of hop mode.
    fn hop_mark(view: &TabView) -> Mark {
        let id = view.id;
        Mark::new(Kind::Tab, 0, view.name.clone(), move |_, cx| Self::show(id, cx))
    }

    /// `tab` with the size, the fill and the parts of `view`, as the tabs stand.
    fn drawn(&self, tab: Stateful<Div>, view: &TabView, p: &FilesPalette, cx: &App) -> Stateful<Div> {
        let shows = view.shows(self.stood);
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let line = p.divider;
        tab.h(TAB_HEIGHT)
            .map(|tab| match (self.stood, shows) {
                (Stands::Above, Pinned::No) => tab.flex_initial().w(TAB_MOST).min_w(TAB_LEAST).rounded_t(TAB_RADIUS),
                (Stands::Above, Pinned::Icon) => tab.flex_none().w(PINNED).justify_center().rounded_t(TAB_RADIUS),
                (Stands::Above, Pinned::IconAndName) => tab.flex_none().max_w(PINNED_NAMED_MOST).rounded_t(TAB_RADIUS),
                (_, Pinned::Icon) => tab.flex_none().w_full().justify_center().rounded(ROW_RADIUS),
                _ => tab.flex_none().w_full().rounded(ROW_RADIUS),
            })
            .map(|tab| {
                if shows != Pinned::No {
                    tab.px(px(8.))
                } else if glint_kit::i18n::is_rtl() {
                    tab.pr(px(8.)).pl(px(4.))
                } else {
                    tab.pl(px(8.)).pr(px(4.))
                }
            })
            .text_size(TEXT)
            .text_color(p.text)
            .map(|tab| {
                if view.active {
                    let fill = if self.stood == Stands::Above {
                        p.address_bar
                    } else {
                        p.control
                    };
                    tab.bg(fill).font_weight(FontWeight::SEMIBOLD)
                } else {
                    tab.hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(held))
                }
            })
            .child(div().flex_none().child(place::picture(view.glyph, PICTURE, cx)))
            .when(shows == Pinned::No, |tab| {
                tab.child(div().flex_1().min_w_0().mx(PICTURE_GAP).truncate().child(view.words(p)))
                    .child(Self::close_button(view, p))
            })
            .when(shows == Pinned::IconAndName, |tab| {
                let name = div().min_w_0().truncate().child(view.words(p));
                if self.stood == Stands::Above {
                    return tab.gap(px(6.)).child(name);
                }
                // There is room to say why it can't be closed.
                tab.gap(PICTURE_GAP).child(name.flex_1()).child(
                    icon(IconName::Pin)
                        .flex_none()
                        .size(CLOSE_GLYPH)
                        .text_color(p.text_secondary),
                )
            })
            .when(view.separated && self.stood == Stands::Above, |tab| {
                let separator = div()
                    .absolute()
                    .top((TAB_HEIGHT - SEPARATOR_HEIGHT) / 2.)
                    .h(SEPARATOR_HEIGHT)
                    .w(px(1.))
                    .bg(line);
                tab.child(if glint_kit::i18n::is_rtl() {
                    separator.left_0()
                } else {
                    separator.right_0()
                })
            })
    }

    fn tab(&self, view: &TabView, (at, count): (usize, usize), p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let id = view.id;
        let path = view.path.clone();
        let ring = p.accent;
        let dragged = DraggedTab {
            id,
            name: view.name.clone(),
            glyph: view.glyph,
        };
        row_start()
            .id(("fg-tab", view.key))
            .role(Role::Tab)
            .aria_label(view.said())
            .aria_selected(view.active)
            .when(view.pinned != Pinned::No, |tab| tab.aria_description(t!("Pinned")))
            // Enter and Space press it as a click does.
            .tab_index(0)
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .tooltip(move |window, cx| tooltip(path.clone(), window, cx))
            .relative()
            .map(|tab| self.drawn(tab, view, p, cx))
            .test_support()
            .map(|tab| hop::mark(tab, || Self::hop_mark(view)))
            .when(self.held.lights(&id), |tab| drops::lit(tab, p.accent))
            .when(self.gap == Some(at), |tab| tab.child(self.gap_line(true, p)))
            .when(self.gap == Some(count) && at + 1 == count, |tab| {
                tab.child(self.gap_line(false, p))
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_drag_move(cx.listener(move |this, event, _, cx| this.over_tab(id, event, cx)))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, _, cx| {
                this.held.let_go();
                cx.notify();
                if let Some((_, folder)) = Self::folder_of(id, cx) {
                    drops::take(&folder, files, cx);
                }
            }))
            // The keyboard stays in the files; only the Tab key brings it here.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                Self::show(id, cx);
                let before = this.clicked.replace(id);
                if event.click_count() == 2 && before == Some(id) {
                    kept_tabs::ask_name(Some(id), window, cx);
                }
            }))
            .on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                kept_tabs::close_unless_pinned(Some(id), window, cx);
            })
            .map(|tab| Self::with_menu(tab, id, at, view.name.clone(), cx))
            .into_any_element()
    }

    /// The tab `id`, number `at` in the bar, with its menu: a right click opens it, and the menu key.
    fn with_menu<E: InteractiveElement>(tab: E, id: TabId, at: usize, name: SharedString, cx: &Context<Self>) -> E {
        let (menu_name, key_name) = (name.clone(), name);
        tab.on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                let rows = tab_menu::of_tab(id, this.stood != Stands::Above, cx);
                this.show_menu(rows, menu_name.clone(), event.position, window, cx);
            }),
        )
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
            if asks_for_menu(event) {
                cx.stop_propagation();
                let under = this.scroll.bounds_for_item(at).unwrap_or_default();
                let start = if glint_kit::i18n::is_rtl() {
                    under.right()
                } else {
                    under.left()
                };
                let place = point(start, under.bottom()) + this.scroll.offset();
                let rows = tab_menu::of_tab(id, this.stood != Stands::Above, cx);
                this.show_menu(rows, key_name.clone(), place, window, cx);
            }
        }))
    }

    fn plus() -> impl IntoElement {
        // The title bar drags the window; the button is its own.
        div().occlude().flex_none().mx(px(4.)).child(
            Button::new("fg-new-tab")
                .ghost()
                .w(PLUS)
                .h(PLUS)
                .icon(icon(IconName::Plus).size(CLOSE_GLYPH))
                .accessibility_label(t!("New tab"))
                .tooltip(t!("New tab"))
                .on_click(|_, _, cx| explorer::explorer(cx).update(cx, open_new)),
        )
    }
}

impl TabBar {
    /// A bar with `lead` in place of the tabs, if there is one.
    pub fn with_lead(lead: Option<AnyView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            lead,
            ..Self::new(window, cx)
        }
    }

    /// The bar with `strip` in it, as wide as the window's buttons leave it.
    fn bar(height: Pixels, strip: impl IntoElement) -> impl IntoElement {
        TitleBar::new()
            .h(height)
            .pl(px(8.))
            .bg(transparent_black())
            .border_b_0()
            // The kit's title bar grows with what its contents ask for, and would push the window's buttons out. This
            // holder asks for nothing: the strip lies in it.
            .child(div().flex_1().h_full().relative().child(strip))
    }
}

impl Render for TabBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(lead) = self.lead.clone() {
            let strip = row_start().absolute().inset_0().px(px(4.)).child(lead);
            return Self::bar(HEIGHT, strip).into_any_element();
        }
        self.stood = self.stands(window, cx);
        let menu = self.menu.as_ref().map(OpenMenu::layer);
        let profile = profiles::mine(cx).map(|name| self.profile_button(name, cx));
        if self.stood != Stands::Above {
            let strip = row_start()
                .absolute()
                .inset_0()
                .items_center()
                .children(profile)
                .children(menu);
            return Self::bar(HEIGHT_WITHOUT, strip).into_any_element();
        }
        let tabs = self.tabs(window, cx);
        Self::bar(
            HEIGHT,
            row_start()
                .absolute()
                .inset_0()
                .pt(ABOVE)
                .pr(DRAG_ROOM)
                .id("fg-tab-strip")
                .map(|strip| Self::takes_tabs(strip, cx))
                .children(profile)
                .children(choices(cx).tab_actions.then(|| self.actions_button(cx)))
                .children(menu)
                .child(
                    row_start()
                        .id("fg-tabs")
                        .role(Role::TabList)
                        .aria_label(t!("Tabs"))
                        .test_support()
                        // The title bar drags the window; what is on the tabs is theirs.
                        .occlude()
                        .flex_initial()
                        .min_w_0()
                        .overflow_x_scroll()
                        .track_scroll(&self.scroll)
                        // The tabs take the mouse from the strip under them.
                        .on_drop(cx.listener(|this, tab: &DraggedTab, _, cx| this.put(tab, cx)))
                        .children(tabs),
                )
                .child(Self::plus()),
        )
        .into_any_element()
    }
}

impl TabBar {
    /// How the tabs stand now.
    fn stands(&self, window: &Window, cx: &App) -> Stands {
        match tab_column::width_in(window, cx).filter(|_| self.lead.is_none()) {
            None => Stands::Above,
            Some(width) if tab_column::is_narrow(width) => Stands::Narrow,
            Some(_) => Stands::Aside,
        }
    }

    /// How high the title bar is.
    #[must_use]
    pub fn height(&self, window: &Window, cx: &App) -> Pixels {
        if self.stands(window, cx) == Stands::Above {
            HEIGHT
        } else {
            HEIGHT_WITHOUT
        }
    }

    /// `strip` takes the tabs that are dragged over it, and one let go outside the window gets another.
    fn takes_tabs(strip: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        strip
            .on_drag_move(cx.listener(|this, event, _, cx| this.over_bar(event, cx)))
            .on_drop(cx.listener(|this, tab: &DraggedTab, _, cx| this.put(tab, cx)))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.let_go(event.position, window, cx);
                }),
            )
    }

    /// Each tab, as they stand. The one shown is scrolled to when it is another than before.
    fn tabs(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !cx.has_active_drag() {
            self.held.let_go();
            self.gap = None;
            self.dragged = None;
        }
        let p = palette(cx);
        let views = Self::views(cx);
        let active = views.iter().position(|view| view.active);
        let shown = active.and_then(|at| views.get(at)).map(|view| (view.id, self.stood));
        if shown != self.shown {
            let turned = self.shown.is_some_and(|(_, stood)| stood != self.stood);
            self.shown = shown;
            if turned {
                // The list learns only in this frame which way it scrolls now, after it was asked to: once more in the next.
                cx.defer_in(window, |this, _, cx| {
                    this.shown = None;
                    cx.notify();
                });
            }
            if let Some(at) = active {
                self.scroll.scroll_to_item(at);
            }
        }
        views
            .iter()
            .enumerate()
            .map(|(at, view)| self.tab(view, (at, views.len()), &p, cx))
            .collect()
    }

    /// The tabs below each other, for the side of the window, with what is beside them in the title bar otherwise.
    pub(crate) fn column(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.stood = self.stands(window, cx);
        let narrow = self.stood == Stands::Narrow;
        let tabs = self.tabs(window, cx);
        let new = Button::new("fg-new-tab")
            .ghost()
            .flex_none()
            .w_full()
            .h(TAB_HEIGHT)
            .map(|button| {
                let plus = icon(IconName::Plus).size(CLOSE_GLYPH);
                if narrow {
                    return button.icon(plus);
                }
                // Below the tabs' own pictures and names: a button's label would be in its middle.
                button.child(row_start().w_full().gap(px(8.)).child(plus).child(t!("New tab")))
            })
            .accessibility_label(t!("New tab"))
            .tooltip(t!("New tab"))
            .on_click(|_, _, cx| explorer::explorer(cx).update(cx, open_new));
        let actions = choices(cx).tab_actions.then(|| {
            div()
                .flex_none()
                .when(narrow, |line| line.flex().justify_center())
                .child(self.actions_button(cx))
        });
        col()
            .id("fg-tab-strip")
            .size_full()
            .gap(px(2.))
            .map(|strip| Self::takes_tabs(strip, cx))
            .children(actions)
            .child(
                col()
                    .id("fg-tabs")
                    .role(Role::TabList)
                    .aria_label(t!("Tabs"))
                    .aria_orientation(Orientation::Vertical)
                    .test_support()
                    .flex_initial()
                    .min_h_0()
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    // The tabs take the mouse from the strip under them.
                    .on_drop(cx.listener(|this, tab: &DraggedTab, _, cx| this.put(tab, cx)))
                    .children(tabs),
            )
            .child(new)
            .into_any_element()
    }
}
