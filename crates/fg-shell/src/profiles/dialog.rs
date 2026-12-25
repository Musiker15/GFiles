//! The dialog with all profiles: opens one, gives it another name, deletes it, and makes a new one.

use super::list::LONGEST;
use super::{List, Refused, beside, change, delete, first, make, read, switch};
use crate::parts::{group, note, warning_line};
use fg_views::check_box;
use glint_core::profile;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, Question};

/// It.
pub(crate) struct Dialog {
    pub(crate) list: List,
    /// What a new one is called.
    pub(crate) name: Entity<InputState>,
    /// A new one begins with the settings of this window's.
    pub(crate) takes_settings: bool,
    /// The one that gets another name now, and the box for it.
    renaming: Option<(Option<String>, Entity<InputState>)>,
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

/// Shows it, with the keyboard in the box for a `new` one or on the list.
pub(super) fn show(new: bool, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Dialog::new(window, cx));
    if new {
        let name = view.read(cx).name.focus_handle(cx);
        dialogs::show(window, cx, t!("Profiles"), px(480.), view);
        window.focus(&name, cx);
    } else {
        dialogs::show(window, cx, t!("Profiles"), px(480.), view);
    }
}

/// Why `refused` in words.
fn words(refused: Refused) -> SharedString {
    match refused {
        Refused::Empty => t!("A profile needs a name."),
        Refused::Taken => t!("There is a profile with this name already."),
    }
}

