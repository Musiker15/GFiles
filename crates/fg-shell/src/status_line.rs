//! Files' status line, at the foot of the page: how many items the folder has, how many are selected, and how big
//! those are. Measures are Files v4.4's (`UserControls/StatusBar.xaml:29-92`).

use fg_theme::palette;
use fg_views::choices::choices;
use glint_explorer::explorer::{self, Rows};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::format::{format_size, plural};
use glint_model::i18n;
use std::cell::RefCell;
use std::collections::HashMap;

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
    let items = tab.is_counted().then(|| {
        if choices(cx).files_and_folders && tab.rows.count() > 0 {
            files_and_folders(pane, &tab.rows)
        } else {
            plural(tab.rows.count(), "item").into()
        }
    });
    let mut parts: Vec<SharedString> = items.into_iter().collect();
    // What a switch hides stays selected, but isn't counted. `chosen`, not a look at every row: this runs on each
    // frame, and a folder can have 100,000 of them.
    let selected = tab.rows.chosen(&tab.selection);
    if !selected.is_empty() {
        parts.push(t!("{items} selected", items = plural(selected.len(), "item")));
        // Folders have no size of their own to add up.
        let mut bytes = Some(0u64);
        for entry in selected {
            bytes = bytes
                .filter(|_| !entry.dir)
                .map(|bytes| bytes.saturating_add(entry.size));
        }
        parts.extend(bytes.map(|bytes| SharedString::from(format_size(bytes))));
    }
    parts
}

/// "12 files, 3 folders". A folder can have 100,000 items and this is said on each frame, so what was counted is kept
/// until the pane has other rows.
fn files_and_folders(pane: usize, rows: &Rows) -> SharedString {
    thread_local! {
        static SAID: RefCell<HashMap<usize, (u64, i18n::Language, SharedString)>> = RefCell::default();
    }
    let (id, language) = (rows.id(), i18n::current());
    SAID.with_borrow_mut(|said| {
        if let Some((of, words, text)) = said.get(&pane)
            && (*of, *words) == (id, language)
        {
            return text.clone();
        }
        let folders = rows.all().iter().filter(|entry| entry.dir).count();
        let (files, folders) = (plural(rows.count() - folders, "file"), plural(folders, "folder"));
        let text = t!("{files}, {folders}", files = files, folders = folders);
        said.insert(pane, (id, language, text.clone()));
        text
    })
}

/// The status line of pane `pane`, with `end` at its end.
pub(crate) fn status_line(pane: usize, end: impl IntoElement, cx: &App) -> impl IntoElement {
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
    line.child(div().flex_1().min_w_0()).child(end)
}
