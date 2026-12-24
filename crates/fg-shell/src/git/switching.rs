//! What becomes of changes that aren't committed when another branch is checked out
//! (`DynamicDialogFactory.GetFor_GitCheckoutConflicts`): they come along, they stay, or they are lost.

use super::{Act, do_it};
use fg_git::{Branch, Changes, Repo};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_views::dialogs::{self, Question, cancel_button, last_line, main_action};

struct Switching {
    /// How many files have changes.
    count: usize,
    repo: Repo,
    from: SharedString,
    to: Branch,
}

/// Asks before `to` is checked out in `repo`, where `from` is now and `count` files have changes.
pub(super) fn ask(count: usize, repo: Repo, from: SharedString, to: Branch, window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Switching { count, repo, from, to });
    dialogs::show(window, cx, t!("Switch branch"), px(440.), view);
}

impl Switching {
    fn go(&mut self, changes: Changes, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, act) = (self.repo.clone(), Act::CheckOut(self.to.clone(), changes));
        window.close_dialog(cx);
        if changes != Changes::Discard {
            return do_it(repo, act, window, cx);
        }
        dialogs::confirm(
            window,
            cx,
            t!("Discard changes"),
            t!(
                "Your changes in {files} are lost for good. Neither Undo nor Git brings them back.",
                files = plural(self.count, "file")
            ),
            t!("Discard"),
            Question::Danger,
            move |window, cx| do_it(repo.clone(), act.clone(), window, cx),
        );
    }
}

impl Render for Switching {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        main_action(cx, true, |this: &mut Self, window, cx| {
            this.go(Changes::Bring, window, cx);
        });
        let answer = |id: &'static str, label: SharedString, changes: Changes, cx: &mut Context<Self>| {
            Button::new(id)
                .label(label)
                .w_full()
                .on_click(cx.listener(move |this, _, window, cx| this.go(changes, window, cx)))
        };
        let bring = t!("Bring my changes to “{branch}”", branch = self.to.name);
        let leave = t!("Leave my changes on “{branch}”", branch = self.from);
        col()
            .id("fg-switching")
            .role(Role::Group)
            .aria_label(t!("Switch branch"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(t!(
                "You have changes on this branch that aren't committed, in {files}. What do you want to do with them?",
                files = plural(self.count, "file")
            ))
            .child(
                col()
                    .gap(px(8.))
                    .child(answer("git-bring", bring, Changes::Bring, cx).primary())
                    .child(answer("git-leave", leave, Changes::Leave, cx))
                    .child(answer("git-discard", t!("Discard my changes…"), Changes::Discard, cx)),
            )
            .child(last_line([cancel_button("git-cancel")]))
    }
}
