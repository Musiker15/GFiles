//! The dialog that makes a shortcut to anything: a file, a folder, a program with its arguments, an address in the web.

use super::system::{self, Job};
use super::{made_shortcuts, tell};
use fg_actions::Target;
use glint_core::actions::valid_name;
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;
use std::time::Duration;

/// How long the typing rests before what it leads to is looked for.
const RESTS: Duration = Duration::from_millis(150);

struct NewShortcut {
    folder: PathBuf,
    target: Entity<InputState>,
    name: Entity<InputState>,
    /// The name this dialog put in the box last: another one was typed.
    suggested: String,
    /// Where it leads, once that is known.
    leads: Option<Target>,
    /// What is typed leads nowhere.
    nowhere: bool,
    looking: Option<Task<()>>,
    _subscriptions: [Subscription; 2],
}

/// Opens it for a shortcut in `folder`.
pub(super) fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| NewShortcut::new(folder, window, cx));
    dialogs::show(window, cx, t!("New shortcut"), px(480.), view.clone());
    let target = view.read(cx).target.clone();
    target.update(cx, |target, cx| target.focus(window, cx));
}

impl NewShortcut {
    fn new(folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = t!("A path, a program or a web address");
        let target = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let name = cx.new(|cx| InputState::new(window, cx));
        let changed = cx.subscribe_in(&target, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => this.look(window, cx),
            InputEvent::PressEnter { .. } => this.make(window, cx),
            _ => {}
        });
        let named = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.make(window, cx),
            _ => cx.notify(),
        });
        Self {
            folder,
            target,
            name,
            suggested: String::new(),
            leads: None,
            nowhere: false,
            looking: None,
            _subscriptions: [changed, named],
        }
    }

    /// Finds out where what is typed leads, off the window's thread: it can be on a server that is slow to answer.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leads = None;
        self.nowhere = false;
        cx.notify();
        let typed = self.target.read(cx).value().to_string();
        if typed.trim().is_empty() {
            self.looking = None;
            return;
        }
        let rests = cx.background_executor().timer(RESTS);
        self.looking = Some(cx.spawn_in(window, async move |this, cx| {
            rests.await;
            let Ok(looking) = cx.update(|_, cx| system::target_of(typed, cx)) else {
                return;
            };
            let leads = looking.await;
            this.update_in(cx, |this, window, cx| this.leads_to(leads, window, cx))
                .ok();
        }));
    }

    fn leads_to(&mut self, leads: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        self.nowhere = leads.is_none();
        if let Some(target) = &leads
            && self.name.read(cx).value().as_ref() == self.suggested
        {
            self.suggested = glint_model::paths::into_text(target.name());
            let name = self.suggested.clone();
            self.name.update(cx, |box_, cx| box_.set_value(name, window, cx));
        }
        self.leads = leads;
        cx.notify();
    }

    fn can(&self, cx: &App) -> bool {
        self.leads.is_some() && valid_name(&self.name.read(cx).value(), false)
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.leads.clone().filter(|_| self.can(cx)) else {
            return;
        };
        let name = self.name.read(cx).value().trim().to_string();
        let folder = self.folder.clone();
        window.close_dialog(cx);
        let doing = system::start(Job::Shortcut { target, folder, name }, window, cx);
        window
            .spawn(cx, async move |cx| {
                let done = doing.await;
                cx.update(|window, cx| match done {
                    Ok(made) => made_shortcuts(made, cx),
                    Err(failure) => tell(&t!("New shortcut"), &failure, window, cx),
                })
                .ok();
            })
            .detach();
    }

    /// Has a file or a folder chosen in Windows' dialog.
    fn browse(folders: bool, window: &mut Window, cx: &mut Context<Self>) {
        let options = pickers::Options::new()
            .title(t!("Where the shortcut leads").to_string())
            .owner(core_bridge::hwnd_of(window));
        let picked = if folders {
            pickers::open_folder(options)
        } else {
            pickers::open_file(options)
        };
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update_in(cx, |this, window, cx| {
                    this.target.update(cx, |box_, cx| box_.set_value(path, window, cx));
                    this.look(window, cx);
                })
                .ok();
            }
        })
        .detach();
    }
}

impl Render for NewShortcut {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let can = self.can(cx);
        main_action(cx, can, Self::make);
        let says = if self.nowhere {
            Some(t!("There is nothing at this path, and it is no web address."))
        } else if self.leads.is_some() && !can {
            Some(t!("A shortcut can't be called that."))
        } else {
            None
        };
        let caption = |text: SharedString| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(text)
        };
        let browse = |id: &'static str, label: SharedString, folders: bool, cx: &mut Context<Self>| {
            Button::new(id)
                .label(label)
                .on_click(cx.listener(move |_, _, window, cx| Self::browse(folders, window, cx)))
        };
        col()
            .id("fg-new-shortcut")
            .role(Role::Group)
            .aria_label(t!("New shortcut"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                col()
                    .gap(px(4.))
                    .child(caption(t!("Leads to")))
                    .child(Input::new(&self.target).aria_label(t!("Leads to")))
                    .child(
                        row_start()
                            .gap(px(8.))
                            .child(browse("fg-shortcut-file", t!("Choose a file…"), false, cx))
                            .child(browse("fg-shortcut-folder", t!("Choose a folder…"), true, cx)),
                    ),
            )
            .child(
                col()
                    .gap(px(4.))
                    .child(caption(t!("Name")))
                    .child(Input::new(&self.name).aria_label(t!("Name"))),
            )
            .children(says.map(|says| {
                div()
                    .id("fg-shortcut-says")
                    .role(Role::Alert)
                    .aria_label(says.clone())
                    .test_support()
                    .text_color(t.destructive)
                    .child(says)
            }))
            .child(last_line([
                cancel_button("fg-shortcut-cancel"),
                Button::new("fg-shortcut-make")
                    .primary()
                    .label(t!("Create"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.make(window, cx))),
            ]))
    }
}
