//! Giving a PDF a password, and taking it off.

use super::access::Access;
use super::{losses, name_of, start, stem_of};
use crate::parts::{group, note, warning_line};
use fg_pdf::{Facts, Task, Work};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;
use zeroize::Zeroizing;

/// Which of the two.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Lock,
    Unlock,
}

struct Password {
    way: Way,
    /// One.
    files: Vec<Entity<Access>>,
    focus: FocusHandle,
    boxes: [Entity<InputState>; 2],
    _typed: [Subscription; 2],
}

pub(in super::super) fn open_to_lock(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    open(Way::Lock, files, window, cx);
}

pub(in super::super) fn open_to_unlock(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    open(Way::Unlock, files, window, cx);
}

fn open(way: Way, files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let Some(name) = files.first().map(|file| name_of(file)) else {
        return;
    };
    let title = match way {
        Way::Lock => t!("Set a password for “{name}”", name = name),
        Way::Unlock => t!("Remove the password of “{name}”", name = name),
    };
    let view = cx.new(|cx| {
        let boxes = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx).masked(true)));
        let typed = [0, 1].map(|at| {
            cx.subscribe_in(
                &boxes[at],
                window,
                |this: &mut Password, _, event, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.go(window, cx),
                    _ => {}
                },
            )
        });
        let focus = cx.focus_handle();
        Password {
            way,
            files: Access::all(files, &focus, window, cx),
            focus,
            boxes,
            _typed: typed,
        }
    });
    let first = view.read(cx).boxes[0].clone();
    dialogs::show(window, cx, title, px(460.), view);
    if way == Way::Lock {
        window.focus(&first.focus_handle(cx), cx);
    }
}

impl Password {
    fn facts(&self, cx: &App) -> Option<Facts> {
        self.files.first()?.read(cx).facts()
    }

    fn typed(&self, cx: &App) -> [SharedString; 2] {
        [0, 1].map(|at| self.boxes[at].read(cx).value())
    }

    fn can(&self, cx: &App) -> bool {
        self.facts(cx).is_some_and(|facts| match self.way {
            Way::Lock => {
                let [first, again] = self.typed(cx);
                !first.is_empty() && first == again
            }
            Way::Unlock => facts.is_locked,
        })
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.files.first().map(|file| file.read(cx).source().clone());
        let Some(source) = source.filter(|_| self.can(cx)) else {
            return;
        };
        let (stem, shown) = (stem_of(&source.path), name_of(&source.path));
        let (work, name, doing) = match self.way {
            Way::Lock => {
                let [password, _] = self.typed(cx);
                (
                    Work::Lock(Zeroizing::new(password.to_string())),
                    // For translators: the name of the new PDF that is the PDF {name} with a password.
                    t!("{name} (locked)", name = stem),
                    t!("Setting the password of “{name}”", name = shown),
                )
            }
            Way::Unlock => (
                Work::Unlock,
                // For translators: the name of the new PDF that is the PDF {name} without its password.
                t!("{name} (unlocked)", name = stem),
                t!("Removing the password of “{name}”", name = shown),
            ),
        };
        let task = Task {
            sources: vec![source],
            work,
            names: vec![format!("{name}.pdf")],
        };
        window.close_dialog(cx);
        start(vec![task], &doing, window, cx);
    }

    /// Both boxes for the new password, and that they aren't the same.
    fn questions(&self, cx: &App) -> Div {
        let boxed = |name: SharedString, input: &Entity<InputState>| {
            group(name.clone(), Input::new(input).mask_toggle().aria_label(name), cx)
        };
        let [first, again] = self.typed(cx);
        let differ = !again.is_empty() && !first.starts_with(again.as_ref());
        col()
            .gap(px(12.))
            .child(boxed(t!("New password"), &self.boxes[0]))
            .child(boxed(t!("Password again"), &self.boxes[1]))
            .children(differ.then(|| warning_line(t!("The two passwords differ"), cx)))
    }
}

impl Render for Password {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.can(cx);
        main_action(cx, can, Self::go);
        let is_open = self.facts(cx).is_some_and(|facts| !facts.is_locked);
        let (about, go) = match self.way {
            Way::Lock => (
                t!(
                    "The new PDF is encrypted with AES-256 and opens only with this password. Nobody can recover it, so keep it well. The file without a password stays as it is."
                ),
                t!("Set password"),
            ),
            Way::Unlock if is_open => (t!("This PDF has no password."), t!("Remove password")),
            Way::Unlock => (
                t!("The new PDF opens without a password. The locked one stays as it is."),
                t!("Remove password"),
            ),
        };
        let asks: Vec<_> = self
            .files
            .iter()
            .filter_map(|file| Access::asks(file, false, cx))
            .collect();
        let lost = losses(&self.files, true, cx);
        col()
            .id("fg-pdf-password")
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(go.clone())
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(note(about, cx))
            .children(asks)
            .children((self.way == Way::Lock).then(|| self.questions(cx)))
            .children(lost)
            .child(last_line([
                cancel_button("fg-pdf-password-cancel"),
                Button::new("fg-pdf-password-go")
                    .primary()
                    .label(go)
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}
