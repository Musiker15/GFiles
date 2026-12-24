//! The dialog that asks what an alternate data stream is to be called.

use super::system::{self, Job};
use super::{said, tell};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;

struct NewStream {
    files: Vec<PathBuf>,
    name: Entity<InputState>,
    _typed: Subscription,
}

/// Opens it for a stream in each of `files`.
pub(super) fn open(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe_in(
            &name,
            window,
            |this: &mut NewStream, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.make(window, cx),
                _ => cx.notify(),
            },
        );
        NewStream {
            files,
            name,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("Create alternate data stream"), px(420.), view.clone());
    let name = view.read(cx).name.clone();
    name.update(cx, |name, cx| name.focus(window, cx));
}

impl NewStream {
    fn can(&self, cx: &App) -> bool {
        fg_actions::is_stream_name(&self.name.read(cx).value())
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_string();
        let files = self.files.clone();
        window.close_dialog(cx);
        let doing = system::start(
            Job::Stream {
                files,
                name: name.clone(),
            },
            window,
            cx,
        );
        window
            .spawn(cx, async move |cx| {
                let done = doing.await;
                cx.update(|window, cx| match done {
                    Ok(_) => said(t!("Created the data stream “{name}”", name = name), window, cx),
                    Err(failure) => tell(&t!("Create alternate data stream"), &failure, window, cx),
                })
                .ok();
            })
            .detach();
    }
}

impl Render for NewStream {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can = self.can(cx);
        main_action(cx, can, Self::make);
        let wrong = !can && !self.name.read(cx).value().is_empty();
        let hint = if wrong {
            t!("A name can't have : \\ or / in it.")
        } else {
            t!(
                "A stream is more content that travels with the file on NTFS drives. File X-Ray lists the streams of a file."
            )
        };
        col()
            .id("fg-new-stream")
            .role(Role::Group)
            .aria_label(t!("Create alternate data stream"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(Input::new(&self.name).aria_label(t!("Name of the stream")))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(if wrong { t.destructive } else { t.muted_foreground })
                    .child(hint),
            )
            .child(last_line([
                cancel_button("fg-stream-cancel"),
                Button::new("fg-stream-make")
                    .primary()
                    .label(t!("Create"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.make(window, cx))),
            ]))
    }
}
