//! The part of the home page for the tags.

use super::{GAP, HomeEvent, HomePage, SMALL};
use crate::sidebar::{find_marked, id_of};
use fg_theme::FilesPalette;
use glint_explorer::state;
use glint_kit::kit::prelude::*;

impl HomePage {
    pub(super) fn tags(p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let labels = state::settings(cx).labels.iter().map(|label| {
            let search = find_marked(label);
            row_start()
                .id(id_of("fg-home-label", &label.name))
                .role(Role::Button)
                .aria_label(label.name.clone())
                .tab_index(0)
                .test_support()
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(held))
                .focus_visible(move |style| style.bg(hover))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(HomeEvent::Search(search.clone()))))
                .h(px(24.))
                .px(px(8.))
                .gap(px(6.))
                .rounded(px(12.))
                .bg(p.control)
                .text_size(SMALL)
                .text_color(p.text)
                .child(div().size(px(8.)).rounded_full().bg(rgb(label.color)))
                .child(label.name.clone())
        });
        row_start().flex_wrap().gap(GAP).children(labels).into_any_element()
    }
}
