//! The part of the home page for the files used lately.

use super::{GAP, HomePage, LINE, RADIUS, SIGN, SMALL, TEXT};
use fg_theme::FilesPalette;
use glint_explorer::explorer;
use glint_kit::art;
use glint_kit::kit::prelude::*;
use glint_model::file_types::kind_of;
use glint_model::location::Location;

impl HomePage {
    pub(super) fn recent(&self, p: &FilesPalette, cx: &App) -> AnyElement {
        let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
        let lines = self.recent.iter().enumerate().map(|(at, entry)| {
            let opened = entry.clone();
            let folder: SharedString = entry
                .path
                .parent()
                .map(|folder| Location::from_path(folder).text().into_owned())
                .unwrap_or_default()
                .into();
            row_start()
                .id(("fg-home-recent", at))
                .role(Role::Button)
                .aria_label(entry.name.clone())
                .aria_description(folder.clone())
                .tab_index(0)
                .test_support()
                .h(LINE)
                .px(GAP)
                .gap(px(14.))
                .rounded(RADIUS)
                .text_color(p.text)
                .hover(move |style| style.bg(hover))
                .active(move |style| style.bg(held))
                .focus_visible(move |style| style.bg(hover))
                .child(div().flex_none().child(art::kind(kind_of(entry), SIGN, cx)))
                .child(
                    div()
                        .flex_initial()
                        .min_w_0()
                        .text_size(TEXT)
                        .truncate()
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(SMALL)
                        .text_color(p.text_secondary)
                        .truncate()
                        .child(folder),
                )
                .on_click(move |_, _, cx| {
                    explorer::explorer(cx).update(cx, |e, cx| e.open_entry(&opened, cx).detach());
                })
        });
        col().children(lines).into_any_element()
    }
}
