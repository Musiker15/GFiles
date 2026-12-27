//! Making one PDF of several, in an order that can be changed.

use super::access::Access;
use super::{losses, name_of, start};
use crate::parts::{group, note, warning_line};
use fg_pdf::{Task, Work};
use fg_theme::{FilesPalette, palette};
use glint_core::actions::valid_name;
use glint_kit::kit::prelude::*;
use glint_kit::{t, theme};
use glint_model::format::plural;
use glint_views::dialogs::{self, cancel_button, last_line, main_action};
use std::path::PathBuf;

/// How tall the list gets.
const LIST: Pixels = px(300.);
/// How tall a line of it is.
const LINE: Pixels = px(36.);

struct Combine {
    files: Vec<Entity<Access>>,
    name: Entity<InputState>,
    /// The line the keys are on.
    at: usize,
    /// Where what is dragged would go: before the line of this number.
    gap: Option<usize>,
    list: FocusHandle,
    _typed: Subscription,
}

/// A file that is dragged to another place.
#[derive(Clone)]
struct Dragged {
    from: usize,
    name: SharedString,
}

impl Render for Dragged {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .bg(p.window)
            .text_size(theme::size::SM)
            .child(self.name.clone())
    }
}

pub(in super::super) fn open(files: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    let title = t!("Combine {files}", files = plural(files.len(), "PDF"));
    let view = cx.new(|cx| {
        // For translators: the name of the new PDF that several were combined into.
        let name = cx.new(|cx| InputState::new(window, cx).default_value(t!("Combined")));
        let typed = cx.subscribe_in(&name, window, |this: &mut Combine, _, event, window, cx| match event {
            InputEvent::Change => cx.notify(),
            InputEvent::PressEnter { .. } => this.go(window, cx),
            _ => {}
        });
        let list = cx.focus_handle();
        Combine {
            files: Access::all(files, &list, window, cx),
            name,
            at: 0,
            gap: None,
            list,
            _typed: typed,
        }
    });
    let list = view.read(cx).list.clone();
    dialogs::show(window, cx, title, px(560.), view);
    window.focus(&list, cx);
}

/// `name` as that of a PDF.
fn file_name(name: &str) -> String {
    let name = name.trim();
    let has = name
        .rsplit_once('.')
        .is_some_and(|(_, ending)| ending.eq_ignore_ascii_case("pdf"));
    if has { name.into() } else { format!("{name}.pdf") }
}

impl Combine {
    fn named(&self, cx: &App) -> Option<String> {
        let typed = self.name.read(cx).value();
        let name = file_name(&typed);
        (!typed.trim().is_empty() && valid_name(&name, false)).then_some(name)
    }

    fn can(&self, cx: &App) -> bool {
        self.files.len() > 1
            && self.files.iter().all(|file| file.read(cx).facts().is_some())
            && self.named(cx).is_some()
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.named(cx).filter(|_| self.can(cx)) else {
            return;
        };
        let doing = t!("Combining {files}", files = plural(self.files.len(), "PDF"));
        let task = Task {
            sources: self.files.iter().map(|file| file.read(cx).source().clone()).collect(),
            work: Work::Combine,
            names: vec![name],
        };
        window.close_dialog(cx);
        start(vec![task], &doing, window, cx);
    }

    /// Puts the file at `from` before the one at `gap`.
    fn put(&mut self, from: usize, gap: usize, cx: &mut Context<Self>) {
        if from >= self.files.len() {
            return;
        }
        let file = self.files.remove(from);
        let to = if gap > from { gap - 1 } else { gap }.min(self.files.len());
        self.files.insert(to, file);
        self.at = to;
        cx.notify();
    }

