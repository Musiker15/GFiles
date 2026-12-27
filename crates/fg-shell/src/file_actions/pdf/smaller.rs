//! Making PDFs take less room.

use super::access::Access;
use super::{losses, name_of, start, stem_of};
use crate::parts::{group, note};
use fg_pdf::{Level, Task, Work};
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_views::dialogs::action_run::{Choice, Choices};
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;

struct Smaller {
    files: Vec<Entity<Access>>,
    level: Level,
    focus: FocusHandle,
}

pub(in super::super) fn open(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let title = match files.as_slice() {
        [one] => t!("Make “{name}” smaller", name = name_of(one)),
        many => t!("Make {files} smaller", files = plural(many.len(), "file")),
    };
    let view = cx.new(|cx| {
        let focus = cx.focus_handle();
        Smaller {
            files: Access::all(files, &focus, window, cx),
            level: Level::Screen,
            focus,
        }
    });
    dialogs::show(window, cx, title, px(520.), view);
}

impl Smaller {
    /// Those it can work with. One that is broken doesn't keep the others from it.
    fn ready(&self, cx: &App) -> Option<Vec<&Entity<Access>>> {
        let left: Vec<_> = self.files.iter().filter(|file| !file.read(cx).has_failed()).collect();
        let all = left.iter().all(|file| file.read(cx).facts().is_some());
        (all && !left.is_empty()).then_some(left)
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = self.ready(cx) else { return };
        let task = |file: &Entity<Access>| {
            let source = file.read(cx).source().clone();
            // For translators: the name of the new PDF that is a smaller one of the PDF {name}.
            let name = t!("{name} (smaller)", name = stem_of(&source.path));
            Task {
                sources: vec![source],
                work: Work::Smaller(self.level),
                names: vec![format!("{name}.pdf")],
            }
        };
        let tasks: Vec<Task> = files.into_iter().map(task).collect();
        let doing = match tasks.as_slice() {
            [one] => {
                let name = one
                    .sources
                    .first()
                    .map(|source| name_of(&source.path))
                    .unwrap_or_default();
                t!("Making “{name}” smaller", name = name)
            }
            many => t!("Making {files} smaller", files = plural(many.len(), "file")),
        };
        window.close_dialog(cx);
        start(tasks, &doing, window, cx);
    }
}

impl Render for Smaller {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can = self.ready(cx).is_some();
        main_action(cx, can, Self::go);
        let levels = vec![
            Choice::new(Level::Lossless, t!("Without loss")).hint(t!("Everything stays exactly as it is")),
            Choice::new(Level::Screen, t!("For the screen")).hint(t!("Pictures with up to 150 dots per inch")),
            Choice::new(Level::Smallest, t!("As small as possible")).hint(t!("Pictures with up to 96 dots per inch")),
        ];
        let label = t!("How small");
        let levels = Choices::new("fg-pdf-level", label.clone(), self.level)
            .options(levels)
            .columns(1)
            .on_pick(cx.listener(|this, level, _, cx| {
                this.level = *level;
                cx.notify();
            }));
        let named = self.files.len() > 1;
        let asks: Vec<_> = self
            .files
            .iter()
            .filter_map(|file| Access::asks(file, named, cx))
            .collect();
        let lost = losses(&self.files, true, cx);
        col()
            .id("fg-pdf-smaller")
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label(t!("Make smaller"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(group(label, levels, cx))
            .children(asks)
            .children(lost)
            .child(note(
                t!("The new file goes beside the old one, which stays as it is. If it wouldn't be smaller, there is none."),
                cx,
            ))
            .child(last_line([
                cancel_button("fg-pdf-smaller-cancel"),
                Button::new("fg-pdf-smaller-go")
                    .primary()
                    .label(t!("Make smaller"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}
