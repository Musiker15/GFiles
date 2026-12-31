//! A preview in a window of its own, which stays with its file while the list goes on. The app opens that window: it
//! says how with [`use_windows`], and puts an [`Apart`] in it. Without that nothing offers one, as in Glint.

use super::frame::{EntryEvent, EntryView, Place};
use super::handover::Handover;
use super::toolbar::ZoomCommand;
use crate::components::menus::on_disk;
use crate::kit::prelude::*;
use crate::{actions, t};
use glint_model::entries::FileEntry;
use std::rc::Rc;

/// Opens the window for a file, asked for in this window.
type Opens = Rc<dyn Fn(&FileEntry, &mut Window, &mut App)>;

struct AppWindows(Opens);

impl Global for AppWindows {}

/// Has the pane and Quick Look offer a window of its own for the file shown, which `open` opens.
pub fn use_windows(cx: &mut App, open: Opens) {
    cx.set_global(AppWindows(open));
}

/// Whether `entry` can have one: a file on a disk, which can be followed.
pub(super) fn is_offered(entry: &FileEntry, cx: &App) -> bool {
    cx.has_global::<AppWindows>() && !entry.dir && on_disk(entry)
}

/// Opens the window for `entry`.
pub(super) fn open(entry: &FileEntry, window: &mut Window, cx: &mut App) {
    if let Some(open) = cx.try_global::<AppWindows>().map(|own| own.0.clone()) {
        open(entry, window, cx);
    }
}

/// What the button and the row are called.
pub(super) fn words() -> SharedString {
    t!("Open in a window of its own")
}

/// What an [`Apart`] asks of its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApartEvent {
    /// Escape was pressed, and there was nothing else to close.
    Close,
    /// The main window shows something now that was asked for here.
    ShownElsewhere,
    /// Larger, or back to its size.
    ToggleMaximize,
}

impl EventEmitter<ApartEvent> for Apart {}

/// The preview of one file, all over its window.
pub struct Apart {
    preview: Entity<Handover>,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl Apart {
    /// The preview of `entry`. It has the keyboard.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let preview = cx.new(|cx| Handover::new(entry, Place::Window, window, cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // What had the keyboard in it is gone, as another view of the file was picked.
        let lost = cx.on_focus_lost(window, |this, window, cx| {
            if !window.has_active_dialog(cx) {
                window.focus(&this.focus, cx);
            }
        });
        let header = cx.subscribe(&preview, |_, _, event: &EntryEvent, cx| {
            cx.emit(match event {
                EntryEvent::Close => ApartEvent::ShownElsewhere,
                EntryEvent::ToggleMaximize => ApartEvent::ToggleMaximize,
            });
        });
        Apart {
            preview,
            focus,
            _subscriptions: [lost, header],
        }
    }

    /// The preview in it.
    fn view(&self, cx: &App) -> Entity<EntryView> {
        self.preview.read(cx).view().clone()
    }

    /// What it shows now.
    #[must_use]
    pub fn entry(&self, cx: &App) -> FileEntry {
        self.view(cx).read(cx).entry().clone()
    }

    /// Whether its preview is all there.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn at_rest(&self, cx: &App) -> bool {
        self.preview.read(cx).at_rest(cx)
    }

    /// Its file is gone: what it shows stays as it is until [`Self::show_anew`].
    pub fn keep(&mut self, cx: &mut Context<Self>) {
        self.view(cx).update(cx, |view, _| view.keep());
    }

    /// Shows `entry`, which is its file as it is now: written since, or somewhere else.
    pub fn show(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.view(cx).update(cx, |view, cx| view.moved(&entry.path, cx));
        self.preview.update(cx, |preview, cx| preview.show(entry, window, cx));
    }

    /// Shows `entry`, which is its file, back after it was gone.
    pub fn show_anew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.view(cx).update(cx, |view, cx| view.moved(&entry.path, cx));
        self.preview
            .update(cx, |preview, cx| preview.show_anew(entry, window, cx));
    }

    /// Keys that nothing inside took.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (keystroke, view) = (&event.keystroke, self.view(cx));
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            cx.stop_propagation();
            if !view.update(cx, |view, cx| view.close_find(window, cx)) {
                cx.emit(ApartEvent::Close);
            }
            return;
        }
        let taken = if let Some(page) = Page::of(keystroke) {
            view.update(cx, |view, cx| view.page(page, cx))
        } else if self.focus.is_focused(window)
            && let Some(command) = ZoomCommand::of(keystroke)
        {
            view.update(cx, |view, cx| view.zoom_with(command, cx))
        } else {
            false
        };
        if taken {
            cx.stop_propagation();
        }
    }
}

impl Focusable for Apart {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Apart {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("preview-apart")
            .test_support()
            // The keys of a preview work from here as well as from inside the view.
            .key_context("Preview")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .text_start()
            .on_action(cx.listener(|this, _: &actions::ShowItemMenu, window, cx| {
                this.view(cx).update(cx, |view, cx| view.open_menu_by_key(window, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::FindInPreview, window, cx| {
                this.view(cx).update(cx, |view, cx| view.find(window, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::GoToLine, window, cx| {
                this.view(cx).update(cx, |view, cx| view.go_to_line(window, cx));
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.preview.clone())
    }
}
