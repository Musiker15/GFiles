//! A PDF that a dialog works with: what it is, and its password if it needs one.

use super::name_of;
use crate::parts::{note, warning_line};
use fg_pdf::{Error, Facts, Source, Task, What};
use glint_core::actions::{Progress, Report};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::components::preview::pdf::{PdfEngine, WindowsPdf};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use zeroize::Zeroizing;

/// What does the work: `fg_pdf`, or a fake in tests.
pub(crate) trait Pdfs: Send + Sync {
    /// What a PDF is.
    ///
    /// # Errors
    ///
    /// When it can't be read, or needs a password that is missing or wrong.
    fn look(&self, source: &Source, stop: &AtomicBool) -> Result<Facts, Error>;
    /// Makes new ones.
    ///
    /// # Errors
    ///
    /// When it couldn't even begin, in words.
    fn make(&self, tasks: &[Task], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Result<Report, String>;
    /// What draws their pages.
    fn engine(&self) -> Arc<dyn PdfEngine>;
}

/// The real ones.
pub(crate) struct Real;

impl Pdfs for Real {
    fn look(&self, source: &Source, stop: &AtomicBool) -> Result<Facts, Error> {
        fg_pdf::look(source, stop)
    }

    fn make(&self, tasks: &[Task], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Result<Report, String> {
        fg_pdf::make(tasks, stop, progress).map_err(|error| error.to_string())
    }

    fn engine(&self) -> Arc<dyn PdfEngine> {
        Arc::new(WindowsPdf)
    }
}

/// What does the work here.
pub(crate) struct Uses(pub(crate) Arc<dyn Pdfs>);

impl Global for Uses {}

pub(super) fn pdfs(cx: &App) -> Arc<dyn Pdfs> {
    cx.try_global::<Uses>()
        .map_or_else(|| Arc::new(Real) as _, |uses| uses.0.clone())
}

enum State {
    Looking,
    /// Its password is needed, or another one.
    Asks(What),
    Failed(SharedString),
    Ready(Facts),
}

/// It.
pub(super) struct Access {
    source: Source,
    state: State,
    /// The box for its password, once it asks for one.
    secret: Option<Entity<InputState>>,
    /// Where the keyboard goes when the box does.
    after: FocusHandle,
    /// Ends the look under way.
    stop: Arc<AtomicBool>,
    typed: Option<Subscription>,
}

impl Drop for Access {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Access {
    /// One for each of `files`, which `view` draws again whenever something of them changes.
    /// The keyboard is on `after` once a password was right.
    pub(super) fn all<V: 'static>(
        files: Vec<PathBuf>,
        after: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> Vec<Entity<Self>> {
        let one = |file| {
            let one = cx.new(|cx| {
                let mut one = Self {
                    source: Source::new(file),
                    state: State::Looking,
                    secret: None,
                    after: after.clone(),
                    stop: Arc::default(),
                    typed: None,
                };
                one.look(window, cx);
                one
            });
            cx.observe(&one, |_, _, cx| cx.notify()).detach();
            one
        };
        files.into_iter().map(one).collect()
    }

    pub(super) fn source(&self) -> &Source {
        &self.source
    }

