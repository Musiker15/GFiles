//! The window that stands in for another program's Open, Save As or folder dialog (`--file-dialog`, see
//! `glint_explorer::platform::file_dialog`), after `glint-ui/src/startup/dialog.rs` and `workspace/dialog.rs`: Files' window
//! with the program's name in place of the tabs and Glint's strip at its foot, over the program that asks.
//!
//! The dialog stays invisible behind the window. When this process ends without telling it anything, the first GFiles
//! shows it again. So each way to end tells the dialog first, off the window's thread, as each call waits for the
//! program that asks. What was started in the window and still runs keeps it until that is done.

use crate::actions::explorer;
use crate::window::FilesWindow;
use crate::{settings_tab, show_soon};
use fg_views::closing;
use fg_views::properties::when_saved;
use glint_core::file_dialog::{Asked, Dialog, Heard, Said, follow};
use glint_explorer::explorer::LaunchTarget;
use glint_explorer::platform::file_dialog::{self, Read};
use glint_explorer::platform::launch;
use glint_explorer::{core_bridge, persistence, state};
use glint_kit::kit::prelude::*;
use glint_kit::theme;
use glint_model::location::Location;
use glint_views::components::answer_bar::{AnswerBar, AnswerBarEvent, Asking, Done};
use glint_views::components::menus;
use glint_win::window::{Hwnd, Show};
use std::rc::Rc;
use std::time::Duration;

/// How long the dialog is left to take the keys that were typed into it before the window was up.
const TYPED_SETTLE: Duration = Duration::from_millis(60);

/// The section of the settings that the strip's menu opens.
const SETTINGS: &str = "file-dialogs";

/// How far the end has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The window answers the dialog.
    Up,
    /// The dialog is done with, and the window stays until what was started in it is done.
    Waits,
    /// This process ends once the dialog was told how it ends.
    Over,
}

/// The window that answers the dialog, as far as it has come.
pub(crate) struct Standing {
    pub(crate) stage: Stage,
    strip: WeakEntity<AnswerBar>,
    hwnd: Option<Hwnd>,
    /// The window was shown.
    pub(crate) shown: bool,
    /// The dialog was told how it ends.
    pub(crate) told: bool,
}

impl Global for Standing {}

impl Standing {
    pub(crate) fn new(strip: WeakEntity<AnswerBar>, hwnd: Option<Hwnd>) -> Self {
        Self {
            stage: Stage::Up,
            strip,
            hwnd,
            shown: false,
            told: false,
        }
    }
}

/// Takes what a program asks for, where this process answers a dialog. False when the dialog has gone, or says too
/// little to be answered: then there is nothing to open.
pub fn read_dialog(cx: &mut App) -> bool {
    match file_dialog::read() {
        Read::NoDialog => {}
        Read::Asked(asked) => take(*asked, cx),
        Read::Gone => return false,
    }
    true
}

fn take(asked: Asked, cx: &mut App) {
    file_dialog::answer(cx, asked);
    // The strip stands at the window's foot, where the notices are in every other window.
    theme::set_notices_at(cx, theme::NoticesAt::Head);
    // As in the last one. This process writes no settings, and the first one keeps what it is told at the end.
    let preview = persistence::app(cx).is_some_and(|app| app.file_dialogs.preview);
    state::update(cx, |settings| settings.preview.show_preview_pane = preview);
}

/// Whether this process answers a program's dialog.
#[must_use]
pub fn answers_a_dialog(cx: &App) -> bool {
    file_dialog::is_one(cx)
}

/// What the window has of its own for the dialog.
pub(crate) struct Answers {
    /// The strip at the foot, with the name, the kinds and the buttons.
    pub(crate) strip: Entity<AnswerBar>,
    /// The program and its dialog's title.
    pub(crate) asking: Entity<Asking>,
    _subscriptions: [Subscription; 2],
}

impl Answers {
    /// The parts for the dialog that this window answers. `None` in every other window.
    pub(crate) fn new(window: &mut Window, cx: &mut Context<FilesWindow>) -> Option<Self> {
        let asked = file_dialog::asked(cx)?.clone();
        let asking = cx.new(|cx| Asking::new(&asked, window, cx));
        let strip = cx.new(|cx| AnswerBar::new(asked, window, cx));
        let subscriptions = [
            cx.subscribe_in(&strip, window, FilesWindow::on_strip),
            Self::take_the_buttons_key(&strip, window, cx),
        ];
        Some(Self {
            strip,
            asking,
            _subscriptions: subscriptions,
        })
    }

    /// Alt with the underlined letter of the dialog's main button presses it, as in Windows' dialog. The letter is the
    /// program's, in its language, so it can be one that a key of GFiles' has too: here the button comes first.
    fn take_the_buttons_key(strip: &Entity<AnswerBar>, window: &Window, cx: &mut Context<FilesWindow>) -> Subscription {
        let (strip, own) = (strip.downgrade(), window.window_handle());
        cx.intercept_keystrokes(move |event, window, cx| {
            // A question or a menu over the window has the keys.
            if window.window_handle() != own || window.has_active_dialog(cx) || menus::showing(cx) {
                return;
            }
            let Some(strip) = strip.upgrade() else { return };
            if strip.update(cx, |strip, cx| strip.takes_key(&event.keystroke, window, cx)) {
                cx.stop_propagation();
            }
        })
    }
}

