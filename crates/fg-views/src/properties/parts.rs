//! What the pages are drawn with: cards, parts that fold, and lines of a name and a value. Measures are Files v4.4's
//! (`Styles/PropertiesStyles.xaml`, `Views/Properties/GeneralPage.xaml`).

use crate::sidebar::id_of;
use fg_theme::FilesPalette;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::size;
use glint_model::format::{format_count, format_size, plural};
use gpui_kit::{FocusId, canvas, point};

/// The air round a page, and between its cards.
pub(super) const AROUND: Pixels = px(12.);
pub(super) const BETWEEN: Pixels = px(4.);
pub(crate) const RADIUS: Pixels = px(4.);
/// A folding part's title.
const TITLE: Pixels = px(48.);
const CHEVRON: Pixels = px(12.);
/// The column of names.
const NAMES: Rems = rems(8.75);
/// The height of a box for one line of text, and of one that grows while it has one line.
pub(super) const BOX: Pixels = px(32.);
pub(super) const GROWING_BOX: Pixels = px(36.);

/// A page: its cards, scrolled where there are more than fit.
pub(super) fn page(id: &'static str, name: SharedString, cards: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    let cards = cards.into_iter().collect();
    Page { id, name, cards }.into_any_element()
}

#[derive(IntoElement)]
struct Page {
    id: &'static str,
    name: SharedString,
    cards: Vec<AnyElement>,
}

/// The keyboard in a list: the chosen row is the one stop for Tab, and the arrows go on from there.
#[derive(Default)]
pub(super) struct Rows(Vec<FocusHandle>);

/// What a key does with the rows of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowKey {
    /// It chooses the row at this place, if there is one.
    Choose(usize),
    Remove,
}

impl Rows {
    /// Has as many rows as there are now, or more. To be called before they are drawn.
    pub(super) fn fit(&mut self, count: usize, cx: &App) {
        while self.0.len() < count {
            self.0.push(cx.focus_handle().tab_index(0));
        }
    }

    /// What the row `at` is drawn with. Without a chosen one, the first is the stop.
    pub(super) fn handle(&self, at: usize, chosen: Option<usize>) -> Option<FocusHandle> {
        let row = self.0.get(at)?.clone();
        Some(row.tab_stop(chosen.unwrap_or(0) == at))
    }

    /// Gives the keyboard to the row `at`.
    pub(super) fn focus(&self, at: Option<usize>, window: &mut Window, cx: &mut App) {
        if let Some(row) = at.and_then(|at| self.0.get(at)) {
            row.focus(window, cx);
        }
    }

    /// What a key does that was pressed on the row `at`: nothing where a control within the row has the keyboard.
    pub(super) fn key(&self, at: usize, event: &KeyDownEvent, window: &Window) -> Option<RowKey> {
        let here = self.0.get(at).is_some_and(|row| row.is_focused(window));
        if !here || event.keystroke.modifiers.modified() {
            return None;
        }
        match event.keystroke.key.as_str() {
            "up" => Some(RowKey::Choose(at.saturating_sub(1))),
            "down" => Some(RowKey::Choose(at + 1)),
            "delete" => Some(RowKey::Remove),
            _ => None,
        }
    }
}

/// How far a page is scrolled, and the control it was last scrolled for.
pub(crate) struct Scrolled {
    by: ScrollHandle,
    inside: FocusHandle,
    shown: Option<FocusId>,
}

impl Scrolled {
    /// A page that `by` scrolls.
    pub(crate) fn by(by: ScrollHandle, cx: &App) -> Self {
        Self {
            by,
            inside: cx.focus_handle(),
            shown: None,
        }
    }

    /// What tracks the keyboard within the page.
    pub(crate) fn inside(&self) -> &FocusHandle {
        &self.inside
    }
}

impl RenderOnce for Page {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scrolled = window.use_keyed_state(self.id, cx, |_, cx| Scrolled::by(ScrollHandle::new(), cx));
        let Scrolled { by, inside, .. } = scrolled.read(cx);
        let (by, inside) = (by.clone(), inside.clone());
        let cards = col()
            .id("cards")
            .track_focus(&inside)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&by)
            .child(col().flex_none().p(AROUND).gap(BETWEEN).children(self.cards));
        // After the cards, so that they have their places.
        let follow = canvas(
            move |area, window, cx| follow_focus(&scrolled, area, window, cx),
            |_, (), _, _| {},
        );
        div()
            .id(self.id)
            .role(Role::TabPanel)
            .aria_label(self.name)
            .test_support()
            .relative()
            .size_full()
            .child(cards)
            .child(follow.absolute().inset_0())
            .vertical_scrollbar(&by)
    }
}

/// Scrolls a page that shows `area` of its cards to the control the keyboard has come to.
pub(crate) fn follow_focus(scrolled: &Entity<Scrolled>, area: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let Some((focused, place)) = window.focused_bounds() else {
        return;
    };
    let Scrolled { by, inside, shown } = scrolled.read(cx);
    if *shown == Some(focused) || !inside.contains_focused(window, cx) {
        return;
    }
    let down = if place.top() < area.top() {
        area.top() - place.top() + AROUND
    } else if place.bottom() > area.bottom() {
        area.bottom() - place.bottom() - AROUND
    } else {
        px(0.)
    };
    // What the mouse was pressed on is in view.
    if down != px(0.) && window.last_input_was_keyboard() {
        let to = by.offset() + point(px(0.), down);
        by.set_offset(to);
        window.defer(cx, |window, _| window.refresh());
    }
    // It is no news for the page itself, so nothing is told of it.
    scrolled.update(cx, |scrolled, _| scrolled.shown = Some(focused));
}

/// A card.
pub(crate) fn card(p: &FilesPalette) -> Div {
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
    beside(key, name.into_any_element(), value, p)
}

/// A [`line()`] whose value stands in a box, `height` high with one line: its name is level with that line.
pub(super) fn boxed_line(
    key: &str,
    name: SharedString,
    value: impl IntoElement,
    height: Pixels,
    p: &FilesPalette,
) -> AnyElement {
    let name = row_start().min_h(height).child(name);
    beside(key, name.into_any_element(), value, p)
}

fn beside(key: &str, name: AnyElement, value: impl IntoElement, p: &FilesPalette) -> AnyElement {
    row_start()
        .id(id_of("fg-properties-line", key))
        .test_support()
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

/// `value` as it is shown: in a path a line may end after each folder, and not only after the drive.
fn breakable(value: SharedString) -> SharedString {
    if value.contains('\\') {
        value.replace('\\', "\\\u{200b}").into()
    } else {
        value
    }
}

/// A [`line()`] whose value is text.
pub(super) fn text_line(key: &str, name: SharedString, value: SharedString, p: &FilesPalette) -> AnyElement {
    let said = SharedString::from(format!("{name}: {value}"));
    let text = div()
        .id(id_of("fg-properties-value", key))
        .role(Role::Label)
        .aria_label(said)
        .test_support()
        .child(breakable(value));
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
