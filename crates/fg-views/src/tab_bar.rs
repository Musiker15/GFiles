//! Files' tab bar: the window's tabs side by side in the title bar, each with its place's picture, its name and a
//! button that closes it, and "+" after the last. Measures are Files v4.4's (`UserControls/TabBar/TabBar.xaml`) and
//! `WinUI`'s where Files sets none (`controls/dev/TabView/TabView_themeresources.xaml`).

use crate::pairs::Pairs;
use crate::{closing, place};
use fg_theme::{FilesPalette, palette};
use glint_explorer::explorer::{self, Explorer, TabId};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::{Location, Place};

/// The air above the tabs (`TabBar.xaml:75-78`).
const ABOVE: Pixels = px(10.);
/// `TabViewItemMinHeight`.
const TAB_HEIGHT: Pixels = px(32.);
/// `TabViewItemMinWidth`: narrower than this the bar scrolls.
const TAB_LEAST: Pixels = px(100.);
/// `TabViewItemMaxWidth`: as wide as a tab gets, and is while there is room.
const TAB_MOST: Pixels = px(240.);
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
/// What stays free after the "+" to drag the window by (`TabBar.xaml.cs:433-439`).
const DRAG_ROOM: Pixels = px(40.);
/// What the window's own buttons take at the end of the bar (Files' fallback, `TabBar.xaml.cs:433-439`).
pub const CAPTION_ROOM: Pixels = px(138.);

/// The tab bar of a window: the tabs of the explorer's first pane.
pub struct TabBar {
    scroll: ScrollHandle,
    /// The tab that was on screen at the last frame: another one is scrolled to.
    shown: Option<TabId>,
    _subscriptions: [Subscription; 2],
}

/// What one tab shows.
struct TabView {
    id: TabId,
    /// Its place in element ids.
    key: usize,
    name: SharedString,
    glyph: place::Glyph,
    active: bool,
    /// Whether a line stands between it and the next one.
    separated: bool,
}

/// Opens a tab on the home page, as Files' "+" does.
pub fn open_new(explorer: &mut Explorer, cx: &mut Context<Explorer>) {
    explorer.new_tab(Some(Location::Place(Place::ThisPc)), cx);
}

/// Closes the tab `id`, or the one shown, with its second pane. The last one takes its window with it, as in Files, asked first if
/// something still runs ([`closing`]).
pub fn close(id: Option<TabId>, window: &mut Window, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    // The bar has the first pane's tabs; the others are second panes.
    let first = explorer
        .read(cx)
        .panes()
        .first()
        .map(|pane| (pane.tabs.len(), pane.active));
    let Some((tabs, active)) = first else { return };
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
            _subscriptions: [
                cx.observe(&explorer, |_, _, cx| cx.notify()),
                cx.observe_global::<Pairs>(|_, cx| cx.notify()),
            ],
        }
    }

    fn views(cx: &App) -> Vec<TabView> {
        let explorer = explorer::explorer(cx).read(cx);
        let Some(pane) = explorer.panes().first() else {
            return Vec::new();
        };
        let mut views: Vec<TabView> = pane
            .tabs
            .iter()
            .filter_map(|&id| {
                let tab = explorer.tab(id)?;
                Some(TabView {
                    id,
                    key: usize::try_from(id.0).unwrap_or(usize::MAX),
                    name: match Pairs::of(cx, id).and_then(|pair| explorer.tab(pair.second)) {
                        // Files names both (`NavigationHelpers.cs:170`).
                        Some(second) => {
                            let (one, other) = (&tab.location, &second.location);
                            format!("{} | {}", place::name(explorer, one), place::name(explorer, other)).into()
                        }
                        None => place::name(explorer, &tab.location),
                    },
                    glyph: place::glyph(explorer, &tab.location),
                    active: id == pane.active,
                    separated: false,
                })
            })
            .collect();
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

    fn tab(view: &TabView, p: &FilesPalette, cx: &App) -> AnyElement {
        let id = view.id;
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let name = view.name.clone();
        let line = p.divider;
        let ring = p.accent;
        row_start()
            .id(("fg-tab", view.key))
            .role(Role::Tab)
            .aria_label(view.name.clone())
            .aria_selected(view.active)
            // Enter and Space press it as a click does.
            .tab_index(0)
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .tooltip(move |window, cx| tooltip(name.clone(), window, cx))
            .test_support()
            .relative()
            .flex_initial()
            .w(TAB_MOST)
            .min_w(TAB_LEAST)
            .h(TAB_HEIGHT)
            .map(|tab| {
                if glint_kit::i18n::is_rtl() {
                    tab.pr(px(8.)).pl(px(4.))
                } else {
                    tab.pl(px(8.)).pr(px(4.))
                }
            })
            .rounded_t(TAB_RADIUS)
            .text_size(TEXT)
            .text_color(p.text)
            .map(|tab| {
                if view.active {
                    tab.bg(p.mica_layer).font_weight(FontWeight::SEMIBOLD)
                } else {
                    tab.hover(move |style| style.bg(hover))
                        .active(move |style| style.bg(held))
                }
            })
            .child(div().flex_none().child(place::picture(view.glyph, PICTURE, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .mx(PICTURE_GAP)
                    .truncate()
                    .child(view.name.clone()),
            )
            .child(Self::close_button(view, p))
            .when(view.separated, |tab| {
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
            .on_click(move |_, _, cx| {
                explorer::explorer(cx).update(cx, |explorer, cx| {
                    // The tab shown keeps the keyboard in the pane it is in.
                    if explorer.pane_tab_id(0) != id {
                        explorer.activate_tab(id, cx);
                    }
                });
            })
            .on_mouse_up(MouseButton::Middle, move |_, window, cx| close(Some(id), window, cx))
            .into_any_element()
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

impl Render for TabBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let views = Self::views(cx);
        let active = views.iter().position(|view| view.active);
        let shown = active.and_then(|at| views.get(at)).map(|view| view.id);
        if shown != self.shown {
            self.shown = shown;
            if let Some(at) = active {
                self.scroll.scroll_to_item(at);
            }
        }
        let tabs: Vec<AnyElement> = views.iter().map(|view| Self::tab(view, &p, cx)).collect();
        TitleBar::new()
            .h(ABOVE + TAB_HEIGHT)
            .pl(px(8.))
            .bg(transparent_black())
            .border_b_0()
            .child(
                // The kit's title bar grows with what its contents ask for, and would push the window's buttons out.
                // This holder asks for nothing: the strip lies in it, as wide as the bar leaves it.
                div().flex_1().h_full().relative().child(
                    row_start()
                        .absolute()
                        .inset_0()
                        .pt(ABOVE)
                        .pr(DRAG_ROOM)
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
                                .children(tabs),
                        )
                        .child(Self::plus()),
                ),
            )
    }
}
