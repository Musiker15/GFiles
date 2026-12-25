//! Small parts that the dialogs share.

use glint_kit::kit::prelude::*;
use glint_kit::theme;

/// A quiet line that explains something.
pub(crate) fn note(says: impl Into<SharedString>, cx: &App) -> Div {
    let t = theme::tokens(cx);
    div()
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
        .child(says.into())
}

/// A line that warns, or says what didn't work.
pub(crate) fn warning_line(says: SharedString, cx: &App) -> Div {
    let t = theme::tokens(cx);
    row_start()
        .items_start()
        .gap(px(6.))
        .text_size(theme::size::XS)
        .child(
            div()
                .flex_none()
                .mt(px(1.))
                .child(icon(IconName::TriangleAlert).size_3p5().text_color(t.destructive)),
        )
        .child(div().flex_1().min_w_0().child(says))
}

/// `inner` under its name.
pub(crate) fn group(name: SharedString, inner: impl IntoElement, cx: &App) -> Div {
    let t = theme::tokens(cx);
    col()
        .gap(px(4.))
        .child(
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(name),
        )
        .child(inner)
}
