//! The bar over the list that leaves in it only what has the typed words in its name (Files' filter header). It is there
//! in every folder once it is switched on. What it filters by is the tab's own, the same as in the search box.

use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::wallpaper;

const HEIGHT: Pixels = px(40.);

/// What the window does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterBarEvent {
    /// The keyboard goes on to the list.
    ToList,
    /// The bar isn't wanted any more.
    Close,
}

/// The bar.
pub struct FilterBar {
    input: Entity<InputState>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<FilterBarEvent> for FilterBar {}

impl FilterBar {
    /// For the tab in front, whichever that is (`explorer::init` must have run).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter this folder by name")));
        let explorer = explorer::explorer(cx);
        let typed = cx.subscribe(&input, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.typed(cx),
            InputEvent::PressEnter { .. } => cx.emit(FilterBarEvent::ToList),
            _ => {}
        });
        let followed = cx.observe_in(&explorer, window, |this, _, window, cx| this.follow(window, cx));
        Self {
            input,
            _subscriptions: [typed, followed],
        }
    }

    /// Puts the keyboard into it.
    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn typed(&self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        explorer::explorer(cx).update(cx, |e, cx| e.set_filter(&text, None, cx));
    }

    /// Another tab has a filter of its own, and the search box changes this one's.
    fn follow(&self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = explorer::explorer(cx).read(cx).active_tab();
        let filter = tab.map(|tab| tab.filter.clone()).unwrap_or_default();
        self.input.update(cx, |input, cx| {
            if input.value().as_ref() != filter {
                input.set_value(filter, window, cx);
            }
        });
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" if self.input.read(cx).value().is_empty() => cx.emit(FilterBarEvent::Close),
            "escape" => {
                self.input.update(cx, |input, cx| input.set_value("", window, cx));
                self.typed(cx);
            }
            "down" => cx.emit(FilterBarEvent::ToList),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for FilterBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row_start()
            .id("fg-filter-bar")
            .role(Role::Search)
            .aria_label(t!("Filter bar"))
            .test_support()
            .capture_key_down(cx.listener(Self::key))
            .flex_none()
            .w_full()
            .h(HEIGHT)
            .px(px(6.))
            .gap(px(4.))
            .rounded(px(8.))
            .relative()
            .bg(p.toolbar)
            .children(wallpaper::pane(cx))
            .border_1()
            .border_color(p.card_stroke)
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.input)
                        .small()
                        .cleanable(true)
                        .prefix(icon(IconName::ListFilter).size_4())
                        .aria_label(t!("Filter this folder by name")),
                ),
            )
            .child(
                Button::new("fg-filter-close")
                    .ghost()
                    .small()
                    .icon(IconName::X)
                    .accessibility_label(t!("Close the filter bar"))
                    .tooltip(t!("Close"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FilterBarEvent::Close))),
            )
    }
}