impl Dialog {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t!("For example Work")));
        let typed = cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                this.error = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.create(window, cx),
            _ => {}
        });
        let (list, error) = match read(cx) {
            Ok(list) => (list, None),
            Err(error) => (List::default(), Some(error.to_string().into())),
        };
        Self {
            list,
            name,
            takes_settings: true,
            renaming: None,
            error,
            _subscriptions: vec![typed],
        }
    }

    /// Makes the new one and opens it beside this window.
    pub(crate) fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().to_string();
        let name = match self.list.checked(&typed, None, &first()) {
            Ok(name) => name,
            Err(refused) => return self.says(words(refused), cx),
        };
        match make(name, self.takes_settings, cx) {
            Ok(id) => {
                window.close_dialog(cx);
                beside(Some(&id), cx);
            }
            Err(error) => self.says(error.to_string().into(), cx),
        }
    }

    fn says(&mut self, error: SharedString, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    /// Puts a box with the name of the profile `id` in its row.
    pub(crate) fn rename(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.list.name(id.as_deref(), &first());
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let typed = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| match event {
            InputEvent::Change => {
                this.error = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.renamed(cx),
            _ => {}
        });
        self._subscriptions.push(typed);
        input.update(cx, |input, cx| input.focus(window, cx));
        self.renaming = Some((id, input));
        self.error = None;
        cx.notify();
    }

    /// Takes the name in that box.
    pub(crate) fn renamed(&mut self, cx: &mut Context<Self>) {
        let Some((id, input)) = &self.renaming else { return };
        let (id, typed) = (id.clone(), input.read(cx).value().to_string());
        let name = match self.list.checked(&typed, Some(id.as_deref()), &first()) {
            Ok(name) => name,
            Err(refused) => return self.says(words(refused), cx),
        };
        let changed = change(cx, |list| match &id {
            None => list.first = Some(name),
            Some(id) => {
                if let Some(one) = list.profiles.iter_mut().find(|one| one.id == *id) {
                    one.name = name;
                }
            }
        });
        match changed {
            Ok(list) => {
                self.list = list;
                self.renaming = None;
                cx.notify();
            }
            Err(error) => self.says(error.to_string().into(), cx),
        }
    }

    /// Deletes the profile `id`, asked first.
    fn ask_to_delete(id: String, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let says = t!(
            "The settings, tabs, pinned folders and connections of “{name}” are deleted for good. Your files and their tags stay.",
            name = name
        );
        dialogs::confirm(
            window,
            cx,
            t!("Delete the profile?"),
            says,
            t!("Delete the profile"),
            Question::Danger,
            move |_, cx| {
                let done = delete(&id, cx);
                this.update(cx, |this, cx| {
                    match done.and_then(|()| read(cx)) {
                        Ok(list) => this.list = list,
                        Err(error) => this.error = Some(error.to_string().into()),
                    }
                    cx.notify();
                })
                .ok();
            },
        );
    }

    /// The row of the profile `id`, number `at`.
    fn row(&self, at: usize, id: Option<String>, name: String, cx: &Context<Self>) -> AnyElement {
        let here = id.as_deref() == profile::id();
        if let Some((_, input)) = self.renaming.as_ref().filter(|(one, _)| *one == id) {
            let input = Input::new(input).small().aria_label(t!("Name of the profile"));
            return row_start()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().child(input))
                .child(
                    Button::new("fg-profile-renamed")
                        .small()
                        .label(t!("Save"))
                        .on_click(cx.listener(|this, _, _, cx| this.renamed(cx))),
                )
                .into_any_element();
        }
        let (opens, renames, deletes) = (id.clone(), id.clone(), id);
        let gone = name.clone();
        let sign = if here { IconName::Check } else { IconName::User };
        let button = |key: &'static str, sign: IconName, says: SharedString| {
            Button::new((key, at))
                .ghost()
                .small()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
        };
        row_start()
            .h(px(32.))
            .gap(px(6.))
            .child(icon(sign).size_4().flex_none())
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .children((!here).then(|| {
                Button::new(("fg-profile-open", at))
                    .small()
                    .label(t!("Open"))
                    .accessibility_label(t!("Open “{name}”", name = name))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        switch(opens.clone(), window, cx);
                    })
            }))
            .child(
                button("fg-profile-rename", IconName::PenLine, t!("Rename “{name}”", name = name))
                    .on_click(cx.listener(move |this, _, window, cx| this.rename(renames.clone(), window, cx))),
            )
            .children(deletes.filter(|_| !here).map(|id| {
                button("fg-profile-delete", IconName::Trash, t!("Delete “{name}”", name = name)).on_click(cx.listener(
                    move |_, _, window, cx| Self::ask_to_delete(id.clone(), &gone, window, cx),
                ))
            }))
            .into_any_element()
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let all = self.list.all(&first()).into_iter().enumerate();
        let rows: Vec<AnyElement> = all.map(|(at, (id, name))| self.row(at, id, name, cx)).collect();
        let typed = !self.name.read(cx).value().trim().is_empty();
        let takes = check_box::with_label(
            "fg-profile-takes",
            t!("Begin with the settings of this profile"),
            self.takes_settings,
            cx.listener(|this, on: &bool, _, cx| {
                this.takes_settings = *on;
                cx.notify();
            }),
            cx,
        );
        let t = theme::tokens(cx);
        let border = t.border;
        col()
            .id("fg-profiles")
            .role(Role::Group)
            .aria_label(t!("Profiles"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(note(
                t!("Each profile has its own settings, tabs, pinned folders, tags and connections, and a window of its own. Win+E and folders from other programs open in the one you used last."),
                cx,
            ))
            .child(
                col()
                    .id("fg-profiles-list")
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .gap(px(2.))
                    .children(rows),
            )
            .children(self.error.clone().map(|why| {
                div()
                    .id("fg-profiles-wrong")
                    .role(Role::Alert)
                    .aria_label(why.clone())
                    .test_support()
                    .child(warning_line(why, cx))
            }))
            .child(div().h(px(1.)).bg(border))
            .child(group(
                t!("New profile"),
                row_start()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.name).aria_label(t!("Name of the new profile"))),
                    )
                    .child(
                        Button::new("fg-profile-create")
                            .primary()
                            .label(t!("Create"))
                            .disabled(!typed)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
                cx,
            ))
            .child(takes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_is_cut_and_not_refused() {
        let name = "a".repeat(LONGEST + 5);
        assert_eq!(List::default().checked(&name, None, "Standard"), Ok("a".repeat(LONGEST)));
    }
}
