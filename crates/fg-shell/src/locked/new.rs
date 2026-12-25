//! The dialog that makes a folder with a password, empty or for what is in an ordinary folder. It shows the recovery
//! key once, and stays until someone says that it is kept.

use super::{cost, enter, failed, lacks_winfsp, name_of, open, protect, secret_box, why_winfsp, words};
use crate::actions::explorer;
use crate::parts::{group, note, warning_line};
use crate::winfsp::{Card, Installed};
use fg_actions::free_name;
use fg_locked::{Error, Made, Only, Tree};
use fg_views::check_box::check_box;
use glint_core::host::async_runtime::spawn_blocking;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::paths::into_text;
use glint_views::clipboard::CopyButton;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::io;
use std::path::PathBuf;
use zeroize::Zeroizing;

/// The fewest letters a password has.
pub(super) const SHORTEST: usize = 8;

/// What gets a password.
#[derive(Clone, Debug)]
pub(crate) enum What {
    /// A new folder in this one.
    New(PathBuf),
    /// All that is in this folder.
    Copy(PathBuf),
}

/// How far it is.
enum Step {
    Asking,
    Making,
    /// It is made.
    Made {
        folder: PathBuf,
        tree: Option<Box<Tree>>,
        /// Keeps others out of the one that something is copied into, until that is done.
        only: Option<Only>,
        recovery: Zeroizing<String>,
        /// Someone says that they have kept the key.
        kept: bool,
    },
}

/// It.
pub(crate) struct Dialog {
    what: What,
    pub(crate) name: Entity<InputState>,
    pub(crate) password: Entity<InputState>,
    pub(crate) again: Entity<InputState>,
    step: Step,
    error: Option<SharedString>,
    lacks_winfsp: bool,
    card: Entity<Card>,
    _subscriptions: Vec<Subscription>,
}

/// Opens the dialog.
pub(crate) fn show(what: What, window: &mut Window, cx: &mut App) -> Entity<Dialog> {
    let title = match &what {
        What::New(_) => t!("New folder with a password"),
        What::Copy(folder) => t!("Protect “{name}” with a password", name = name_of(folder)),
    };
    let is_new = matches!(what, What::New(_));
    let view = cx.new(|cx| Dialog::new(what, window, cx));
    let its = view.downgrade();
    dialogs::show_unless(window, cx, title, px(500.), view.clone(), move |cx| {
        its.upgrade().is_some_and(|view| view.read(cx).stays())
    });
    let new = view.read(cx);
    let first = if is_new { &new.name } else { &new.password };
    window.focus(&first.focus_handle(cx), cx);
    view
}

