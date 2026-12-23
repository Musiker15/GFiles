//! The settings' pages in a list at the side, as in Files (`Views/Settings/SettingsPage.xaml`): signs alone where the tab
//! is narrow.

use super::{SettingsPage, SettingsTab};
use fg_theme::FilesPalette;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;

/// The list's width, and with signs alone.
const SIDE: Pixels = px(240.);
const SIDE_NARROW: Pixels = px(56.);
/// An item's height, and that of the bar that marks the page shown.
const ITEM: Pixels = px(36.);
const PILL: Pixels = px(16.);

impl SettingsTab {
    /// The box that searches all settings.
    pub(super) fn search_box(&self) -> impl IntoElement + use<> {
        Input::new(&self.search)
            .cleanable(true)
            .prefix(icon(IconName::Search).size_4())
            .aria_label(t!("Search settings"))
    }

    fn item(&self, page: SettingsPage, narrow: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let shown = self.page == page;
        let (hover, ring) = (p.subtle_secondary, p.accent);
        let name = page.name();
        let tip = name.clone();
        row_start()
            .id(SharedString::from(format!("fg-settings-page-{}", page.key())))
            .role(Role::Tab)
            .aria_label(name.clone())
            .aria_selected(shown)
            .test_support()
            // One stop for Tab, which goes along with the page shown.
            .when(shown, |item| item.track_focus(&self.list))
            .relative()
            .h(ITEM)
            .flex_none()
            .gap(px(12.))
            .px(px(12.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .text_size(size::SM)
            .text_color(p.text)
            .when(shown, |item| item.bg(p.control))
            .hover(move |style| style.bg(hover))
            .focus_visible(move |style| style.border_color(ring))
            .child(icon(page.sign()).size(px(16.)).flex_none())
            .when(!narrow, |item| {
                item.child(div().flex_1().min_w_0().text_start().truncate().child(name))
            })
            .when(narrow, |item| {
                item.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            })
            .when(shown, |item| {
                let pill = div()
                    .absolute()
                    .top((ITEM - PILL) / 2.)
                    .h(PILL)
                    .w(px(3.))
                    .rounded_full()
                    .bg(p.accent);
                item.child(if glint_kit::i18n::is_rtl() {
                    pill.right_0()
                } else {
                    pill.left_0()
                })
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.show(page, None, window, cx);
                window.focus(&this.list, cx);
            }))
            .into_any_element()
    }

    /// The list of pages, whose arrow keys go from one to the next.
    pub(super) fn side(&self, narrow: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let items = SettingsPage::ALL.map(|page| self.item(page, narrow, p, cx));
        let pages = col()
            .id("fg-settings-pages")
            .role(Role::TabList)
            .aria_label(t!("Pages"))
            .test_support()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(4.))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let at = SettingsPage::ALL.iter().position(|page| *page == this.page);
                let at = at.unwrap_or_default();
                let to = match event.keystroke.key.as_str() {
                    _ if event.keystroke.modifiers.modified() => return,
                    "up" => at.saturating_sub(1),
                    "down" => at + 1,
                    "home" => 0,
                    "end" => SettingsPage::ALL.len() - 1,
                    _ => return,
                };
                cx.stop_propagation();
                if let Some(page) = SettingsPage::ALL.get(to) {
                    this.show(*page, None, window, cx);
                }
            }))
            .children(items);
        col()
            .w(if narrow { SIDE_NARROW } else { SIDE })
            .flex_none()
            .h_full()
            .p(px(8.))
            .gap(px(8.))
            .when(!narrow, |side| {
                side.child(
                    div()
                        .px(px(12.))
                        .pt(px(8.))
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_start()
                        .child(t!("Settings")),
                )
                .child(div().flex_none().child(self.search_box()))
            })
            .child(pages)
            .into_any_element()
    }
}
