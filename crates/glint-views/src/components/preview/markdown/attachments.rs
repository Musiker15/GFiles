//! The files sent along with a mail, over its text. A press opens one, and it can be dragged out. Either way that is a copy,
//! which is taken out of the mail once someone has pressed on it.

use super::MarkdownPreview;
use crate::components::file_list::pointer::start_drag;
use crate::components::preview::foot::word;
use crate::components::preview::sources::{Unread, sources};
use crate::components::preview::trouble::Trouble;
use crate::explorer::{ArchiveNotice, ExplorerEvent, try_explorer};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, DragEnd, Offer};
use crate::{t, theme};
use glint_core::doctext::Attachment;
use glint_model::disguise::disguise;
use glint_model::format::format_size;
use gpui_kit::Task;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// So many files have a button. The others are only counted: nobody looks for one among more.
const MOST_SHOWN: usize = 50;
/// How far the pointer moves with the button down on a file before that is dragged out, in pixels.
const DRAG_AFTER: f32 = 6.;

/// The copy of a file, once it has been made.
#[derive(Clone)]
struct Copied {
    path: Rc<OnceCell<Result<PathBuf, Trouble>>>,
    /// Closed when that is there.
    made: async_channel::Receiver<()>,
}

/// The files of one mail.
#[derive(Default)]
pub(super) struct Attachments {
    /// The mail's own file.
    holder: Option<Arc<Path>>,
    all: Arc<[Attachment]>,
    /// The copies that were asked for, by the files' places.
    copies: HashMap<usize, Copied>,
    /// The file that is pressed, and where.
    pressed: Option<(usize, Point<Pixels>)>,
}

impl Attachments {
    pub(super) fn new(holder: Option<Arc<Path>>, all: Arc<[Attachment]>) -> Self {
        Self {
            holder,
            all,
            ..Self::default()
        }
    }

    /// The copy of the file at `at`, which is made if there is none yet.
    fn copy(&mut self, at: usize, cx: &mut App) -> Option<Copied> {
        if let Some(copy) = self.copies.get(&at) {
            return Some(copy.clone());
        }
        let copying = (sources(cx).attachment)(self.holder.as_deref()?, self.all.get(at)?);
        let (making, made) = async_channel::bounded(1);
        let path = Rc::new(OnceCell::new());
        let copied = path.clone();
        cx.spawn(async move |_| {
            let copy = copying.await.map_err(|error: Unread| Trouble::from(&error));
            copied.set(copy).ok();
            drop(making);
        })
        .detach();
        let copy = Copied { path, made };
        self.copies.insert(at, copy.clone());
        Some(copy)
    }
}

impl MarkdownPreview {
    fn attachments(&mut self) -> &mut Attachments {
        &mut self.shown.attachments
    }

