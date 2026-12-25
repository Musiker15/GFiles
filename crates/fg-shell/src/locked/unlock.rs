//! The dialog that asks for the password of a folder.

use super::{Locked, enter, lacks_winfsp, name_of, open, secret_box, why_winfsp, words};
use crate::actions::explorer;
use crate::parts::{group, note, warning_line};
use crate::winfsp::{Card, Installed};
use fg_locked::{Error, Tree};
use glint_explorer::explorer::TabId;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::location::Location;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;
use zeroize::Zeroizing;

/// How the attempt stands.
enum Attempt {
    None,
    Running,
    Failed(SharedString),
    /// It is open.
    Done,
}

/// It.
pub(crate) struct Unlock {
    folder: PathBuf,
    /// The tab that showed the locked folder.
    tab: TabId,
    pub(crate) secret: Entity<InputState>,
    attempt: Attempt,
    lacks_winfsp: bool,
    card: Entity<Card>,
    _subscriptions: [Subscription; 2],
}

/// Asks for the password of `folder`, which `tab` shows as it is on the disk.
pub(crate) fn show(folder: PathBuf, tab: TabId, window: &mut Window, cx: &mut App) -> Entity<Unlock> {
    let title = t!("Open “{name}”", name = name_of(&folder));
    let view = cx.new(|cx| Unlock::new(folder, tab, window, cx));
    let secret = view.read(cx).secret.clone();
    let its = view.downgrade();
    dialogs::show_unless(window, cx, title, px(460.), view.clone(), move |cx| {
        its.upgrade()
            .is_some_and(|view| matches!(view.read(cx).attempt, Attempt::Running))
    });
    window.focus(&secret.focus_handle(cx), cx);
    view
}

impl Unlock {
    fn new(folder: PathBuf, tab: TabId, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let secret = secret_box(window, cx);
        let card = cx.new(|cx| Card::new(why_winfsp(), cx));
        let subscriptions = [
            cx.subscribe_in(&secret, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.go(window, cx),
                _ => {}
            }),
            cx.subscribe(&card, |_, _, _: &Installed, cx| Self::look(cx)),
        ];
        cx.on_release(Self::left).detach();
        Self::look(cx);
        Self {
            folder,
            tab,
            secret,
            attempt: Attempt::None,
            lacks_winfsp: false,
            card,
            _subscriptions: subscriptions,
        }
    }

    fn look(cx: &mut Context<Self>) {
        let looking = cx.background_spawn(async { lacks_winfsp() });
        cx.spawn(async move |this, cx| {
            let lacks = looking.await;
            this.update(cx, |this, cx| {
                this.lacks_winfsp = lacks;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Closed without a password: the tab goes back, as nobody can read what it shows.
    fn left(&mut self, cx: &mut App) {
        if cx.has_global::<Locked>() {
            cx.global_mut::<Locked>().asking = None;
        }
        if matches!(self.attempt, Attempt::Done) {
            return;
        }
        let (tab, folder) = (self.tab, Location::from_path(&self.folder));
        explorer(cx, |e, cx| {
            let shows = e
                .active_tab()
                .is_some_and(|now| now.id == tab && now.location.same(&folder));
            if shows {
                e.go_back_or_up(cx).detach();
            }
        });
    }

    fn can(&self, cx: &App) -> bool {
        !self.lacks_winfsp && !matches!(self.attempt, Attempt::Running) && !self.secret.read(cx).value().is_empty()
    }

    pub(crate) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(cx) {
            return;
        }
        let secret = Zeroizing::new(self.secret.read(cx).value().to_string());
        let (folder, tab) = (self.folder.clone(), self.tab);
        let opening = open(self.folder.clone(), move || Tree::open(&folder, &secret), cx);
        self.attempt = Attempt::Running;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = opening.await;
            this.update_in(cx, |this, window, cx| match done {
                Ok(place) => {
                    this.attempt = Attempt::Done;
                    window.close_dialog(cx);
                    enter(&place, Some(tab), cx);
                }
                Err(error) => {
                    this.lacks_winfsp |= matches!(error, Error::NoWinFsp);
                    this.attempt = Attempt::Failed(words(&error));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Unlock {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can(cx);
        main_action(cx, can, Self::go);
        let running = matches!(self.attempt, Attempt::Running);
        let name = t!("Password or recovery key");
        let secret = Input::new(&self.secret)
            .disabled(running)
            .mask_toggle()
            .aria_label(name.clone());
        let failed = match &self.attempt {
            Attempt::Failed(why) => Some(
                div()
                    .id("fg-unlock-failed")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .child(warning_line(why.clone(), cx)),
            ),
            _ => None,
        };
        col()
            .id("fg-unlock")
            .role(Role::Group)
            .aria_label(t!("Open a folder with a password"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .children(self.lacks_winfsp.then(|| self.card.clone()))
            .child(group(name, secret, cx))
            .children(failed)
            .child(note(
                t!("It stays open until you lock it in the sidebar or close GFiles."),
                cx,
            ))
            .child(last_line([
                cancel_button("fg-unlock-cancel").disabled(running),
                Button::new("fg-unlock-go")
                    .primary()
                    .label(t!("Open"))
                    .loading(running)
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}
