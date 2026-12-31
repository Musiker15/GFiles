//! Which programs have a file open, and closing them: asked before items go that a program keeps ([`ask`]), after a batch
//! rename that one stopped ([`close_then`]), and just to know ([`who`]).
//!
//! A program is asked as the X on its window does, so it can save first. One that still runs after a while can be ended,
//! which has a warning of its own and never happens by itself.

use crate::explorer::{Fut, HeldAsk, OnHeld};
use crate::kit::prelude::*;
use crate::{dialogs, i18n, t, theme};
use glint_core::held::{Holder, holders};
use glint_core::host::async_runtime::spawn_blocking;
use glint_model::format::plural;
use glint_model::paths::{base_name, into_text};
use glint_win::program::Program;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// How often a program that was asked to close is looked at, and how many looks it has before it can be ended.
const LOOK: Duration = Duration::from_millis(100);
const LOOKS: usize = 100;

/// A program that runs.
pub trait Running {
    /// Whether it has a window on screen, which can be asked to close.
    fn has_windows(&self) -> bool;
    /// Asks its windows to close, as the X on them does.
    fn ask_to_close(&self);
    /// Whether it has ended.
    fn has_ended(&self) -> bool;
    /// Ends it at once.
    ///
    /// # Errors
    ///
    /// Why Windows doesn't.
    fn end(&self) -> Result<(), String>;
}

impl Running for Program {
    fn has_windows(&self) -> bool {
        self.has_windows()
    }

    fn ask_to_close(&self) {
        // One that waits for a dialog came to the front with it.
        let _ = self.ask_to_close();
    }

    fn has_ended(&self) -> bool {
        self.has_ended(Duration::ZERO)
    }

    fn end(&self) -> Result<(), String> {
        self.end().map_err(|error| error.to_string())
    }
}

/// Finds the programs that have some files open.
type Finds = dyn Fn(Vec<PathBuf>) -> Fut<Result<Vec<Holder>, String>>;
/// Gets hold of one of them.
type Opens = dyn Fn(&Holder) -> Option<Rc<dyn Running>>;

/// What gives the programs that have files open: those of this PC, unless a test puts in its own.
#[derive(Clone)]
pub struct Programs {
    /// The programs that have the files at these paths open.
    pub holders: Rc<Finds>,
    /// The program, if it still runs and may be closed.
    pub open: Rc<Opens>,
}

impl Global for Programs {}

impl Programs {
    fn of_this_pc() -> Self {
        Self {
            holders: Rc::new(|paths| {
                let looking = spawn_blocking(move || holders(&paths).map_err(|error| error.to_string()));
                Box::pin(async move { looking.await.map_err(|error| error.to_string())? })
            }),
            open: Rc::new(|holder| Some(Rc::new(holder.program()?))),
        }
    }