impl Dialog {
    fn new(what: What, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(t!("Protected")));
        let (password, again) = (secret_box(window, cx), secret_box(window, cx));
        let card = cx.new(|cx| Card::new(why_winfsp(), cx));
        let mut subscriptions = vec![cx.subscribe(&card, |_, _, _: &Installed, cx| Self::look(cx))];
        for input in [&name, &password, &again] {
            subscriptions.push(
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.go(window, cx),
                    _ => {}
                }),
            );
        }
        Self::look(cx);
        Self {
            what,
            name,
            password,
            again,
            step: Step::Asking,
            error: None,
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

    /// Whether it can't be left now: the key is shown this once only.
    const fn stays(&self) -> bool {
        match &self.step {
            Step::Asking => false,
            Step::Making => true,
            Step::Made { kept, .. } => !*kept,
        }
    }

    /// Why this doesn't do yet, to be shown once something was typed.
    fn lacks(&self, cx: &App) -> Option<SharedString> {
        let (password, again) = (self.password.read(cx).value(), self.again.read(cx).value());
        if password.chars().count() < SHORTEST {
            return Some(t!("The password needs at least {count} characters.", count = SHORTEST));
        }
        (password != again).then(|| t!("The two passwords are not the same."))
    }

    /// The folder that is made. None while its name is none.
    fn folder(&self, cx: &App) -> Option<PathBuf> {
        match &self.what {
            What::New(parent) => {
                let name = self.name.read(cx).value().trim().to_string();
                let is_name = !name.is_empty()
                    && !name.ends_with('.')
                    && !name.contains(|c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c));
                is_name.then(|| parent.join(name))
            }
            What::Copy(original) => {
                // For translators: the name of a folder's copy that has a password. {name} is the folder's.
                let name = t!("{name} (protected)", name = name_of(original));
                Some(free_name(original.parent()?, name.as_ref().as_ref(), ""))
            }
        }
    }

    pub(crate) fn can(&self, cx: &App) -> bool {
        match &self.step {
            Step::Asking => !self.lacks_winfsp && self.lacks(cx).is_none() && self.folder(cx).is_some(),
            Step::Making => false,
            Step::Made { kept, .. } => *kept,
        }
    }

    pub(crate) fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can(cx) {
            return;
        }
        if matches!(self.step, Step::Made { .. }) {
            return self.finish(window, cx);
        }
        let Some(folder) = self.folder(cx) else { return };
        let password = Zeroizing::new(self.password.read(cx).value().to_string());
        let is_copy = matches!(self.what, What::Copy(_));
        let making = spawn_blocking({
            let folder = folder.clone();
            move || {
                // Not even an empty one is taken: it may be someone's.
                if folder.symlink_metadata().is_ok() {
                    return Err(Error::PlaceTaken(into_text(&folder)));
                }
                let made = Tree::make(&folder, &password, cost())?;
                let only = is_copy.then(|| made.tree.only_here()).transpose()?;
                Ok((made, only))
            }
        });
        self.step = Step::Making;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let made = making
                .await
                .unwrap_or_else(|error| Err(Error::Io(io::Error::other(error))));
            this.update_in(cx, |this, window, cx| {
                match made {
                    Ok((Made { tree, recovery }, only)) => {
                        for input in [&this.password, &this.again] {
                            input.update(cx, |input, cx| input.set_value("", window, cx));
                        }
                        this.step = Step::Made {
                            folder,
                            tree: Some(Box::new(tree)),
                            only,
                            recovery,
                            kept: false,
                        };
                    }
                    Err(error) => {
                        this.step = Step::Asking;
                        this.error = Some(words(&error));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Someone has kept the key: a new folder opens, an ordinary one is copied into it.
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Made { folder, tree, only, .. } = &mut self.step else {
            return;
        };
        let (folder, Some(tree), only) = (folder.clone(), tree.take(), only.take()) else {
            return;
        };
        window.close_dialog(cx);
        match self.what.clone() {
            What::Copy(original) => protect::start(original, folder, (*tree, only), window, cx),
            What::New(parent) => {
                explorer(cx, |e, cx| e.reload_folder(&into_text(parent), cx));
                let opening = open(folder.clone(), move || Ok(*tree), cx);
                cx.spawn_in(window, async move |_, cx| {
                    let opened = opening.await;
                    cx.update(|window, cx| match opened {
                        Ok(place) => enter(&place, None, cx),
                        Err(error) => {
                            let title = t!("Couldn't open “{name}”", name = name_of(&folder));
                            failed(title, &error, window, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// What is asked for first.
    fn questions(&self, cx: &Context<Self>) -> Div {
        let running = matches!(self.step, Step::Making);
        let boxed = |name: SharedString, input: &Entity<InputState>, is_secret: bool| {
            let mut input = Input::new(input).disabled(running).aria_label(name.clone());
            if is_secret {
                input = input.mask_toggle();
            }
            group(name, input, cx)
        };
        let name = matches!(self.what, What::New(_)).then(|| boxed(t!("Name"), &self.name, false));
        let about = match &self.what {
            What::New(_) => {
                t!("Files and their names are encrypted on the disk. The folder opens in GFiles with its password.")
            }
            What::Copy(_) => t!(
                "GFiles copies everything into a new folder beside this one, encrypted, and compares each file. Then it asks whether to delete the original. Tags, links and extra data streams don't come along."
            ),
        };
        // Only what is typed can be wrong.
        let typed = !self.again.read(cx).value().is_empty();
        let wrong = self.error.clone().or_else(|| self.lacks(cx).filter(|_| typed));
        col()
            .gap(px(12.))
            .child(note(about, cx))
            .children(self.lacks_winfsp.then(|| self.card.clone()))
            .children(name)
            .child(boxed(t!("Password"), &self.password, true))
            .child(boxed(t!("Password again"), &self.again, true))
            .children(wrong.map(|why| {
                div()
                    .id("fg-new-locked-wrong")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .child(warning_line(why, cx))
            }))
    }

    /// The recovery key, once.
    fn key(recovery: &Zeroizing<String>, kept: bool, cx: &mut Context<Self>) -> Div {
        let t = theme::tokens(cx).clone();
        let copied = recovery.clone();
        let copy = CopyButton::new(
            "fg-new-locked-copy",
            t!("Copy the recovery key"),
            t!("Couldn't copy the recovery key"),
            move |_| copied.to_string(),
        );
        let key = row_start()
            .gap(px(8.))
            .px(space(3.))
            .py(space(2.))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .child(
                div()
                    .id("fg-new-locked-key")
                    .role(Role::Label)
                    .aria_label(SharedString::from(recovery.to_string()))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .font_family(theme::mono_font(cx))
                    .child(recovery.to_string()),
            )
            .child(copy);
        col()
            .gap(px(12.))
            .child(div().child(t!(
                "This is the recovery key of the folder. It opens the folder when you have forgotten the password. GFiles shows it only now and keeps it nowhere."
            )))
            .child(key)
            .child(warning_line(
                t!("Without the password and without this key, nobody can open the folder again."),
                cx,
            ))
            .child(
                check_box("fg-new-locked-kept")
                    .label(t!("I have put the recovery key in a safe place"))
                    .checked(kept)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        if let Step::Made { kept, .. } = &mut this.step {
                            *kept = *on;
                        }
                        cx.notify();
                    })),
            )
    }

    #[cfg(test)]
    pub(crate) fn keep_key(&mut self) -> Option<String> {
        let Step::Made { kept, recovery, .. } = &mut self.step else {
            return None;
        };
        *kept = true;
        Some(recovery.to_string())
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can(cx);
        main_action(cx, can, Self::go);
        let running = matches!(self.step, Step::Making);
        let made = match &self.step {
            Step::Made { recovery, kept, .. } => Some((recovery.clone(), *kept)),
            _ => None,
        };
        let is_made = made.is_some();
        let body = match made {
            Some((recovery, kept)) => Self::key(&recovery, kept, cx),
            None => self.questions(cx),
        };
        let label = match (&self.what, is_made) {
            (What::New(_), true) => t!("Open the folder"),
            (What::Copy(_), true) => t!("Copy and encrypt"),
            (_, false) => t!("Continue"),
        };
        let go = Button::new("fg-new-locked-go")
            .primary()
            .label(label)
            .loading(running)
            .disabled(!can)
            .on_click(cx.listener(|this, _, window, cx| this.go(window, cx)));
        let cancel = (!is_made).then(|| cancel_button("fg-new-locked-cancel").disabled(running));
        col()
            .id("fg-new-locked")
            .role(Role::Group)
            .aria_label(t!("New folder with a password"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(body)
            .child(last_line(cancel.into_iter().chain([go])))
    }
}
