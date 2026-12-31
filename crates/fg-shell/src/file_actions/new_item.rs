//! The dialog that makes anything new in the folder shown: a folder, a file of a kind Windows' New menu has, a shortcut.

use super::{FileAction, run};
use glint_core::newmenu::NewKind;
use glint_explorer::explorer::{self, Explorer, NewItem};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};

/// Something new.
#[derive(Clone)]
enum What {
    Folder,
    Text,
    Shortcut,
    Database,
    Kind(NewKind),
}

struct NewItemDialog {
    all: Vec<(What, SharedString)>,
    search: Entity<InputState>,
    /// The line the keys are at, among those that are listed.
    at: usize,
    _typed: Subscription,
}

pub(super) fn open(window: &mut Window, cx: &mut App) {
    let kinds = explorer::explorer(cx).update(cx, Explorer::new_kinds);
    let view = cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search")));
        let typed = cx.subscribe_in(
            &search,
            window,
            |this: &mut NewItemDialog, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.at = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.choose(None, window, cx),
                _ => {}
            },
        );
        let first = [
            (What::Folder, t!("Folder")),
            (What::Text, t!("Text document")),
            (What::Shortcut, t!("Shortcut")),
            (What::Database, t!("SQLite database")),
        ];
        let kinds = kinds
            .iter()
            .map(|kind| (What::Kind(kind.clone()), SharedString::from(kind.name.clone())));
        NewItemDialog {
            all: first.into_iter().chain(kinds).collect(),
            search,
            at: 0,
            _typed: typed,
        }
    });
    dialogs::show(window, cx, t!("New item"), px(420.), view.clone());
    let search = view.read(cx).search.clone();
    search.update(cx, |search, cx| search.focus(window, cx));
}

impl NewItemDialog {
    /// What fits the words typed.
    fn listed(&self, cx: &App) -> Vec<(What, SharedString)> {
        let typed = self.search.read(cx).value().to_lowercase();
        let has = |label: &SharedString| typed.split_whitespace().all(|word| label.to_lowercase().contains(word));
        self.all.iter().filter(|(_, label)| has(label)).cloned().collect()
    }

    /// Makes the one at line `at`, or at the one the keys are at.
    fn choose(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((what, _)) = self.listed(cx).into_iter().nth(at.unwrap_or(self.at)) else {
            return;
        };
        window.close_dialog(cx);
        // Once the dialog has given the keyboard back.
        window.defer(cx, move |window, cx| {
            let explorer = explorer::explorer(cx);
            match what {
                What::Shortcut => run(FileAction::NewShortcut, window, cx),
                What::Database => run(FileAction::NewDatabase, window, cx),
                What::Folder => explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx).detach()),
                What::Text => explorer.update(cx, |e, cx| e.new_item(NewItem::File, cx).detach()),
                What::Kind(kind) => explorer.update(cx, |e, cx| e.new_of_kind(kind, cx).detach()),
            }
        });
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let last = self.listed(cx).len().saturating_sub(1);
        self.at = match event.keystroke.key.as_str() {
            "up" => self.at.saturating_sub(1),
            "down" => (self.at + 1).min(last),
            _ => return,
        };
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for NewItemDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let listed = self.listed(cx);
        main_action(cx, !listed.is_empty(), |this, window, cx| this.choose(None, window, cx));
        let none = listed.is_empty();
        let lines = listed.into_iter().enumerate().map(|(at, (what, label))| {
            let sign = match &what {
                What::Folder => IconName::FolderPlus,
                What::Text => IconName::FileText,
                What::Shortcut => IconName::Link,
                What::Database => IconName::Database,
                What::Kind(_) => IconName::FilePlus,
            };
            let on = at == self.at;
            let hover = t.accent;
            row_start()
                .id(("fg-new-item-line", at))
                .role(Role::ListBoxOption)
                .aria_label(label.clone())
                .aria_selected(on)
                .test_support()
                .h(px(32.))
                .px(px(8.))
                .gap(px(10.))
                .rounded(theme::size::RADIUS_SM)
                .when(on, |line| line.bg(t.accent))
                .hover(move |style| style.bg(hover))
                .child(icon(sign).size_4().text_color(t.muted_foreground))
                .child(div().min_w_0().truncate().child(label))
                .on_click(cx.listener(move |this, _, window, cx| this.choose(Some(at), window, cx)))
        });
        let lines: Vec<_> = lines.collect();
        col()
            .id("fg-new-item")
            .role(Role::Group)
            .aria_label(t!("New item"))
            .test_support()
            // The arrows go through the list while the box has the keyboard.
            .capture_key_down(cx.listener(Self::key))
            .gap(px(8.))
            .text_size(theme::size::SM)
            .text_start()
            .child(
                Input::new(&self.search)
                    .prefix(icon(IconName::Search).size_4())
                    .aria_label(t!("Search")),
            )
            .child(
                col()
                    .id("fg-new-item-list")
                    .role(Role::ListBox)
                    .aria_label(t!("New item"))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(lines)
                    .when(none, |list| {
                        list.child(
                            div()
                                .p(px(8.))
                                .text_color(t.muted_foreground)
                                .child(t!("Nothing has that in its name")),
                        )
                    }),
            )
            .child(last_line([cancel_button("fg-new-item-cancel")]))
    }
}