    fn now(cx: &App) -> Self {
        cx.try_global::<Self>().cloned().unwrap_or_else(Self::of_this_pc)
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the dialog is for.
enum For {
    /// Items that are to go wait for the answer.
    Task { ask: HeldAsk },
    /// Something was stopped by a program, and is done again once that is closed.
    Again { then: Then },
    /// To know who it is.
    Knowing,
}

/// How far it is.
enum Step {
    /// Windows is asked.
    Looking,
    /// Windows doesn't say.
    Unknown(String),
    /// The programs are listed.
    List,
    /// Whether to close this one.
    Ask(Holder),
    /// It was asked to close, and may be ended after a while.
    Waiting {
        holder: Holder,
        program: Rc<dyn Running>,
        late: bool,
        /// Looks at it until it has ended.
        _looking: Task<()>,
    },
}

/// The dialog.
pub struct Held {
    paths: Vec<PathBuf>,
    by: Vec<Holder>,
    why: For,
    step: Step,
    programs: Programs,
}

/// Asks what to do about items that a program has open.
pub fn ask(ask: &HeldAsk, window: &mut Window, cx: &mut App) {
    let (paths, by) = (ask.held.items.clone(), ask.held.by.clone());
    let why = For::Task { ask: ask.clone() };
    open(paths, by, why, Step::List, window, cx);
}

/// Shows which programs have the item at `path` open, and does `then` once one of them is closed.
pub fn close_then(path: PathBuf, then: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let why = For::Again { then: Rc::new(then) };
    let view = open(vec![path], Vec::new(), why, Step::Looking, window, cx);
    view.update(cx, |this, cx| this.look(window, cx));
}

/// Shows which programs have the item at `path` open, or something in it.
pub fn who(path: PathBuf, window: &mut Window, cx: &mut App) {
    let view = open(vec![path], Vec::new(), For::Knowing, Step::Looking, window, cx);
    view.update(cx, |this, cx| this.look(window, cx));
}

fn open(paths: Vec<PathBuf>, by: Vec<Holder>, why: For, step: Step, window: &mut Window, cx: &mut App) -> Entity<Held> {
    let title = match &why {
        For::Knowing => t!("Who has “{name}” open?", name = name_of(paths.first())),
        For::Task { .. } | For::Again { .. } => t!("A program has it open"),
    };
    let programs = Programs::now(cx);
    let view = cx.new(|_| Held {
        paths,
        by,
        why,
        step,
        programs,
    });
    dialogs::show(window, cx, title, px(460.), view.clone());
    view
}

fn name_of(path: Option<&PathBuf>) -> String {
    let path = path.map(|path| into_text(path.as_os_str())).unwrap_or_default();
    base_name(&path).to_owned()
}

impl Held {
    /// Asks Windows which programs they are.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Looking;
        let looking = (self.programs.holders)(self.paths.clone());
        cx.spawn_in(window, async move |this, cx| {
            let found = looking.await;
            this.update(cx, |this, cx| {
                this.step = match found {
                    Ok(by) => {
                        this.by = by;
                        Step::List
                    }
                    Err(why) => Step::Unknown(why),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks `holder` to close, and waits for it.
    fn close(&mut self, holder: Holder, window: &mut Window, cx: &mut Context<Self>) {
        let Some(program) = (self.programs.open)(&holder) else {
            // It has ended meanwhile.
            return self.freed(window, cx);
        };
        let late = !program.has_windows();
        if !late {
            program.ask_to_close();
        }
        let watched = program.clone();
        let looking = cx.spawn_in(window, async move |this, cx| {
            let mut looks = 0;
            while !watched.has_ended() {
                cx.background_executor().timer(LOOK).await;
                looks += 1;
                if looks == LOOKS {
                    let told = this.update(cx, |this, cx| {
                        if let Step::Waiting { late, .. } = &mut this.step {
                            *late = true;
                        }
                        cx.notify();
                    });
                    if told.is_err() {
                        return;
                    }
                }
            }
            this.update_in(cx, Self::freed).ok();
        });
        self.step = Step::Waiting {
            holder,
            program,
            late,
            _looking: looking,
        };
        cx.notify();
    }

    /// A program has ended: goes on with what waits for that.
    fn freed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.why {
            For::Task { ask } => {
                ask.answer.say(OnHeld::Again);
                window.close_dialog(cx);
            }
            For::Again { then } => {
                let then = then.clone();
                window.close_dialog(cx);
                window.defer(cx, move |window, cx| then(window, cx));
            }
            For::Knowing => self.look(window, cx),
        }
    }

    /// Ends the program that didn't close.
    fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Waiting { holder, program, .. } = &self.step else {
            return;
        };
        if let Err(why) = program.end() {
            let title = t!("{program} couldn't be ended", program = holder.name);
            window.push_notification(Notification::error(why).title(title), cx);
        }
    }

    /// Looks again, or has what waits look again.
    fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.why {
            For::Task { .. } | For::Again { .. } => self.freed(window, cx),
            For::Knowing => self.look(window, cx),
        }
    }

    fn skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let For::Task { ask } = &self.why {
            ask.answer.say(OnHeld::Skip);
        }
        window.close_dialog(cx);
    }

    fn ask_about(&mut self, holder: Holder, cx: &mut Context<Self>) {
        self.step = Step::Ask(holder);
        cx.notify();
    }

    /// What the dialog says now.
    fn says(&self) -> SharedString {
        match &self.step {
            Step::Looking => t!("Asking Windows…"),
            Step::Unknown(why) => t!("Windows doesn't say who has it open: {reason}", reason = why),
            Step::List if self.by.is_empty() => t!("No program has it open."),
            Step::List => {
                let apps: Vec<String> = self.by.iter().map(|holder| holder.name.clone()).collect();
                let apps = i18n::list(&apps);
                match self.paths.as_slice() {
                    [one] => t!("“{name}” is open in {apps}.", name = name_of(Some(one)), apps = apps),
                    many => t!(
                        "{items} can't go because they are open in {apps}.",
                        items = plural(many.len(), "item"),
                        apps = apps
                    ),
                }
            }
            Step::Ask(holder) => t!(
                "{program} is asked to close, as with the X on its window. If something in it isn't saved, it asks you \
                 about that.",
                program = holder.name
            ),
            Step::Waiting {
                holder, late: false, ..
            } => t!("Waiting for {program} to close…", program = holder.name),
            Step::Waiting { holder, program, .. } if program.has_windows() => t!(
                "{program} is still running. It may be asking you something in its window. If you end it by force, \
                 everything in it that isn't saved is lost.",
                program = holder.name
            ),
            Step::Waiting { holder, .. } => t!(
                "{program} has no window that could be closed. If you end it by force, everything in it that isn't \
                 saved is lost.",
                program = holder.name
            ),
        }
    }

    /// A line for each program, with its button.
    fn list(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<Div> {
        if !matches!(self.step, Step::List) || self.by.is_empty() {
            return None;
        }
        let lines = self.by.iter().enumerate().map(|(at, holder)| {
            let end = if holder.closes {
                let holder = holder.clone();
                Button::new(("held-close", at))
                    .label(t!("Close program…"))
                    .aria_label(t!("Close {program}…", program = holder.name))
                    .on_click(cx.listener(move |this, _, _, cx| this.ask_about(holder.clone(), cx)))
                    .into_any_element()
            } else {
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!("Can't be closed from here"))
                    .into_any_element()
            };
            row_start()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().truncate().child(isolate(holder.name.clone())))
                .child(end)
        });
        Some(col().gap(px(6.)).children(lines.collect::<Vec<_>>()))
    }

    /// The buttons at the end, the main one last.
    fn buttons(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let cancel = dialogs::cancel_button("held-cancel");
        let again = || {
            Button::new("held-again")
                .label(t!("Try again"))
                .on_click(cx.listener(|this, _, window, cx| this.again(window, cx)))
        };
        match &self.step {
            Step::Looking | Step::Waiting { late: false, .. } => vec![cancel],
            Step::Unknown(_) | Step::List => {
                let knowing = matches!(self.why, For::Knowing);
                let mut buttons = vec![if knowing { cancel.label(t!("Close")) } else { cancel }];
                if matches!(&self.why, For::Task { ask } if ask.others) {
                    let label = if self.paths.len() == 1 {
                        t!("Skip it")
                    } else {
                        t!("Skip them")
                    };
                    let skip = Button::new("held-skip").label(label);
                    buttons.push(skip.on_click(cx.listener(|this, _, window, cx| this.skip(window, cx))));
                }
                buttons.push(if knowing { again() } else { again().primary() });
                buttons
            }
            Step::Ask(holder) => {
                let label = t!("Close {program}", program = holder.name);
                let holder = holder.clone();
                let close = Button::new("held-close-now").primary().label(label);
                vec![
                    cancel,
                    close.on_click(cx.listener(move |this, _, window, cx| this.close(holder.clone(), window, cx))),
                ]
            }
            Step::Waiting { .. } => vec![
                cancel,
                Button::new("held-end")
                    .danger()
                    .label(t!("End by force"))
                    .on_click(cx.listener(|this, _, window, cx| this.end(window, cx))),
            ],
        }
    }
}

impl Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        match &self.step {
            Step::List | Step::Unknown(_) => dialogs::main_action(cx, true, Self::again),
            Step::Ask(holder) => {
                let holder = holder.clone();
                dialogs::main_action(cx, true, move |this: &mut Self, window, cx| {
                    this.close(holder.clone(), window, cx);
                });
            }
            // Ending a program takes a click of its own.
            Step::Looking | Step::Waiting { .. } => dialogs::no_main(cx),
        }
        let waits = matches!(self.step, Step::Looking | Step::Waiting { late: false, .. });
        let says = self.says();
        col()
            .id("held")
            .role(Role::Group)
            .aria_label(says.clone())
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                row_start()
                    .gap(px(8.))
                    .children(waits.then(|| Spinner::new().xsmall()))
                    .child(div().flex_1().min_w_0().child(says)),
            )
            .children(self.list(&t, cx))
            .child(dialogs::last_line(self.buttons(cx)))
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
