//! The search for a tab: all tabs of the window, the ones used last first. Typing narrows them by name and path, and
//! Enter goes to the one marked.

use crate::place;
use crate::tab_bar::{TabBar, TabView};
use glint_explorer::explorer::TabId;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::rank::fuzzy_score;
use glint_views::dialogs;

actions!(
    fg_tab_search,
    [
        /// The next tab of the list.
        NextTab,
        /// The one before.
        PreviousTab,
        /// To the tab that is marked.
        GoToTab,
    ]
);

/// How many tabs are seen before the list scrolls.
const MOST_SEEN: f32 = 10.;
const ROW: Pixels = px(36.);

/// The tabs in the order they were used, the last first.
#[derive(Default)]
struct Used(Vec<TabId>);

impl Global for Used {}

/// The tab `front` is the one shown.
pub(crate) fn used(front: TabId, cx: &mut App) {
    let used = &mut cx.default_global::<Used>().0;
    if used.first() != Some(&front) {
        used.retain(|id| *id != front);
        used.insert(0, front);
    }
}

/// Keys that work in the search alone.
struct Bound;

impl Global for Bound {}

fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let keys = ["TabSearch", "TabSearch > Input"].into_iter().flat_map(|context| {
        [
            KeyBinding::new("down", NextTab, Some(context)),
            KeyBinding::new("up", PreviousTab, Some(context)),
            KeyBinding::new("enter", GoToTab, Some(context)),
        ]
    });
    cx.bind_keys(keys);
}

struct TabSearch {
    tabs: Vec<TabView>,
    text: Entity<InputState>,
    /// The tab that Enter goes to, among those found.
    at: usize,
    scroll: ScrollHandle,
    _typed: Subscription,
}

/// Opens the search.
pub fn open(window: &mut Window, cx: &mut App) {
    bind_keys(cx);
    let mut tabs = TabBar::views(cx);
    let order = cx.default_global::<Used>().0.clone();
    // The tab shown is the one nobody looks for, so it comes last.
    tabs.sort_by_key(|tab| {
        (
            tab.active,
            order.iter().position(|id| *id == tab.id).unwrap_or(usize::MAX),
        )
    });
    let view = cx.new(|cx| {
        let text = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Name or path")));
        let typed = cx.subscribe(&text, |this: &mut TabSearch, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.at = 0;
                this.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        TabSearch {
            tabs,
            text,
            at: 0,
            scroll: ScrollHandle::new(),
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("Search tabs"), px(480.), view.clone());
    let text = view.read(cx).text.clone();
    text.update(cx, |text, cx| text.focus(window, cx));
}

/// The places in `tabs` of those that `typed` finds: by the name first, then by the path. All of them for no words.
fn found(tabs: &[TabView], typed: &str) -> Vec<usize> {
    let typed = typed.trim();
    if typed.is_empty() {
        return (0..tabs.len()).collect();
    }
    let mut scored: Vec<(f64, usize)> = tabs
        .iter()
        .enumerate()
        .filter_map(|(at, tab)| {
            let by_name = fuzzy_score(typed, &tab.name, false).map(|score| score + 2.);
            // Letters far apart in a long path say nothing.
            let by_path = || fuzzy_score(typed, &tab.path, true).map(|score| score - 1.);
            Some((by_name.or_else(by_path)?, at))
        })
        .collect();
    // As good ones stay in the order they were used.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, at)| at).collect()
}

impl TabSearch {
    fn found(&self, cx: &App) -> Vec<usize> {
        found(&self.tabs, &self.text.read(cx).value())
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.found(cx).len().cast_signed();
        if count > 0 {
            self.at = (self.at.cast_signed() + by).rem_euclid(count).cast_unsigned();
            self.scroll.scroll_to_item(self.at);
            cx.notify();
        }
    }

    fn go(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.found(cx).get(at).map(|&tab| self.tabs[tab].id) else {
            return;
        };
        window.close_dialog(cx);
        TabBar::show(id, cx);
    }

    fn row(&self, at: usize, tab: &TabView, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let marked = at == self.at;
        row()
            .id(("fg-tab-found", at))
            .role(Role::ListBoxOption)
            .aria_label(tab.name.clone())
            .aria_description(tab.path.clone())
            .aria_selected(marked)
            .test_support()
            .items_center()
            .flex_none()
            .h(ROW)
            .px(px(10.))
            .gap(px(10.))
            .rounded(theme::size::RADIUS)
            .cursor_pointer()
            .when(marked, |row| row.bg(t.accent))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if this.at != at {
                    this.at = at;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.go(at, window, cx)))
            .child(div().flex_none().child(place::picture(tab.glyph, px(16.), cx)))
            .child(
                div()
                    .flex_none()
                    .max_w(relative(0.5))
                    .truncate()
                    .child(isolate(tab.name.clone())),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(isolate(tab.path.clone())),
            )
            .into_any_element()
    }
}

impl Render for TabSearch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let found = self.found(cx);
        let rows: Vec<AnyElement> = found
            .iter()
            .enumerate()
            .map(|(at, &tab)| self.row(at, &self.tabs[tab], &t, cx))
            .collect();
        let none = rows.is_empty();
        col()
            .id("fg-tab-search")
            .key_context("TabSearch")
            .role(Role::Group)
            .aria_label(t!("Search tabs"))
            .test_support()
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousTab, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &GoToTab, window, cx| this.go(this.at, window, cx)))
            .gap(px(8.))
            .text_size(theme::size::SM)
            .text_start()
            .child(Input::new(&self.text).aria_label(t!("Name or path")))
            .child(
                col()
                    .id("fg-tabs-found")
                    .role(Role::ListBox)
                    .aria_label(t!("Tabs"))
                    .max_h(ROW * MOST_SEEN)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            )
            .when(none, |view| {
                view.child(
                    div()
                        .id("fg-no-tab-found")
                        .role(Role::Status)
                        .aria_label(t!("No tab matches"))
                        .test_support()
                        .p(px(10.))
                        .text_color(t.muted_foreground)
                        .child(t!("No tab matches")),
                )
            })
    }
}
