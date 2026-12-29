//! Pinned tabs, which stay when a key or the middle button closes tabs, and the dialog that names a tab.

use crate::tab_bar::{close, in_bar};
use glint_explorer::explorer::{self, TabId};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::store::LONGEST_PIN_NAME;
use glint_views::dialogs::{self, cancel_button, main_action};
use std::time::Duration;

/// The notice that a tab stayed, so that there is one at a time.
struct Stays;

/// Closes the tab `id`, or the one shown, unless it is pinned: then it says how to close it. For the ways to close a tab
/// that are easily taken by mistake.
pub fn close_unless_pinned(id: Option<TabId>, window: &mut Window, cx: &mut App) {
    let e = explorer::explorer(cx).read(cx);
    let id = id.or_else(|| in_bar(e).map(|(_, front)| front));
    if id.is_some_and(|id| e.is_pinned(id)) {
        let note = Notification::info(t!("Its right-click menu closes it."))
            .title(t!("This tab is pinned"))
            .id::<Stays>()
            .hide_after(Duration::from_secs(4));
        window.push_notification(note, cx);
        return;
    }
    close(id, window, cx);
}

/// Pins the tab shown, or has it be one like the others again.
pub fn toggle_pin(cx: &mut App) {
    explorer::explorer(cx).update(cx, |e, cx| {
        if let Some((_, front)) = in_bar(e) {
            let pinned = e.is_pinned(front);
            e.pin_tab(front, !pinned, cx);
        }
    });
}

/// The dialog for a tab's name.
pub(crate) struct NameTab {
    id: TabId,
    pub(crate) name: Entity<InputState>,
    _typed: Subscription,
}

/// Asks what the tab `id`, or the one shown, is to be called.
pub fn ask_name(id: Option<TabId>, window: &mut Window, cx: &mut App) {
    let e = explorer::explorer(cx).read(cx);
    let id = id.or_else(|| in_bar(e).map(|(_, front)| front));
    let Some(id) = id.filter(|&id| e.choosing().is_none() && e.tab(id).is_some()) else {
        return;
    };
    let was = e.given_name(id).unwrap_or_default().to_owned();
    let view = cx.new(|cx| {
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(was)
                .placeholder(t!("The folder's name"))
        });
        let typed = cx.subscribe_in(
            &name,
            window,
            |this: &mut NameTab, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save(window, cx);
                }
            },
        );
        NameTab {
            id,
            name,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("Rename tab"), px(400.), view.clone());
    let name = view.read(cx).name.clone();
    name.update(cx, |name, cx| {
        name.focus(window, cx);
        name.select_all(window, cx);
    });
}

impl NameTab {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (self.id, self.name.read(cx).value());
        explorer::explorer(cx).update(cx, |e, cx| e.name_tab(id, &name, cx));
        window.close_dialog(cx);
    }
}

impl Render for NameTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        main_action(cx, true, Self::save);
        let hint = t!(
            "Up to {count} characters. Leave it empty to call the tab by its folder again.",
            count = LONGEST_PIN_NAME
        );
        col()
            .id("fg-name-tab")
            .role(Role::Group)
            .aria_label(t!("Rename tab"))
            .test_support()
            .gap(px(16.))
            .child(Input::new(&self.name).aria_label(t!("Name")))
            .child(
                div()
                    .text_size(glint_kit::theme::size::XS)
                    .text_color(glint_kit::theme::tokens(cx).muted_foreground)
                    .child(hint),
            )
            .child(dialogs::last_line([
                cancel_button("fg-name-tab-cancel"),
                Button::new("fg-name-tab-save")
                    .primary()
                    .label(t!("Save"))
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            ]))
    }
}
