//! A preview in a window of its own, which stays with its file while one goes on in the list: it shows what is written to it,
//! goes along when it is moved or renamed, and says so when it is gone.

mod file;

use crate::locked::{self, Locked};
use fg_theme::{FilesPalette, palette};
use file::{File, News};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_kit::theme::{self, size};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_views::components::preview::apart::{Apart, ApartEvent};
use glint_views::components::preview::text::unsaved::{self, Among};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

/// How often the disk is asked about the file.
const EACH: Duration = Duration::from_secs(1);

/// The place that all is about to leave, as a folder that is locked or a drive that is ejected: an open file keeps both.
struct Leaving(String);

impl Global for Leaving {}

/// Closes the windows of the files in `place`.
pub fn leave(place: &str, cx: &mut App) {
    cx.set_global(Leaving(place.to_owned()));
}

/// Whether `window` may close. A text that was changed in it and isn't saved is asked about there, and it closes then.
fn may_close(window: &mut Window, cx: &mut App) -> bool {
    let among = Among::In(window.window_handle());
    if !unsaved::is_any_among(&among, cx) {
        return true;
    }
    unsaved::ask_before_leaving(&among, window, cx, Rc::new(close));
    false
}

/// Closes `window`, if it may.
fn close(window: &mut Window, cx: &mut App) {
    if may_close(window, cx) {
        window.remove_window();
    }
}

/// What the window has done for it by the app.
pub type Shows = fn(&mut App);

/// The view of the window.
pub struct PreviewWindow {
    apart: Entity<Apart>,
    /// Where the file is, or was.
    path: PathBuf,
    is_gone: bool,
    /// Whether the window stays in front of all others.
    stays_in_front: bool,
    /// Whether the file is in a folder with a password, which is open now.
    is_in_locked: bool,
    _following: Task<()>,
    _subscriptions: [Subscription; 4],
}

impl PreviewWindow {
    /// The preview of `entry`. `main` brings the main window to the front, which shows something that was asked for here.
    pub fn new(entry: &FileEntry, main: Shows, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let apart = cx.new(|cx| Apart::new(entry, window, cx));
        let asks = cx.subscribe_in(&apart, window, move |_, _, event, window, cx| match event {
            ApartEvent::Close => close(window, cx),
            ApartEvent::ShownElsewhere => main(cx),
            ApartEvent::ToggleMaximize => window.zoom_window(),
        });
        let locks = cx.observe_global_in::<Locked>(window, |this, window, cx| {
            let now = locked::is_in_one(&this.path, cx);
            // What is in a folder with a password isn't seen any more once that is locked.
            if this.is_in_locked && !now {
                window.remove_window();
            }
            this.is_in_locked = now;
        });
        let leaves = cx.observe_global_in::<Leaving>(window, |this, window, cx| {
            if Location::from_path(&this.path).is_in(&cx.global::<Leaving>().0) {
                window.remove_window();
            }
        });
        let theme = cx.observe_global_in::<theme::GlintTheme>(window, |_, window, cx| {
            window.set_background_appearance(theme::window_background(cx));
            cx.notify();
        });
        window.on_window_should_close(cx, may_close);
        let mut file = File::new(entry);
        let following = cx.spawn_in(window, async move |this, cx| {
            loop {
                // At once too: from then on it is known by its number.
                let (seen, news) = cx
                    .background_spawn(async move {
                        let news = file.look();
                        (file, news)
                    })
                    .await;
                file = seen;
                let told = this.update_in(cx, |this, window, cx| {
                    if let Some(news) = news {
                        this.hear(news, window, cx);
                    }
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(EACH).await;
            }
        });
        PreviewWindow {
            apart,
            path: entry.path.clone(),
            is_gone: false,
            stays_in_front: false,
            is_in_locked: locked::is_in_one(&entry.path, cx),
            _following: following,
            _subscriptions: [asks, locks, leaves, theme],
        }
    }

    /// Where its file is now.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn hear(&mut self, news: News, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match news {
            News::Gone => {
                self.is_gone = true;
                self.apart.update(cx, Apart::keep);
            }
            News::Now(entry) => {
                self.is_at(&entry, window, cx);
                self.apart.update(cx, |apart, cx| apart.show(&entry, window, cx));
            }
            News::Back(entry) => {
                self.is_gone = false;
                self.is_at(&entry, window, cx);
                self.apart.update(cx, |apart, cx| apart.show_anew(&entry, window, cx));
            }
        }
    }

    fn is_at(&mut self, entry: &FileEntry, window: &mut Window, cx: &App) {
        if self.path != entry.path {
            self.path.clone_from(&entry.path);
            self.is_in_locked = locked::is_in_one(&entry.path, cx);
            window.set_window_title(&entry.name);
        }
    }

    fn keep_in_front(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.stays_in_front = !self.stays_in_front;
        if let Some(hwnd) = core_bridge::hwnd_of(window) {
            let on = self.stays_in_front;
            // It sends the window messages: not in the middle of one.
            core_bridge::post_to_ui(move || hwnd.set_topmost(on));
        }
        cx.notify();
    }

    /// The title bar: the file's name, and the button that keeps the window in front.
    fn title(&self, p: &FilesPalette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let name = SharedString::from(self.apart.read(cx).entry(cx).name);
        let hint = t!("Keep it in front of all windows");
        let pin = Button::new("fg-preview-pin")
            .ghost()
            .small()
            .icon(IconName::Pin)
            .selected(self.stays_in_front)
            .toggled(self.stays_in_front)
            .accessibility_label(hint.clone())
            .tooltip(hint)
            .on_click(cx.listener(|this, _, window, cx| this.keep_in_front(window, cx)));
        TitleBar::new().child(
            row_start()
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .px(px(8.))
                .text_size(size::XS)
                .text_color(p.text)
                .child(icon(IconName::Eye).size(px(14.)).flex_none())
                .child(
                    div()
                        .id("fg-preview-title")
                        .role(Role::Heading)
                        .aria_label(name.clone())
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(isolate(name)),
                )
                // A press on it drags no window.
                .child(div().flex_none().occlude().child(pin)),
        )
    }

    /// Says that the file is gone, over what it was.
    fn note(p: &FilesPalette) -> impl IntoElement + use<> {
        let says = t!("The file isn't there any more, or its drive can't be reached. This is how it was.");
        div()
            .id("fg-preview-gone")
            .role(Role::Status)
            .aria_label(says.clone())
            .test_support()
            .flex_none()
            .px(px(12.))
            .py(px(6.))
            .text_size(size::XS)
            .text_color(p.text_secondary)
            .child(says)
    }
}

impl Focusable for PreviewWindow {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.apart.focus_handle(cx)
    }
}

impl Render for PreviewWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        col()
            .id("fg-preview-window")
            .role(Role::Group)
            .aria_label(t!("Preview of {name}", name = self.apart.read(cx).entry(cx).name))
            .test_support()
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                let Keystroke { modifiers, key, .. } = &event.keystroke;
                if key == "w" && modifiers.control && !modifiers.alt && !modifiers.shift {
                    close(window, cx);
                }
            })
            .relative()
            .size_full()
            .bg(theme::window_fill(cx))
            .text_color(p.text)
            .child(div().absolute().inset_0().bg(p.window))
            .child(self.title(&p, cx))
            .children(self.is_gone.then(|| Self::note(&p)))
            .child(div().flex_1().min_h_0().child(self.apart.clone()))
    }
}
