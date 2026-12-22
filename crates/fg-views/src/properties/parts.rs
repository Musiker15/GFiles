//! What the pages are drawn with: cards, parts that fold, and lines of a name and a value. Measures are Files v4.4's
//! (`Styles/PropertiesStyles.xaml`, `Views/Properties/GeneralPage.xaml`).

use crate::sidebar::id_of;
use fg_theme::FilesPalette;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use glint_model::format::{format_count, format_size, plural};

/// The air round a page, and between its cards.
pub(super) const AROUND: Pixels = px(12.);
pub(super) const BETWEEN: Pixels = px(4.);
const RADIUS: Pixels = px(4.);
/// A folding part's title.
const TITLE: Pixels = px(48.);
const CHEVRON: Pixels = px(12.);
/// The column of names.
const NAMES: Rems = rems(8.75);

/// A page: its cards, scrolled where there are more than fit.
pub(super) fn page(id: &'static str, name: SharedString, cards: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    col()
        .id(id)
        .role(Role::TabPanel)
        .aria_label(name)
        .test_support()
        .size_full()
        .child(
            col()
                .size_full()
                .overflow_y_scrollbar()
                .child(col().p(AROUND).gap(BETWEEN).children(cards)),
        )
        .into_any_element()
}

/// A card.
pub(super) fn card(p: &FilesPalette) -> Div {
    col()
        .rounded(RADIUS)
        .border_1()
        .border_color(p.card_stroke)
        .bg(p.control)
        .text_size(size::SM)
        .text_color(p.text)
}

/// A card that folds, `key` being its word and `turn` what a press on its title does.
pub(super) fn fold(
    (key, title): (&str, SharedString),
    open: bool,
    contents: impl IntoElement,
    p: &FilesPalette,
    turn: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let sign = if open {
        IconName::ChevronUp
    } else {
        IconName::ChevronDown
    };
    let (hover, ring) = (p.control_secondary, p.accent);
    card(p)
        .child(
            row_start()
                .id(id_of("fg-properties-fold", key))
                .role(Role::Button)
                .aria_label(title.clone())
                .aria_expanded(open)
                .tab_index(0)
                .test_support()
                .min_h(TITLE)
                .px(px(16.))
                .justify_between()
                .rounded(RADIUS)
                .border_1()
                .border_color(transparent_black())
                .hover(move |style| style.bg(hover))
                .focus_visible(move |style| style.border_color(ring))
                .child(title)
                .child(icon(sign).size(CHEVRON).text_color(p.text_secondary))
                .on_click(move |_, window, cx| turn(window, cx)),
        )
        .when(open, |card| {
            card.child(
                col()
                    .gap(px(8.))
                    .p(px(16.))
                    .border_t_1()
                    .border_color(p.divider)
                    .child(contents),
            )
        })
        .into_any_element()
}

/// A line of a card: what it is, and `value` beside it.
pub(super) fn line(key: &str, name: SharedString, value: impl IntoElement, p: &FilesPalette) -> AnyElement {
    row_start()
        .id(id_of("fg-properties-line", key))
        .items_start()
        .gap(px(8.))
        .child(
            div()
                .w(NAMES)
                .flex_none()
                .text_start()
                .text_color(p.text_secondary)
                .child(name),
        )
        .child(div().flex_1().min_w_0().text_start().child(value))
        .into_any_element()
}

/// A [`line()`] whose value is text.
pub(super) fn text_line(key: &str, name: SharedString, value: SharedString, p: &FilesPalette) -> AnyElement {
    let said = SharedString::from(format!("{name}: {value}"));
    let text = div()
        .id(id_of("fg-properties-value", key))
        .role(Role::Label)
        .aria_label(said)
        .test_support()
        .child(value);
    line(key, name, text, p)
}

/// The line between two groups of lines.
pub(super) fn divider(p: &FilesPalette) -> AnyElement {
    div().h(px(1.)).w_full().bg(p.divider).into_any_element()
}

/// A size as it is read and to the byte: "4.2 MB (4,404,019 bytes)".
pub(super) fn in_full(bytes: u64) -> SharedString {
    let whole = usize::try_from(bytes).unwrap_or(usize::MAX);
    if bytes < 1024 {
        return plural(whole, "byte").into();
    }
    t!(
        "{size} ({bytes} bytes)",
        size = format_size(bytes),
        bytes = format_count(whole)
    )
}
