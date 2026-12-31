//! Tests of the dialog that closes a program, with programs of their own: no real one is asked or ended.

use super::*;
use crate::testing::{by_id, click, frames, has_id, lock, notices, press, window};
use glint_core::held;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};

/// A program, and what was done to it.
struct Fake {
    windows: bool,
    ended: Cell<bool>,
    asked: Cell<usize>,
    /// Closes as soon as it is asked.
    obeys: bool,
    /// Windows doesn't end it.
    stays: bool,
}

impl Running for Fake {
    fn has_windows(&self) -> bool {
        self.windows
    }

    fn ask_to_close(&self) {
        self.asked.set(self.asked.get() + 1);
        self.ended.set(self.obeys);
    }

    fn has_ended(&self) -> bool {
        self.ended.get()
    }

    fn end(&self) -> Result<(), String> {
        if self.stays {
            return Err("Access is denied".into());
        }
        self.ended.set(true);
        Ok(())
    }
}

fn program() -> Fake {
    Fake {
        windows: true,
        ended: Cell::new(false),
        asked: Cell::new(0),
        obeys: false,
        stays: false,
    }
}

fn holder(name: &str, closes: bool) -> Holder {
    Holder {
        id: 7,
        started: 1,
        name: name.to_owned(),
        closes,
    }
}

/// A window whose files are held by `by`, until `program` has ended.
fn with(cx: &mut TestAppContext, program: Fake, by: Vec<Holder>) -> (VisualTestContext, Rc<Fake>) {
    let mut visual = window(cx);
    let program = Rc::new(program);
    let (runs, opens) = (program.clone(), program.clone());
    let programs = Programs {
        holders: Rc::new(move |_| {
            let by = if runs.ended.get() { Vec::new() } else { by.clone() };
            Box::pin(async move { Ok(by) })
        }),
        open: Rc::new(move |_| Some(opens.clone())),
    };
    visual.update(|_, cx| cx.set_global(programs));
    (visual, program)
}

/// Asks about `items` that Word has open, and gives what hears the answer.
fn ask_about(visual: &mut VisualTestContext, items: &[&str], others: bool) -> async_channel::Receiver<OnHeld> {
    let (answer, heard) = crate::explorer::HeldAnswer::new();
    let question = HeldAsk {
        held: held::Held {
            items: items.iter().map(PathBuf::from).collect(),
            by: vec![holder("Word", true), holder("Windows Explorer", false)],
        },
        others,
        answer,
    };
    visual.update(|window, cx| ask(&question, window, cx));
    drawn(visual);
    heard
}

/// Lets everything run that doesn't wait, and draws it.
fn drawn(visual: &mut VisualTestContext) {
    visual.run_until_parked();
    frames(visual);
}

fn says(visual: &mut VisualTestContext) -> String {
    by_id(visual, "held-says").label().unwrap_or_default().to_owned()
}

/// Lets `looks` looks at the program pass.
fn pass(visual: &mut VisualTestContext, looks: usize) {
    for _ in 0..looks {
        visual.executor().advance_clock(LOOK);
        visual.run_until_parked();
    }
    drawn(visual);
}

#[gpui_kit::test]
fn a_program_is_asked_to_close_and_what_waited_goes_on(cx: &mut TestAppContext) {
    let _guard = lock();
    let (mut visual, word) = with(cx, program(), Vec::new());
    let heard = ask_about(&mut visual, &["C:\\a\\Offer.docx"], false);
    assert_eq!(says(&mut visual), "“Offer.docx” is open in Word and Windows Explorer.");
    assert!(!has_id(&mut visual, "held-skip"), "there is nothing else to do");
    assert!(has_id(&mut visual, ("held-close", 0_usize)));
    assert!(!has_id(&mut visual, ("held-close", 1_usize)), "Explorer is only named");
    click(&mut visual, ("held-close", 0_usize));
    assert_eq!(word.asked.get(), 0, "it says first what happens");
    click(&mut visual, "held-close-now");
    assert_eq!(word.asked.get(), 1);
    assert_eq!(says(&mut visual), "Waiting for Word to close…");
    assert!(heard.is_empty());
    word.ended.set(true);
    pass(&mut visual, 1);
    assert!(!has_id(&mut visual, "held"), "the dialog is gone");
    assert_eq!(heard.try_recv(), Ok(OnHeld::Again));
}

#[gpui_kit::test]
fn a_program_that_goes_on_can_be_ended_after_a_while_and_only_by_a_click(cx: &mut TestAppContext) {
    let _guard = lock();
    let (mut visual, word) = with(cx, program(), Vec::new());
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    press(&mut visual, "enter");
    assert_eq!(word.asked.get(), 1, "Enter is the main button");
    pass(&mut visual, LOOKS - 1);
    assert!(!has_id(&mut visual, "held-end"));
    pass(&mut visual, 1);
    assert!(says(&mut visual).contains("isn't saved is lost"));
    press(&mut visual, "enter");
    pass(&mut visual, LOOKS);
    assert!(!word.ended.get(), "never by itself, nor with a key");
    assert!(heard.is_empty());
    click(&mut visual, "held-end");
    pass(&mut visual, 1);
    assert!(word.ended.get());
    assert_eq!(heard.try_recv(), Ok(OnHeld::Again));
}

#[gpui_kit::test]
fn one_without_a_window_isnt_waited_for_and_one_windows_keeps_is_said(cx: &mut TestAppContext) {
    let _guard = lock();
    let hidden = Fake {
        windows: false,
        stays: true,
        ..program()
    };
    let (mut visual, hidden) = with(cx, hidden, Vec::new());
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    assert!(
        says(&mut visual).starts_with("Word has no window"),
        "with what is lost, before anything is done"
    );
    assert!(!has_id(&mut visual, "held-close-now"));
    pass(&mut visual, 8);
    assert_eq!(hidden.asked.get(), 0);
    let before = notices(&mut visual);
    click(&mut visual, "held-end");
    pass(&mut visual, 1);
    assert_eq!(notices(&mut visual), before + 1, "Windows refused");
    assert!(has_id(&mut visual, "held-end") && heard.is_empty());
}