impl FilesWindow {
    fn on_strip(&mut self, _: &Entity<AnswerBar>, event: &AnswerBarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            // Down from the name box: onto the first item, when none is selected.
            AnswerBarEvent::FocusFiles => {
                explorer(cx, |e, cx| {
                    let first = e
                        .active_tab()
                        .filter(|tab| tab.selection.is_empty())
                        .and_then(|tab| tab.rows.get(0))
                        .map(|entry| entry.path.clone());
                    if let Some(first) = first {
                        e.select_only(Some(&first), cx);
                    }
                });
                self.focus_files(window, cx);
            }
            AnswerBarEvent::Settings => settings_tab::open(Some(SETTINGS), window, cx),
            AnswerBarEvent::Done(done) => finish(done.clone(), cx),
        }
    }

    /// The keyboard at the start: in the name box of a dialog, which takes a name at once, and else in the files.
    pub(crate) fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_name(window, cx) {
            self.focus_files(window, cx);
        }
    }

    /// Gives the keyboard to the dialog's name box. False in a window that answers no dialog, as with the next two.
    pub(crate) fn focus_name(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(answers) = &self.answers else { return false };
        answers.strip.update(cx, |strip, cx| strip.focus_name(window, cx));
        true
    }

    /// Escape with nothing left to back out of: from a question back to the name, and else nothing is chosen.
    pub(crate) fn give_up_dialog(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(answers) = &self.answers else { return false };
        answers.strip.update(cx, |strip, cx| strip.give_up(window, cx));
        true
    }

    /// Closes the dialog without an answer.
    pub(crate) fn cancel_dialog(&self, cx: &mut App) -> bool {
        let Some(answers) = &self.answers else { return false };
        answers.strip.update(cx, AnswerBar::cancel);
        true
    }
}

/// Puts the window over the program and asks for its first folder. The window is shown once that is there, or after a
/// moment whatever is in it. The task is done once the folder is there.
pub(crate) fn begin(view: &Entity<FilesWindow>, hwnd: Option<Hwnd>, cx: &mut App) -> Task<()> {
    let (Some(asked), Some(answers)) = (file_dialog::asked(cx).cloned(), &view.read(cx).answers) else {
        return Task::ready(());
    };
    let Some(window) = hwnd else {
        // Nobody would see it. The dialog is Windows' again once this process has ended.
        cx.quit();
        return Task::ready(());
    };
    let strip = answers.strip.downgrade();
    cx.set_global(Standing::new(strip, hwnd));
    let size = persistence::app(cx).and_then(|app| app.file_dialogs.size);
    core_bridge::post_to_ui(move || file_dialog::place(window, asked.window, size));
    hear(asked.window, cx);
    let first = file_dialog::first_folder(cx).map(|path| LaunchTarget { path, select: None });
    let mut listed = Task::ready(());
    explorer(cx, |e, cx| listed = e.init_explorer(first.into_iter().collect(), cx));
    let (tell, shown) = async_channel::bounded::<()>(1);
    // The one place that hears it ends with the process.
    let show: Rc<dyn Fn()> = Rc::new(move || {
        tell.try_send(()).ok();
    });
    cx.spawn(async move |cx| {
        if shown.recv().await.is_ok() {
            cx.update(appear);
        }
    })
    .detach();
    show_soon(listed, show, cx)
}

fn is_up(cx: &App) -> bool {
    cx.try_global::<Standing>()
        .is_some_and(|standing| standing.stage == Stage::Up)
}

/// Whether the window comes forward with the dialog. Before it was shown it stays hidden: the dialog is in front from the
/// start, which is how it was found.
pub(crate) fn comes_forward(cx: &App) -> bool {
    is_up(cx) && cx.global::<Standing>().shown
}

fn bring_forward(cx: &App) {
    let Some(hwnd) = cx.try_global::<Standing>().and_then(|standing| standing.hwnd) else {
        return;
    };
    core_bridge::post_to_ui(move || {
        launch::bring_forward(hwnd);
    });
}

/// Shows the window over the program, with the keyboard. The dialog is told, and what was typed into it before the window
/// was up goes in the name box.
pub(crate) fn appear(cx: &mut App) {
    if !is_up(cx) || cx.global::<Standing>().shown {
        return;
    }
    cx.global_mut::<Standing>().shown = true;
    glint_core::startup::mark("window shown");
    bring_forward(cx);
    let Some(dialog) = file_dialog::asked(cx).map(|asked| asked.dialog.clone()) else {
        return;
    };
    cx.spawn(async move |cx| {
        let told = dialog.clone();
        cx.background_spawn(async move { told.say(&Said::Shown) }).await;
        cx.background_executor().timer(TYPED_SETTLE).await;
        let Some(stands) = cx.background_spawn(async move { dialog.stands() }).await else {
            return;
        };
        cx.update(|cx| {
            let strip = cx.global::<Standing>().strip.upgrade();
            let (Some(window), Some(strip)) = (cx.windows().first().copied(), strip) else {
                return;
            };
            window
                .update(cx, |_, window, cx| {
                    strip.update(cx, |strip, cx| strip.typed_before(&stands.name, window, cx));
                })
                .ok();
        });
    })
    .detach();
}