    fn remove(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.files.len() > 2 && at < self.files.len() {
            self.files.remove(at);
            self.at = self.at.min(self.files.len() - 1);
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (at, last) = (self.at, self.files.len() - 1);
        match (event.keystroke.key.as_str(), event.keystroke.modifiers.alt) {
            ("up", true) if at > 0 => self.put(at, at - 1, cx),
            ("down", true) if at < last => self.put(at, at + 2, cx),
            ("up", false) => self.at = at.saturating_sub(1),
            ("down", false) => self.at = (at + 1).min(last),
            ("delete", false) => self.remove(at, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn line(&self, at: usize, is_lit: bool, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let file = self.files[at].read(cx);
        let name: SharedString = name_of(&file.source().path).into();
        let says = file.line();
        let hover = p.subtle_secondary;
        let last = at + 1 == self.files.len();
        let gap = |line: Div| line.absolute().left_0().right_0().h(px(2.)).bg(p.accent);
        let button = |id: &'static str, sign: IconName, says: SharedString, off: bool| {
            Button::new((id, at))
                .ghost()
                .xsmall()
                .icon(sign)
                .accessibility_label(says.clone())
                .tooltip(says)
                .tab_stop(false)
                .disabled(off)
        };
        let dragged = Dragged {
            from: at,
            name: name.clone(),
        };
        row_start()
            .id(("fg-pdf-file", at))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(format!("{name}, {says}")))
            .aria_selected(self.at == at)
            .relative()
            .h(LINE)
            .w_full()
            .flex_none()
            .px(px(8.))
            .gap(px(8.))
            .rounded(px(4.))
            .border_1()
            .border_color(if is_lit { p.accent } else { transparent_black() })
            .hover(move |style| style.bg(hover))
            .child(
                icon(IconName::GripVertical)
                    .size(px(16.))
                    .flex_none()
                    .text_color(p.text_secondary),
            )
            .child(div().flex_1().min_w_0().truncate().text_start().child(name))
            .child(
                div()
                    .flex_none()
                    .max_w(px(180.))
                    .truncate()
                    .text_size(theme::size::XS)
                    .text_color(p.text_secondary)
                    .child(says),
            )
            .child(
                button("fg-pdf-up", IconName::ArrowUp, t!("Move up"), at == 0)
                    .on_click(cx.listener(move |this, _, _, cx| this.put(at, at.saturating_sub(1), cx))),
            )
            .child(
                button("fg-pdf-down", IconName::ArrowDown, t!("Move down"), last)
                    .on_click(cx.listener(move |this, _, _, cx| this.put(at, at + 2, cx))),
            )
            .child(
                button("fg-pdf-remove", IconName::X, t!("Leave out"), self.files.len() < 3)
                    .on_click(cx.listener(move |this, _, _, cx| this.remove(at, cx))),
            )
            .when(self.gap == Some(at), |line| line.child(gap(div()).top_0()))
            .when(last && self.gap == Some(at + 1), |line| {
                line.child(gap(div()).bottom_0())
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<Dragged>, _, cx| {
                let over = event.event.position;
                if event.bounds.contains(&over) {
                    let gap = Some(if over.y < event.bounds.center().y { at } else { at + 1 });
                    if this.gap != gap {
                        this.gap = gap;
                        cx.notify();
                    }
                }
            }))
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                if let Some(gap) = this.gap.take() {
                    this.put(dragged.from, gap, cx);
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.list, cx);
                this.at = at.min(this.files.len() - 1);
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }
}

impl Render for Combine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !cx.has_active_drag() {
            self.gap = None;
        }
        let can = self.can(cx);
        main_action(cx, can, Self::go);
        let p = palette(cx);
        let keys = self.list.is_focused(window);
        let lines: Vec<_> = (0..self.files.len())
            .map(|at| self.line(at, keys && self.at == at, &p, cx))
            .collect();
        let order = t!("In this order");
        let list = col()
            .id("fg-pdf-files")
            .role(Role::ListBox)
            .aria_label(order.clone())
            .aria_description(t!("Alt+Up and Alt+Down move a file, Delete leaves it out"))
            .track_focus(&self.list)
            .on_key_down(cx.listener(Self::key))
            .test_support()
            .max_h(LIST)
            .overflow_y_scroll()
            .rounded(px(4.))
            .border_1()
            .border_color(p.card_stroke)
            .children(lines);
        let asks: Vec<_> = self
            .files
            .iter()
            .filter_map(|file| Access::asks(file, true, cx))
            .collect();
        let warnings = losses(&self.files, false, cx);
        let name = t!("Name");
        let is_wrong = !self.name.read(cx).value().trim().is_empty() && self.named(cx).is_none();
        col()
            .id("fg-pdf-combine")
            .role(Role::Group)
            .aria_label(t!("Combine"))
            .test_support()
            .gap(px(12.))
            .text_size(theme::size::SM)
            .text_start()
            .child(group(order, list, cx))
            .children(asks)
            .child(group(name.clone(), Input::new(&self.name).aria_label(name), cx))
            .children(is_wrong.then(|| warning_line(t!("A file can't have this name"), cx)))
            .children(warnings)
            .child(note(
                t!("Bookmarks and forms are kept. Each file gets a bookmark with its name, and the files stay as they are."),
                cx,
            ))
            .child(last_line([
                cancel_button("fg-pdf-combine-cancel"),
                Button::new("fg-pdf-combine-go")
                    .primary()
                    .label(t!("Combine"))
                    .disabled(!can)
                    .on_click(cx.listener(|this, _, window, cx| this.go(window, cx))),
            ]))
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn a_name_gets_its_ending_once() {
        let names = [
            ("Report", "Report.pdf"),
            (" a.PDF ", "a.PDF"),
            ("v1.2", "v1.2.pdf"),
            ("pdf", "pdf.pdf"),
        ];
        for (typed, name) in names {
            assert_eq!(file_name(typed), name);
        }
    }
}