#[gpui_kit::test]
fn the_rest_can_be_done_and_leaving_does_nothing(cx: &mut TestAppContext) {
    let _guard = lock();
    let (mut visual, word) = with(cx, program(), Vec::new());
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx", "C:\\a\\b.docx"], true);
    assert_eq!(
        says(&mut visual),
        "2 items can't go because they are open in Word and Windows Explorer."
    );
    click(&mut visual, "held-skip");
    assert_eq!(heard.try_recv(), Ok(OnHeld::Skip));

    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    press(&mut visual, "enter");
    assert_eq!(heard.try_recv(), Ok(OnHeld::Again), "it was closed by hand");

    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    press(&mut visual, "escape");
    drawn(&mut visual);
    assert!(!has_id(&mut visual, "held"));
    assert_eq!(heard.try_recv(), Err(async_channel::TryRecvError::Closed));

    // Leaving while it is waited for: it was asked, and nothing goes on afterwards.
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-close-now");
    click(&mut visual, "held-cancel");
    word.ended.set(true);
    pass(&mut visual, 2);
    assert_eq!(heard.try_recv(), Err(async_channel::TryRecvError::Closed));
}

/// The program ends while the dialog, which was called off, still fades out.
#[gpui_kit::test]
fn nothing_goes_on_after_cancel_while_the_dialog_fades_out(cx: &mut TestAppContext) {
    let _guard = lock();
    let (mut visual, word) = with(cx, program(), Vec::new());
    visual.update(|_, cx| cx.set_reduce_motion(false));
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    pass(&mut visual, 1);
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-close-now");
    visual.update(|window, cx| {
        window.close_dialog(cx);
        word.ended.set(true);
    });
    visual.executor().advance_clock(LOOK);
    visual.run_until_parked();
    assert_ne!(heard.try_recv(), Ok(OnHeld::Again));
}

#[gpui_kit::test]
fn who_has_a_file_open_is_looked_up_again_after_one_closed(cx: &mut TestAppContext) {
    let _guard = lock();
    let obeys = Fake {
        obeys: true,
        ..program()
    };
    let (mut visual, word) = with(cx, obeys, vec![holder("Word", true)]);
    visual.update(|window, cx| who("C:\\a\\a.docx".into(), window, cx));
    drawn(&mut visual);
    assert_eq!(says(&mut visual), "“a.docx” is open in Word.");
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-close-now");
    pass(&mut visual, 1);
    assert_eq!(word.asked.get(), 1);
    assert!(says(&mut visual).starts_with("Windows names no program"));
    assert_eq!(by_id(&mut visual, "held-cancel").label(), Some("Close"));
}

#[gpui_kit::test]
fn what_a_program_stopped_is_done_again_once_it_closed(cx: &mut TestAppContext) {
    let _guard = lock();
    let obeys = Fake {
        obeys: true,
        ..program()
    };
    let (mut visual, _) = with(cx, obeys, vec![holder("Word", true)]);
    let done = Rc::new(RefCell::new(0));
    let counts = done.clone();
    visual.update(|window, cx| {
        let then = move |_: &mut Window, _: &mut App| *counts.borrow_mut() += 1;
        close_then("C:\\a\\a.docx".into(), then, window, cx);
    });
    drawn(&mut visual);
    click(&mut visual, ("held-close", 0_usize));
    assert_eq!(*done.borrow(), 0);
    click(&mut visual, "held-close-now");
    pass(&mut visual, 1);
    assert_eq!(*done.borrow(), 1);
    assert!(!has_id(&mut visual, "held"));
}

/// Another task asks something while a program is waited for.
#[gpui_kit::test]
fn a_program_that_ends_closes_its_own_dialog_only(cx: &mut TestAppContext) {
    let _guard = lock();
    let (mut visual, word) = with(cx, program(), Vec::new());
    let first = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-close-now");
    let second = ask_about(&mut visual, &["C:\\a\\b.docx"], false);
    word.ended.set(true);
    pass(&mut visual, 20);
    assert_eq!(first.try_recv(), Ok(OnHeld::Again));
    assert_eq!(
        second.try_recv(),
        Err(async_channel::TryRecvError::Empty),
        "the second question is still on screen"
    );
}

/// The button that ends a program comes to where others were, and a click meant for those does nothing.
#[gpui_kit::test]
fn a_program_is_ended_only_a_moment_after_the_warning(cx: &mut TestAppContext) {
    let _guard = lock();
    let hidden = Fake {
        windows: false,
        ..program()
    };
    let (mut visual, hidden) = with(cx, hidden, Vec::new());
    let heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-end");
    pass(&mut visual, 6);
    click(&mut visual, "held-end");
    assert!(!hidden.ended.get());
    pass(&mut visual, 1);
    click(&mut visual, "held-end");
    assert!(hidden.ended.get());
    pass(&mut visual, 1);
    assert_eq!(heard.try_recv(), Ok(OnHeld::Again));

    // One with a window, as the button comes after a while.
    let (mut visual, word) = with(cx, program(), Vec::new());
    let _heard = ask_about(&mut visual, &["C:\\a\\a.docx"], false);
    click(&mut visual, ("held-close", 0_usize));
    click(&mut visual, "held-close-now");
    pass(&mut visual, LOOKS);
    click(&mut visual, "held-end");
    assert!(!word.ended.get());
}
