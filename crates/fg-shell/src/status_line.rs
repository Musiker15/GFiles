//! Files' status line, at the foot of the page: how many items the folder has, how many are selected, and how big
//! those are. Measures are Files v4.4's (`UserControls/StatusBar.xaml:29-92`).

use fg_theme::palette;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::{format_size, plural};

const HEIGHT: Pixels = px(32.);
const ENDS: Pixels = px(8.);
const GAP: Pixels = px(8.);
const TEXT: Pixels = px(14.);
/// The line between two of its parts.
const DIVIDER_HEIGHT: Pixels = px(18.);

/// What it says: the items, and with some selected, how many and, of files alone, their size.
fn parts(pane: usize, cx: &App) -> Vec<SharedString> {
    let Some(tab) = explorer::explorer(cx).read(cx).pane_tab(pane) else {
        return Vec::new();
    };
    // Before the folder is read, and while a search has found nothing yet, there is no count to give.
    let items = tab.is_counted().then(|| plural(tab.rows.len(), "item").into());
    let mut parts: Vec<SharedString> = items.into_iter().collect();
    let selected = tab.selection.len();
    if selected > 0 {
        parts.push(t!("{items} selected", items = plural(selected, "item")));
        // Folders have no size of their own to add up.
        let mut bytes = Some(0u64);
        // `chosen`, not a look at every row: this runs on each frame, and a folder can have 100,000 of them.
        for entry in tab.rows.chosen(&tab.selection) {
            bytes = bytes
                .filter(|_| !entry.dir)
                .map(|bytes| bytes.saturating_add(entry.size));
        }
        parts.extend(bytes.map(|bytes| SharedString::from(format_size(bytes))));
    }
    parts
}

/// The status line of pane `pane`.
pub(crate) fn status_line(pane: usize, cx: &App) -> impl IntoElement {
    let p = palette(cx);
    let parts = parts(pane, cx);
    let said: Vec<&str> = parts.iter().map(SharedString::as_ref).collect();
    let label = said.join(", ");
    let mut line = row_start()
        .id(("fg-status", pane))
        .role(Role::Status)
        .aria_label(label)
        .test_support()
        .flex_none()
        .h(HEIGHT)
        .px(ENDS)
        .gap(GAP)
        .border_t_1()
        .border_color(p.divider)
        .text_size(TEXT)
        .text_color(p.text_secondary);
    for (at, part) in parts.into_iter().enumerate() {
        if at > 0 {
            line = line.child(div().flex_none().w(px(1.)).h(DIVIDER_HEIGHT).bg(p.divider));
        }
        line = line.child(div().flex_none().child(part));
    }
    line
}
