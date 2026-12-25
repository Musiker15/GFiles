//! The dialog that gives a folder another password.

use super::new::SHORTEST;
use super::{cost, name_of, secret_box, words};
use crate::parts::{group, note, warning_line};
use fg_locked::{Error, change_password};
use glint_core::host::async_runtime::spawn_blocking;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::io;
use std::path::PathBuf;
use zeroize::Zeroizing;

/// It.
pub(crate) struct Password {
    folder: PathBuf,
    /// The one until now, the new one, and that again.
    pub(crate) boxes: [Entity<InputState>; 3],
    running: bool,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Asks for another password for `folder`.
pub(crate) fn show(folder: PathBuf, window: &mut Window, cx: &mut App) -> Entity<Password> {
    let title = t!("Change the password of “{name}”", name = name_of(&folder));
    let view = cx.new(|cx| {
        let boxes = std::array::from_fn(|_| secret_box(window, cx));
        let subscriptions = boxes.iter().map(|input| {
            cx.subscribe_in(
                input,
                window,
                |this: &mut Password, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.go(window, cx),
                    _ => {}
                },
            )
        });
        let subscriptions = subscriptions.collect();
        Password {
            folder,
            boxes,
            running: false,
            error: None,
            _subscriptions: subscriptions,
        }
    });
    let its = view.downgrade();
    dialogs::show_unless(window, cx, title, px(460.), view.clone(), move |cx| {
        its.upgrade().is_some_and(|view| view.read(cx).running)
    });
    let first = view.read(cx).boxes[0].focus_handle(cx);
    window.focus(&first, cx);
    view
}

impl Password {
    fn text(&self, at: usize, cx: &App) -> Zeroizing<String> {
        Zeroizing::new(self.boxes[at].read(cx).value().to_string())
    }

    fn lacks(&self, cx: &App) -> Option<SharedString> {
        let (new, again) = (self.text(1, cx), self.text(2, cx));
        if new.chars().count() < SHORTEST {
            return Some(t!("The password needs at least {count} characters.", count = SHORTEST));
        }
        (new != again).then(|| t!("The two passwords are not the same."))
    }

    fn can(&self, cx: &App) -> bool {
        !self.running && !self.text(0, cx).is_empty() && self.lacks(cx).is_none()
    }

    pub(crate) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(cx) {
            return;
        }
        let (old, new, folder) = (self.text(0, cx), self.text(1, cx), self.folder.clone());
        let changing = spawn_blocking(move || change_password(&folder, &old, &new, cost()));
        self.running = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = changing
                .await
                .unwrap_or_else(|error| Err(Error::Io(io::Error::other(error))));
            this.update_in(cx, |this, window, cx| {
                this.running = false;
                match done {
                    Ok(()) => {
                        window.close_dialog(cx);
                        let says = t!("The new password works from now on. The recovery key stays the same.");
                        window.push_notification(Notification::success(says), cx);
                    }
                    Err(error) => {
                        this.error = Some(words(&error));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Password {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can(cx);
        main_action(cx, can, Self::go);
        let names = [
            t!("Password until now, or recovery key"),
            t!("New password"),
            t!("New password again"),
        ];
        let boxes = names.into_iter().zip(&self.boxes).map(|(name, input)| {
            let input = Input::new(input)
                .disabled(self.running)
                .mask_toggle()
                .aria_label(name.clone());
            group(name, input, cx)
        });
        let boxes: Vec<Div> = boxes.collect();
        let typed = !self.text(2, cx).is_empty();
        let wrong = self.error.clone().or_else(|| self.lacks(cx).filter(|_| typed));
        col()
            .id("fg-locked-password")
            .role(Role::Group)
            .aria_label(t!("Change the password"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .children(boxes)
            .children(wrong.map(|why| {
                div()
                    .id("fg-locked-password-wrong")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .child(warning_line(why, cx))
            }))
            .child(note(
                t!("A copy of the folder made before, in a backup for example, still opens with the old password."),
                cx,
            ))
            .child(last_line([
                cancel_button("fg-locked-password-cancel").disabled(self.running),
                Button::new("fg-locked-password-go")
                    .primary()
                    .label(t!("Change"))
                    .loading(self.running)
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}
