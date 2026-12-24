//! The dialog that clones a repository (`Dialogs/CloneRepoDialog.xaml`).

use super::hub::hub;
use super::{busy, tell};
use crate::actions::explorer;
use fg_git::{address, name_of_address};
use glint_core::actions::valid_name;
use glint_explorer::explorer::NavOptions;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::location::Location;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;
use std::time::Duration;

/// How long the notice about a clone that is done stays: opening it is the next thing to do.
const OFFER_FOR: Duration = Duration::from_secs(12);

struct Clone {
    /// Where the new folder goes.
    folder: PathBuf,
    from: Entity<InputState>,
    name: Entity<InputState>,
    /// The name this dialog put in the box last: another one was typed.
    suggested: String,
    _subscriptions: [Subscription; 2],
}

/// Opens it for a clone in `folder`. An address on the clipboard is taken as the one that is meant.
pub(super) fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    let copied = copied.as_deref().and_then(address).unwrap_or_default();
    let view = cx.new(|cx| Clone::new(folder, copied, window, cx));
    let from = view.read(cx).from.clone();
    dialogs::show(window, cx, t!("Clone repository"), px(480.), view);
    from.update(cx, |from, cx| from.focus(window, cx));
}

impl Clone {
    fn new(folder: PathBuf, copied: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let suggested = name_of_address(&copied).unwrap_or_default();
        let from = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://github.com/owner/name")
                .default_value(copied)
        });
        let name = cx.new(|cx| InputState::new(window, cx).default_value(suggested.clone()));
        let typed = cx.subscribe_in(&from, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.suggest(window, cx),
            InputEvent::PressEnter { .. } => this.go(window, cx),
            _ => {}
        });
        let named = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.go(window, cx),
            _ => cx.notify(),
        });
        Self {
            folder,
            from,
            name,
            suggested,
            _subscriptions: [typed, named],
        }
    }

    /// Names the folder like the repository, unless another name was typed.
    fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let found = address(&self.from.read(cx).value());
        if let Some(name) = found.and_then(|from| name_of_address(&from))
            && self.name.read(cx).value().as_ref() == self.suggested
        {
            self.suggested.clone_from(&name);
            self.name.update(cx, |box_, cx| box_.set_value(name, window, cx));
        }
        cx.notify();
    }

    fn chosen(&self, cx: &App) -> Option<fg_git::Clone> {
        let name = self.name.read(cx).value();
        let name = name.trim();
        let from = address(&self.from.read(cx).value())?;
        valid_name(name, false).then(|| fg_git::Clone {
            from,
            into: self.folder.join(name),
        })
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(clone) = self.chosen(cx) else { return };
        window.close_dialog(cx);
        start(clone, window, cx);
    }
}

fn start(clone: fg_git::Clone, window: &mut Window, cx: &mut App) {
    let into = clone.into.clone();
    let folder = into.file_name().unwrap_or_default().display().to_string();
    let name = t!("Clone “{name}”", name = folder);
    let doing = hub(cx).update(cx, |hub, cx| {
        hub.run(
            name.clone(),
            into.clone(),
            true,
            move |git, stop, told| git.clone_repo(&clone, stop, told),
            cx,
        )
    });
    let Some(doing) = doing else {
        return busy(window, cx);
    };
    window
        .spawn(cx, async move |cx| {
            let done = doing.await;
            cx.update(|window, cx| match done {
                Ok(()) => {
                    let note = Notification::success(t!("Cloned into “{name}”", name = folder))
                        .action(move |_, _, _| {
                            let into = into.clone();
                            Button::new("fg-git-open-clone")
                                .label(t!("Open"))
                                .on_click(move |_, _, cx| {
                                    let into = Location::from_path(&into);
                                    explorer(cx, |e, cx| e.navigate(into, NavOptions::default(), cx));
                                })
                        })
                        .hide_after(OFFER_FOR);
                    window.push_notification(note, cx);
                }
                Err(error) => tell(&name, &error, window, cx),
            })
            .ok();
        })
        .detach();
}

impl Render for Clone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can = self.chosen(cx).is_some();
        main_action(cx, can, Self::go);
        let typed = self.from.read(cx).value();
        let says = (!typed.trim().is_empty() && address(&typed).is_none()).then(|| {
            t!("This is no address of a repository. It begins with https:// or looks like git@example.org:owner/name.")
        });
        let caption = |text: SharedString| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(text)
        };
        let field = |label: SharedString, input: &Entity<InputState>| {
            col()
                .gap(px(4.))
                .child(caption(label.clone()))
                .child(Input::new(input).aria_label(label))
        };
        col()
            .id("fg-clone")
            .role(Role::Group)
            .aria_label(t!("Clone repository"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(field(t!("Address of the repository"), &self.from))
            .children(says.map(|says| {
                div()
                    .id("fg-clone-says")
                    .role(Role::Alert)
                    .aria_label(says.clone())
                    .test_support()
                    .text_color(t.destructive)
                    .child(says)
            }))
            .child(field(t!("Name of the folder"), &self.name))
            .child(last_line([
                cancel_button("fg-clone-cancel"),
                Button::new("fg-clone-go")
                    .primary()
                    .label(t!("Clone"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}