    /// Has the file at `at` copied out of the mail. Gives the copy, or says why there is none.
    fn copied(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Task<Option<PathBuf>> {
        let name = self.attachments().all.get(at).map(|one| one.name.clone());
        let (Some(name), Some(copy)) = (name, self.attachments().copy(at, cx)) else {
            return Task::ready(None);
        };
        cx.spawn_in(window, async move |this, cx| {
            // Nothing is ever sent.
            copy.made.recv().await.ok();
            let trouble = match copy.path.get()? {
                Ok(path) => return Some(path.clone()),
                Err(trouble) => trouble.clone(),
            };
            this.update_in(cx, |this, window, cx| {
                // It is tried again the next time.
                this.attachments().copies.remove(&at);
                let title = t!("Couldn't open “{name}”", name = name);
                window.push_notification(Notification::error(trouble.why()).title(title), cx);
            })
            .ok();
            None
        })
    }

    fn open_attachment(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.attachments().pressed = None;
        let copied = self.copied(at, window, cx);
        cx.spawn(async move |_, cx| {
            let Some(path) = copied.await else { return };
            cx.update(|cx| {
                if let Some(explorer) = try_explorer(cx) {
                    explorer.update(cx, |explorer, cx| explorer.open_file(&path, None, cx).detach());
                }
            });
        })
        .detach();
    }

    /// The pointer moved. Far enough from where it was pressed on a file, that is dragged out.
    fn attachment_moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((at, from)) = self.attachments().pressed else {
            return;
        };
        let way = event.position - from;
        if event.pressed_button != Some(MouseButton::Left) {
            self.attachments().pressed = None;
        } else if f32::from(way.x).hypot(f32::from(way.y)) >= DRAG_AFTER {
            self.attachments().pressed = None;
            let copied = self.copied(at, window, cx);
            window
                .spawn(cx, async move |cx| {
                    let Some(path) = copied.await else { return };
                    // Where it is dropped it is that folder's own file, so it is another one than is opened here.
                    let Ok(leaving) = cx.update(|_, cx| (sources(cx).dragged)(&path)) else {
                        return;
                    };
                    let path = match leaving.await {
                        Ok(path) => path,
                        Err(error) => {
                            let why = Trouble::from(&error).why();
                            cx.update(|window, cx| window.push_notification(Notification::error(why), cx))
                                .ok();
                            return;
                        }
                    };
                    let Ok(dragging) = cx.update(|_, cx| start_drag(cx, vec![path], Offer::CopyOnly)) else {
                        return;
                    };
                    let ended = dragging.await;
                    cx.update(|window, cx| {
                        if matches!(ended, Ok(DragEnd::Released))
                            && let Some(explorer) = try_explorer(cx)
                        {
                            // The button was up before the copy was there. The next time it is.
                            explorer.update(cx, |_, cx| {
                                cx.emit(ExplorerEvent::Archive(ArchiveNotice::ReadyToDrag));
                            });
                        }
                        dragdrop::finish_drag(ended, window, cx, |_| {});
                    })
                    .ok();
                })
                .detach();
        }
    }

    /// The files over the mail's text, if there are any.
    pub(super) fn attachments_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let all = self.shown.attachments.all.clone();
        if all.is_empty() {
            return None;
        }
        let t = theme::tokens(cx);
        let more = all.len().saturating_sub(MOST_SHOWN);
        let files = all.iter().take(MOST_SHOWN).enumerate().map(|(at, one)| {
            let size = SharedString::from(format_size(one.size));
            let hidden = disguise(&one.name).map(|hidden| {
                t!(
                    "Its name ends in {ending}: opening it runs it",
                    ending = format!(".{}", hidden.ending)
                )
            });
            let icon = if hidden.is_some() {
                IconName::ShieldAlert
            } else {
                IconName::Paperclip
            };
            let label = label_and_value(&one.name, hidden.as_ref().unwrap_or(&size));
            let says = hidden.unwrap_or_else(|| t!("Open {name}, or drag it into a folder", name = one.name.clone()));
            let button = Button::new(("mail-attachment", at))
                .outline()
                .xsmall()
                .max_w(rems(18.))
                .icon(icon)
                .child(div().min_w_0().truncate().child(isolate(one.name.clone())))
                .child(div().flex_none().text_color(t.muted_foreground).child(size.clone()))
                .tooltip(says)
                .accessibility_label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.open_attachment(at, window, cx)));
            div()
                .min_w_0()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.attachments().pressed = Some((at, event.position));
                        this.attachments().copy(at, cx);
                    }),
                )
                .child(button)
        });
        Some(
            row_start()
                .id("mail-attachments")
                .role(Role::Group)
                .aria_label(t!("Attachments"))
                .test_support()
                .flex_none()
                .flex_wrap()
                .gap(space(1.5))
                .max_h(rems(6.))
                .overflow_y_scroll()
                .px(space(2.))
                .py(space(1.5))
                .border_b_1()
                .border_color(t.border)
                .on_mouse_move(cx.listener(Self::attachment_moved))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.attachments().pressed = None),
                )
                .children(files)
                .children((more > 0).then(|| {
                    let says = t!("and {n} more", n = more);
                    word("mail-attachments-more", Role::Label, says.clone(), says).text_color(t.muted_foreground)
                })),
        )
    }
}