/// Hears what becomes of `dialog`: the window ends when it has gone, and comes forward when the dialog or its program is
/// brought to the front.
fn hear(dialog: Hwnd, cx: &mut App) {
    let (tell, heard) = async_channel::unbounded();
    follow(dialog, move |what| {
        // Nobody listens any more only once the process ends.
        tell.try_send(what).ok();
    });
    cx.spawn(async move |cx| {
        while let Ok(what) = heard.recv().await {
            cx.update(|cx| match what {
                Heard::InFront if comes_forward(cx) => bring_forward(cx),
                Heard::InFront => {}
                Heard::Gone => {
                    let strip = cx.global::<Standing>().strip.upgrade();
                    let done = strip.map_or(Done::Cancelled, |strip| strip.read(cx).ended());
                    finish(done, cx);
                }
            });
        }
    })
    .detach();
}

/// Ends the dialog as `done` says, once, and then this process. The window goes out of sight at once, unless something
/// that was started in it still runs: then it stays until that is done, and says so.
pub(crate) fn finish(done: Done, cx: &mut App) {
    if !is_up(cx) {
        return;
    }
    let Some(dialog) = file_dialog::asked(cx).map(|asked| asked.dialog.clone()) else {
        return;
    };
    let size = cx.global::<Standing>().hwnd.and_then(file_dialog::size);
    let preview = state::settings(cx).preview.show_preview_pane;
    cx.spawn(async move |cx| {
        cx.background_spawn(async move { tell(&*dialog, &done, size, preview) })
            .await;
        cx.update(told);
    })
    .detach();
    if !closing::working(cx) {
        return over(cx);
    }
    cx.global_mut::<Standing>().stage = Stage::Waits;
    if let Some(strip) = cx.global::<Standing>().strip.upgrade() {
        strip.update(cx, AnswerBar::wait_to_close);
    }
    closing::once_idle(cx, over);
}

/// Tells `dialog` how it ends, and the first GFiles what to remember of it: `size` is the window's at 100 %, and `preview`
/// whether it showed the info pane.
pub(crate) fn tell(dialog: &dyn Dialog, done: &Done, size: Option<(u32, u32)>, preview: bool) {
    match done {
        Done::Answered { folder } => {
            if let Some(folder) = folder {
                dialog.say(&Said::Answered {
                    folder: Location::from_path(folder.clone()),
                });
            }
        }
        Done::Cancelled => {
            dialog.cancel();
            // It asks something first, or its program is busy. Nobody would see it behind a window that has gone.
            if dialog.stands().is_some() {
                dialog.leave();
            }
        }
        Done::Left { always } => {
            dialog.leave();
            if *always {
                dialog.say(&Said::LeaveProgram);
            }
        }
    }
    if let Some((width, height)) = size {
        dialog.say(&Said::Closes { width, height, preview });
    }
}

/// The dialog was told how it ends.
fn told(cx: &mut App) {
    let standing = cx.global_mut::<Standing>();
    standing.told = true;
    match (standing.stage, standing.hwnd) {
        (Stage::Over, _) => quit(cx),
        // The dialog it belonged to has gone. It is a window of its own now, behind the program that has the keyboard
        // again, with a button in the taskbar that shows how far the work is.
        (Stage::Waits, Some(hwnd)) => core_bridge::post_to_ui(move || {
            hwnd.show(Show::Hidden);
            hwnd.set_owner(None);
            hwnd.show(Show::Behind);
        }),
        (Stage::Waits | Stage::Up, _) => {}
    }
}

/// This process ends: at once when the dialog was told how it ends, and else as soon as it was.
fn over(cx: &mut App) {
    let standing = cx.global_mut::<Standing>();
    if standing.stage == Stage::Over {
        return;
    }
    standing.stage = Stage::Over;
    let told = standing.told;
    if let Some(hwnd) = standing.hwnd {
        core_bridge::post_to_ui(move || {
            hwnd.show(Show::Hidden);
        });
    }
    if told {
        quit(cx);
    }
}

/// What a properties window is writing is written to its end.
fn quit(cx: &mut App) {
    when_saved(cx, |cx| cx.quit());
}

/// Whether `window` may close, where it answers a dialog: never by itself, as the dialog hears of it first. Once the
/// dialog is done with and the window waits for its work, that is asked about. `None` where it answers none.
pub(crate) fn may_close(window: &mut Window, cx: &mut App) -> Option<bool> {
    match cx.try_global::<Standing>()?.stage {
        Stage::Up => finish(Done::Cancelled, cx),
        Stage::Waits => {
            if closing::may_close_or(window, cx, |_, cx| over(cx)) {
                over(cx);
            }
        }
        Stage::Over => {}
    }
    Some(false)
}