    /// What it is, once that is known.
    pub(super) fn facts(&self) -> Option<Facts> {
        match self.state {
            State::Ready(facts) => Some(facts),
            _ => None,
        }
    }

    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state = State::Looking;
        let (pdfs, source, stop) = (pdfs(cx), self.source.clone(), self.stop.clone());
        let looking = cx.background_spawn(async move { pdfs.look(&source, &stop) });
        cx.spawn_in(window, async move |this, cx| {
            let found = looking.await;
            this.update_in(cx, |this, window, cx| this.found(found, window, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    fn found(&mut self, found: Result<Facts, Error>, window: &mut Window, cx: &mut Context<Self>) {
        self.state = match found {
            Ok(facts) => {
                let box_goes = self.secret.take();
                if box_goes.is_some_and(|secret| secret.focus_handle(cx).is_focused(window)) {
                    window.focus(&self.after, cx);
                }
                State::Ready(facts)
            }
            Err(error) => match error.what() {
                Some(what @ (What::Password { .. } | What::Restricted)) => {
                    if self.secret.is_none() {
                        let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
                        self.typed = Some(
                            cx.subscribe_in(&secret, window, |this, _, event, window, cx| match event {
                                InputEvent::PressEnter { .. } => this.unlock(window, cx),
                                InputEvent::Change => cx.notify(),
                                _ => {}
                            }),
                        );
                        // Another of a list may ask too, and someone may type in it already.
                        let types = window.context_stack().iter().any(|context| context.contains("Input"));
                        if !types {
                            window.focus(&secret.focus_handle(cx), cx);
                        }
                        self.secret = Some(secret);
                    }
                    State::Asks(what)
                }
                _ => State::Failed(error.to_string().into()),
            },
        };
        cx.notify();
    }

    /// Tries what was typed.
    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.secret.as_ref().map(|secret| secret.read(cx).value());
        if let (Some(typed), State::Asks(_)) = (typed.filter(|typed| !typed.is_empty()), &self.state) {
            self.source.password = Some(Zeroizing::new(typed.to_string()));
            self.look(window, cx);
        }
    }

    /// What it says of itself in a list: its pages, or what is the matter.
    pub(super) fn line(&self) -> SharedString {
        match &self.state {
            State::Looking => t!("Loading…"),
            State::Asks(_) => t!("Needs its password"),
            State::Failed(why) => why.clone(),
            State::Ready(facts) => glint_model::format::plural(facts.pages, "page").into(),
        }
    }

    /// Whether nothing can be made of it.
    pub(super) fn has_failed(&self) -> bool {
        matches!(self.state, State::Failed(_))
    }

    /// What someone has to do or know before it can be used. `named` says which file it is about.
    pub(super) fn asks(entity: &Entity<Self>, named: bool, cx: &App) -> Option<AnyElement> {
        let this = entity.read(cx);
        let name = name_of(&this.source.path);
        let what = match &this.state {
            State::Ready(_) => return None,
            // The box stays while what was typed is tried.
            State::Looking if this.secret.is_some() => What::Password { wrong: false },
            State::Looking => return (!named).then(|| note(t!("Loading…"), cx).into_any_element()),
            State::Failed(why) => {
                let says = if named {
                    t!("“{name}”: {reason}", name = name, reason = why)
                } else {
                    why.clone()
                };
                let line = div()
                    .id(("fg-pdf-failed", entity.entity_id()))
                    .role(Role::Alert)
                    .aria_label(says.clone())
                    .test_support()
                    .child(warning_line(says, cx));
                return Some(line.into_any_element());
            }
            State::Asks(what) => *what,
        };
        let secret = this.secret.as_ref()?;
        let label = match what {
            What::Restricted if named => t!("Owner's password of “{name}”", name = name),
            What::Restricted => t!("Owner's password"),
            _ if named => t!("Password of “{name}”", name = name),
            _ => t!("Password"),
        };
        let why = match what {
            What::Restricted => Some(t!(
                "The PDF opens without it, but its author allows changes only with this password."
            )),
            What::Password { wrong: true } => Some(t!("The password is wrong")),
            _ => None,
        };
        let can = matches!(this.state, State::Asks(_)) && !secret.read(cx).value().is_empty();
        let its = entity.clone();
        let input = row_start()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(secret).mask_toggle().aria_label(label.clone())),
            )
            .child(
                Button::new(("fg-pdf-unlock", entity.entity_id()))
                    .label(t!("Unlock"))
                    .disabled(!can)
                    .on_click(move |_, window, cx| its.update(cx, |this, cx| this.unlock(window, cx))),
            );
        let group = crate::parts::group(label, input, cx).children(why.map(|why| {
            div()
                .id(("fg-pdf-wrong", entity.entity_id()))
                .role(Role::Alert)
                .aria_label(why.clone())
                .test_support()
                .child(warning_line(why, cx))
        }));
        Some(group.into_any_element())
    }
}
