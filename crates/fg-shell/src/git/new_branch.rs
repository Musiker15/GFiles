//! The dialog that makes a branch (`Dialogs/AddBranchDialog.xaml`).

use super::hub::{hub, off_the_window};
use super::{Act, do_it};
use fg_git::{Repo, is_branch_name};
use fg_views::check_box::check_box;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use gpui_kit::component::searchable_list::SearchableVec;

struct NewBranch {
    repo: Repo,
    name: Entity<InputState>,
    /// Where it can begin.
    from: Entity<SelectState<SearchableVec<SharedString>>>,
    /// The names that are taken.
    taken: Vec<String>,
    check_out: bool,
    _reading: Task<()>,
    _typed: Subscription,
}

/// Opens it for `repo`, where `here` is checked out: a branch begins there unless another is chosen.
pub(super) fn open(repo: Repo, here: SharedString, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| NewBranch::new(repo, here, window, cx));
    let name = view.read(cx).name.clone();
    dialogs::show(window, cx, t!("New branch"), px(420.), view);
    name.update(cx, |name, cx| name.focus(window, cx));
}

impl NewBranch {
    fn new(repo: Repo, here: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Enter a name")));
        let typed = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => this.make(window, cx),
            _ => cx.notify(),
        });
        let first = SearchableVec::new(vec![here.clone()]);
        let from = cx.new(|cx| SelectState::new(first, Some(IndexPath::default()), window, cx).searchable(true));
        let (backend, of) = (hub(cx).read(cx).backend(), repo.clone());
        let asking = off_the_window(move || backend.branches(&of).unwrap_or_default(), cx);
        let reading = cx.spawn_in(window, async move |this, cx| {
            let branches = asking.await.unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                let here_ones = branches.iter().filter(|branch| !branch.remote);
                this.taken = here_ones.map(|branch| branch.name.to_lowercase()).collect();
                let others = branches.into_iter().map(|branch| SharedString::from(branch.name));
                let others = others.filter(|name| *name != here).collect::<Vec<_>>();
                let all = SearchableVec::new([vec![here], others].concat());
                this.from.update(cx, |from, cx| {
                    let chosen = from.selected_value().cloned();
                    from.set_items(all, window, cx);
                    if let Some(chosen) = chosen {
                        from.set_selected_value(&chosen, window, cx);
                    }
                });
                cx.notify();
            })
            .ok();
        });
        Self {
            repo,
            name,
            from,
            taken: Vec::new(),
            check_out: true,
            _reading: reading,
            _typed: typed,
        }
    }

    /// The name that is typed. Git takes no spaces, and Files writes a dash for each.
    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().replace(' ', "-")
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if !is_branch_name(&name) || self.taken.contains(&name.to_lowercase()) {
            return;
        }
        let from = self.from.read(cx).selected_value().map(ToString::to_string);
        let act = Act::NewBranch {
            name,
            from: from.unwrap_or_else(|| "HEAD".into()),
            check_out: self.check_out,
        };
        let repo = self.repo.clone();
        window.close_dialog(cx);
        do_it(repo, act, window, cx);
    }
}

impl Render for NewBranch {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let name = self.typed(cx);
        let taken = self.taken.contains(&name.to_lowercase());
        let good = is_branch_name(&name);
        let can = good && !taken;
        main_action(cx, can, Self::make);
        let says = if name.is_empty() || can {
            None
        } else if taken {
            Some(t!("There is a branch of this name already."))
        } else {
            Some(t!("A branch can't be called that."))
        };
        let caption = |text: SharedString| {
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(text)
        };
        col()
            .id("fg-new-branch")
            .role(Role::Group)
            .aria_label(t!("New branch"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                col()
                    .gap(px(4.))
                    .child(caption(t!("Name")))
                    .child(Input::new(&self.name).aria_label(t!("Name"))),
            )
            .children(says.map(|says| {
                div()
                    .id("fg-new-branch-says")
                    .role(Role::Alert)
                    .aria_label(says.clone())
                    .test_support()
                    .text_color(t.destructive)
                    .child(says)
            }))
            .child(
                col()
                    .gap(px(4.))
                    .child(caption(t!("Based on")))
                    .child(Select::new(&self.from).accessibility_label(t!("Based on"))),
            )
            .child(
                check_box("fg-new-branch-go")
                    .label(t!("Switch to the new branch"))
                    .checked(self.check_out)
                    .on_click(cx.listener(|this, on: &bool, _, cx| {
                        this.check_out = *on;
                        cx.notify();
                    })),
            )
            .child(last_line([
                cancel_button("fg-new-branch-cancel"),
                Button::new("fg-new-branch-make")
                    .primary()
                    .label(t!("Create"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.make(window, cx))),
            ]))
    }
}
