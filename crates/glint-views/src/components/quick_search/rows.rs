//! The rows of Quick Search, files and what the app offers, and the keys under them.

use super::offers::{Offer, OfferPicture};
use super::search::mark_range;
use super::{Drag, How, QuickSearch};
use crate::components::file_grid::thumbnail::kind_icon_filled;
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::entries::FileEntry;
use glint_model::file_types::kind_of;
use glint_model::format::format_size;
use glint_model::paths::{into_text, parent_path};
use gpui_kit::img;
use std::ops::Range;

/// The start of every row: how large it is, and that it is the highlighted one.
fn row_of(
    row: usize,
    active: bool,
    t: &theme::Tokens,
) -> impl Styled + StatefulInteractiveElement + ParentElement + IntoElement + FluentBuilder + use<> {
    row_start()
        .id(("quick-search-row", row))
        .role(Role::ListBoxOption)
        .aria_selected(active)
        .when(active, StatefulInteractiveElement::aria_active_descendant)
        .test_support()
        .gap(space(3.))
        .h(space(12.))
        .w_full()
        .px(space(3.))
        .rounded(theme::size::RADIUS)
        .cursor_pointer()
        .when(active, |row| row.bg(t.accent))
}

/// `name` with `marked` of it marked, over the line `about`.
fn two_lines(name: &SharedString, marked: Option<Range<usize>>, about: SharedString, t: &theme::Tokens) -> Div {
    let shown = isolate(name.clone());
    // The isolate puts a mark before the name (and one after it): the marked range moves past the first.
    let shift = if shown.len() == name.len() {
        0
    } else {
        '\u{2067}'.len_utf8()
    };
    let marked = marked.map(|marked| {
        (
            marked.start + shift..marked.end + shift,
            HighlightStyle {
                color: Some(t.primary),
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
        )
    });
    col()
        .flex_1()
        .min_w_0()
        .align_start()
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(theme::size::SM)
                .child(StyledText::new(shown).with_highlights(marked)),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(isolate(about)),
        )
}

/// What stands at the end of a row.
fn at_the_end(text: impl IntoElement, t: &theme::Tokens) -> Div {
    div()
        .flex_none()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(text)
}

impl QuickSearch {
    /// A result: its kind's icon, its name with the part that matched marked, the folder it is in, and its size.
    pub(super) fn row(
        row: usize,
        entry: &FileEntry,
        active: bool,
        words: &[String],
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Where it is, as text to show.
        let folder = parent_path(&into_text(entry.path.clone()));
        let down_path = entry.path.clone();
        row_of(row, active, t)
            .aria_label(entry.name.clone())
            .aria_description(folder.clone())
            // The box keeps the keyboard when a result is pressed; the press may become a drag out.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, _| {
                    window.prevent_default();
                    this.drag = Some(Drag {
                        origin: event.position,
                        path: down_path.clone(),
                        started: false,
                    });
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                this.row_moved(row, event, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| {
                    this.drag = None;
                }),
            )
            .on_click(cx.listener({
                let entry = entry.clone();
                move |this, event: &ClickEvent, _, cx| this.open(entry.clone(), event.modifiers().alt, cx)
            }))
            // As tall as the two lines beside it let it be.
            .child(kind_icon_filled(
                kind_of(entry),
                (theme::rem_size(cx) * 1.5).round(),
                cx,
            ))
            .child(two_lines(
                &entry.name.clone().into(),
                mark_range(&entry.name, words),
                folder.into(),
                t,
            ))
            .when(!entry.dir, |row| row.child(at_the_end(format_size(entry.size), t)))
            .into_any_element()
    }

    /// What the app offers: its picture, its name, the line about it, and what it is.
    pub(super) fn offer_row(
        row: usize,
        offer: &Offer,
        active: bool,
        words: &[String],
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let edge = (theme::rem_size(cx) * 1.5).round();
        let picture = match &offer.picture {
            OfferPicture::Sign(sign) => icon(*sign).size(edge).text_color(t.primary).into_any_element(),
            OfferPicture::Image(image) => img(image.clone()).size(edge).into_any_element(),
        };
        let taken = offer.clone();
        row_of(row, active, t)
            .aria_label(offer.name.clone())
            .aria_description(label_and_value(&offer.kind, &offer.about))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| this.set_active(row, cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                let keys = event.modifiers();
                let how = match (keys.alt, keys.control && keys.shift) {
                    (true, _) => How::InGlint,
                    (_, true) => How::Elevated,
                    _ => How::Plainly,
                };
                this.take(&taken, how, window, cx);
            }))
            .child(div().flex_none().size(edge).child(picture))
            .child(two_lines(
                &offer.name,
                mark_range(&offer.name, words),
                offer.about.clone(),
                t,
            ))
            .child(at_the_end(offer.kind.clone(), t))
            .into_any_element()
    }

    /// The keys for the highlighted row, in the footer.
    pub(super) fn hints(&self) -> Vec<AnyElement> {
        let mut hints = Vec::new();
        let mut hint = |keys, name, what| hints.push(Self::hint(hints.len(), keys, name, what).into_any_element());
        if let Some(offer) = self.offers.get(self.active_row()) {
            let copies = offer.enter == super::OfferEnter::Copy;
            hint("enter", "Enter", if copies { t!("copy") } else { t!("open") });
            if offer.elevates {
                hint("ctrl-shift-enter", "Ctrl+Shift+Enter", t!("as administrator"));
            } else if offer.copy.is_some() && !copies {
                hint("ctrl-c", "Ctrl+C", t!("copy"));
            }
        } else {
            let opens = if self.over_dialog {
                t!("open (a folder: in the dialog)")
            } else {
                t!("open")
            };
            hint("enter", "Enter", opens);
            if !self.over_dialog && self.entry_at(self.active_row()).is_some_and(super::is_program) {
                hint("ctrl-shift-enter", "Ctrl+Shift+Enter", t!("as administrator"));
            }
            hint("alt-enter", "Alt+Enter", t!("show in Glint"));
            hint("ctrl-c", "Ctrl+C", t!("copy path"));
        }
        hint("escape", "Esc", t!("close"));
        hints
    }

    /// A key and what it does, in the footer: the key's cap, then the words. `keys` is the keystroke; `name` is
    /// how a screen reader says it.
    fn hint(n: usize, keys: &'static str, name: &'static str, what: SharedString) -> impl IntoElement {
        row_start()
            .id(("quick-search-hint", n))
            .role(Role::Group)
            .aria_label(label_and_value(name, &what))
            .test_support()
            .flex_none()
            .gap(space(1.))
            .children(Keystroke::parse(keys).ok().map(Kbd::new))
            .child(what)
    }
}
