//! The check box that a row or a tile shows while it is selected, or while the pointer is on it: a press on it selects
//! the item, or takes it out of the selection, and leaves the others alone.

use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use glint_model::habits::{Habits, habits};
use gpui_kit::AccessibleAction;
use std::rc::Rc;

/// How a list behaves in this window. One that answers a program's dialog has no check boxes: it may take a single file,
/// and doesn't know.
pub(crate) fn habits_in(explorer: &Explorer) -> Habits {
    let habits = habits();
    Habits {
        check_boxes: habits.check_boxes && explorer.choosing().is_none(),
        ..habits
    }
}

/// The box of the item called `name`, `on` while it is selected. `toggle` runs as the button goes down, and the row or the
/// tile it is on never hears of that press. A screen reader can press it too. Tab doesn't stop at it: the keys that
/// select do the same.
pub(crate) fn check_box<F: Fn(&mut Window, &mut App) + 'static>(
    id: (&'static str, usize),
    name: SharedString,
    on: bool,
    t: &Tokens,
    toggle: F,
) -> impl Styled + StatefulInteractiveElement + ParentElement + IntoElement + FluentBuilder + use<F> {
    let toggle = Rc::new(toggle);
    let pressed = toggle.clone();
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(name)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| pressed(window, cx))
        .test_support()
        .flex()
        .items_center()
        .justify_center()
        .child(square(on, t))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            toggle(window, cx);
        })
}

/// The box as it is drawn.
fn square(on: bool, t: &Tokens) -> Div {
    div()
        .flex_none()
        .size(rems(1.))
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(if on { t.primary } else { t.muted_foreground })
        .bg(if on { t.primary } else { t.background })
        .flex()
        .items_center()
        .justify_center()
        .when(on, |square| {
            square.child(icon(IconName::Check).size(rems(0.75)).text_color(t.primary_foreground))
        })
}

#[cfg(test)]
pub(super) mod tests;
