//! The page "Customization" (`Views/Properties/CustomizationPage.xaml`): the icon that a folder or a shortcut is shown by.

use super::parts::{self, card};
use super::{Failure, PageView, Saved, reason};
use fg_properties::{Icon, Picked, PictureError, icons_in, picture_to_ico, set_link_icon};
use fg_theme::{FilesPalette, palette};
use glint_core::thumbs::folder_icon::{self, Place};
use glint_explorer::core_bridge;
use glint_explorer::explorer::try_explorer;
use glint_explorer::platform::pickers::{self, Filter, Options};
use glint_kit::i18n::is_rtl;
use glint_kit::kit::prelude::*;
use glint_kit::kit::release_images;
use glint_kit::t;
use gpui_kit::{RenderImage, ScrollStrategy, UniformListScrollHandle, img, uniform_list};
use std::cell::Cell;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// An icon, the square it stands in, and the space between two.
const ICON: f32 = 32.;
const SQUARE: Pixels = px(42.);
const GAP: Pixels = px(4.);

/// What has icons in it, and the pictures one can be made of.
const WITH_ICONS: [&str; 4] = ["dll", "exe", "ico", "icl"];
const PICTURES: [&str; 5] = ["png", "bmp", "jpg", "jpeg", "jfif"];

/// The file the page begins with, which has Windows' own icons.
fn windows_icons() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&windows).join(r"System32\SHELL32.dll")
}

/// What was chosen, and isn't saved yet.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Choice {
    /// As Windows shows it.
    Default,
    Icon(Picked),
}

/// An icon that can be chosen.
struct Shown {
    index: i32,
    image: Arc<RenderImage>,
}

/// What is known of the file with the icons.
enum State {
    /// Nobody has opened the page yet.
    Closed,
    Reading,
    /// All of its icons are there.
    Read,
    /// It is a picture, from which an icon can be made.
    Picture,
    /// It is being made.
    Converting,
    Failed(SharedString),
}

pub(super) struct CustomizePage {
    path: PathBuf,
    /// Whether it is a shortcut, and not a folder.
    link: bool,
    /// The box with the path of the file with the icons, and that path.
    typed: Entity<InputState>,
    file: PathBuf,
    state: State,
    icons: Vec<Shown>,
    chosen: Option<Choice>,
    /// Set once nobody wants the icons any more that are being read.
    stop: Arc<AtomicBool>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    /// How wide the icons' place was last drawn.
    width: Rc<Cell<Pixels>>,
}

impl CustomizePage {
    pub(super) fn new(path: PathBuf, link: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file = windows_icons();
        let typed = cx.new(|cx| InputState::new(window, cx).default_value(file.display().to_string()));
        cx.subscribe_in(&typed, window, |this, typed, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let file = typed.read(cx).value();
                this.load(file.trim().trim_matches('"').into(), false, window, cx);
            }
        })
        .detach();
        Self {
            path,
            link,
            typed,
            file,
            state: State::Closed,
            icons: Vec::new(),
            chosen: None,
            stop: Arc::default(),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            width: Rc::default(),
        }
    }

    /// The box with the path of the file with the icons.
    #[cfg(test)]
    pub(super) fn typed_input(&self) -> Entity<InputState> {
        self.typed.clone()
    }

    /// Which icon is chosen, if one is, and how many there are to choose from.
    #[cfg(test)]
    pub(super) fn chosen_of(&self) -> (Option<i32>, usize) {
        (self.chosen_index(), self.icons.len())
    }

    fn chosen_index(&self) -> Option<i32> {
        match &self.chosen {
            Some(Choice::Icon(picked)) => Some(picked.index),
            _ => None,
        }
    }

    /// Reads the icons in `file`, and chooses the first where `first` says so.
    fn load(&mut self, file: PathBuf, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        release_images(window, self.icons.drain(..).map(|icon| icon.image));
        if matches!(self.chosen, Some(Choice::Icon(_))) {
            self.chosen = None;
        }
        self.file.clone_from(&file);
        self.state = State::Reading;
        cx.notify();
        let stop = self.stop.clone();
        // As sharp as the screen is.
        let size = glint_model::num::saturating_u16((ICON * window.scale_factor()).round());
        let (says, heard) = async_channel::unbounded();
        let read = {
            let stop = stop.clone();
            cx.background_spawn(async move {
                if is_picture(&file) && file.is_file() {
                    return Ok(None);
                }
                let each = |index, icon| {
                    // Nobody listens any more once another file is read, or the window is gone.
                    if let Some(image) = drawn(icon) {
                        says.try_send((index, image)).ok();
                    }
                };
                icons_in(&file, size, &stop, &each).map(Some)
            })
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(one) = heard.recv().await {
                // With those that have come meanwhile, so that the page isn't drawn for each.
                let come = std::iter::once(one).chain(std::iter::from_fn(|| heard.try_recv().ok()));
                let told = this.update(cx, |this, cx| {
                    if !stop.load(Ordering::Relaxed) {
                        this.add(come, first, cx);
                    }
                });
                if told.is_err() {
                    return;
                }
            }
            let read = read.await;
            this.update(cx, |this, cx| {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                this.state = match read {
                    Ok(None) => State::Picture,
                    Ok(Some(0)) => State::Failed(t!("There are no icons in this file")),
                    Ok(Some(_)) => State::Read,
                    Err(error) => State::Failed(why(&error)),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Adds the icons that have `come`, and chooses the first of all where `choose` says so.
    fn add(&mut self, come: impl Iterator<Item = (i32, Arc<RenderImage>)>, choose: bool, cx: &mut Context<Self>) {
        let none_yet = self.icons.is_empty();
        self.icons.extend(come.map(|(index, image)| Shown { index, image }));
        if let Some(first) = self.icons.first().filter(|_| choose && none_yet) {
            self.choose(first.index, cx);
        }
        cx.notify();
    }

    fn choose(&mut self, index: i32, cx: &mut Context<Self>) {
        self.chosen = Some(Choice::Icon(Picked {
            file: self.file.clone(),
            index,
        }));
        cx.notify();
    }

    /// Asks for a file with icons, or a picture.
    fn browse(window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<&str> = WITH_ICONS.into_iter().chain(PICTURES).collect();
        let options = Options::new()
            .title(t!("Choose an icon"))
            .filter(Filter::new(t!("Icons and pictures"), &all))
            .filter(Filter::new(t!("Icons"), &WITH_ICONS))
            .filter(Filter::new(t!("Pictures"), &PICTURES))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_file(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = pickers::chosen(picked, cx).await {
                this.update_in(cx, |this, window, cx| this.show(path, false, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Puts `path` in the box, and reads the icons there.
    fn show(&mut self, path: String, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.typed
            .update(cx, |typed, cx| typed.set_value(path.clone(), window, cx));
        self.load(path.into(), first, window, cx);
    }

    /// Asks where the icon made of the picture is to be, and makes it.
    fn convert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picture = self.file.clone();
        let mut options = Options::new()
            .title(t!("Convert to an icon"))
            .filter(Filter::new(t!("Icons"), &["ico"]))
            .owner(core_bridge::hwnd_of(window));
        if let Some(folder) = picture.parent().and_then(Path::to_str) {
            options = options.start(folder);
        }
        let name = Path::new(picture.file_name().unwrap_or_default()).with_extension("ico");
        let picked = pickers::save_file(options, &name.display().to_string());
        cx.spawn_in(window, async move |this, cx| {
            let Some(to) = pickers::chosen(picked, cx).await else {
                return;
            };
            let began = this.update(cx, |this, cx| {
                // Another file may have been typed while the picker was open.
                let same = this.file == picture;
                if same {
                    this.state = State::Converting;
                    cx.notify();
                }
                same
            });
            if !began.unwrap_or(false) {
                return;
            }
            let (from, ico) = (picture.clone(), PathBuf::from(&to));
            let made = cx.background_spawn(async move { made(&from, &ico) }).await;
            this.update_in(cx, |this, window, cx| {
                if this.file != picture {
                    return;
                }
                match made {
                    Ok(()) => this.show(to, true, window, cx),
                    Err(reason) => {
                        this.state = State::Failed(reason);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves the choice among the icons as the arrows say.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || self.icons.is_empty() {
            return;
        }
        let across = self.columns();
        let last = self.icons.len() - 1;
        let (back, on) = if is_rtl() { ("right", "left") } else { ("left", "right") };
        let step = |at: usize| match event.keystroke.key.as_str() {
            "up" => Some(at.checked_sub(across).unwrap_or(at)),
            "down" if at + across <= last => Some(at + across),
            "down" => Some(at),
            "home" => Some(0),
            "end" => Some(last),
            key if key == back => Some(at.saturating_sub(1)),
            key if key == on => Some((at + 1).min(last)),
            _ => None,
        };
        let chosen = self.chosen_index();
        let at = self.icons.iter().position(|icon| Some(icon.index) == chosen);
        let Some(to) = step(at.unwrap_or(0)) else { return };
        cx.stop_propagation();
        // With none chosen, the first key only comes to the first.
        let to = if at.is_none() && to != last { 0 } else { to };
        if let Some(icon) = self.icons.get(to) {
            self.choose(icon.index, cx);
            self.scroll.scroll_to_item(to / across, ScrollStrategy::Nearest);
        }
    }

    /// How many icons stand side by side.
    fn columns(&self) -> usize {
        let across = (self.width.get() + GAP) / (SQUARE + GAP);
        glint_model::num::saturating_usize(across.floor()).max(1)
    }

    fn icon(&self, at: usize, icon: &Shown, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let index = icon.index;
        let on = self.chosen_index() == Some(index);
        let (hover, picked, ring) = (p.subtle_secondary, p.subtle_tertiary, p.accent);
        div()
            .id(("fg-properties-icon", at))
            .role(Role::ListBoxOption)
            .aria_label(t!("Icon {number}", number = at + 1))
            .aria_selected(on)
            .test_support()
            .flex_none()
            .size(SQUARE)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_2()
            .border_color(if on { ring } else { transparent_black() })
            .when(on, |square| square.bg(picked))
            .hover(move |style| style.bg(hover))
            .child(img(icon.image.clone()).size(px(ICON)).flex_none())
            .on_click(cx.listener(move |this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.choose(index, cx);
            }))
            .into_any_element()
    }

    /// The rows of icons in `range`.
    fn rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<AnyElement> {
        let p = palette(cx);
        let across = self.columns();
        range
            .map(|row| {
                let icons = self.icons.iter().enumerate().skip(row * across).take(across);
                row_start()
                    .h(SQUARE + GAP)
                    .pb(GAP)
                    .gap(GAP)
                    .children(icons.map(|(at, icon)| self.icon(at, icon, &p, cx)))
                    .into_any_element()
            })
            .collect()
    }

    fn grid(&self, p: &FilesPalette, cx: &Context<Self>) -> AnyElement {
        let (width, this, ring) = (self.width.clone(), cx.weak_entity(), p.accent);
        let measure = canvas(
            move |bounds, window, _| {
                if width.replace(bounds.size.width) != bounds.size.width {
                    // More or fewer fit side by side now.
                    window.on_next_frame(move |_, cx| {
                        this.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        );
        let rows = uniform_list(
            "fg-properties-icon-rows",
            self.icons.len().div_ceil(self.columns()),
            cx.processor(|this, range: Range<usize>, _, cx| this.rows(range, cx)),
        );
        div()
            .id("fg-properties-icons")
            .role(Role::ListBox)
            .aria_label(t!("Icons"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .test_support()
            .flex_1()
            .min_h_0()
            .p(px(2.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |style| style.border_color(ring))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(measure.absolute().size_full())
                    .child(rows.track_scroll(&self.scroll).size_full())
                    .vertical_scrollbar(&self.scroll),
            )
            .into_any_element()
    }

    /// What there is instead of icons, or before them.
    fn told(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (id, role, said) = match &self.state {
            State::Closed | State::Reading if self.icons.is_empty() => {
                ("fg-properties-icons-busy", Role::Status, t!("Loading…"))
            }
            State::Closed | State::Reading | State::Read => return None,
            State::Picture => (
                "fg-properties-icons-picture",
                Role::Status,
                t!("A picture has to be converted to an icon before it can be used. Choose where to save the icon."),
            ),
            State::Converting => ("fg-properties-icons-busy", Role::Status, t!("Converting…")),
            State::Failed(reason) => ("fg-properties-icons-failed", Role::Alert, reason.clone()),
        };
        let converts = matches!(self.state, State::Picture).then(|| {
            Button::new("fg-properties-convert")
                .label(t!("Convert to an icon…"))
                .on_click(cx.listener(|this, _, window, cx| this.convert(window, cx)))
        });
        Some(
            col()
                .gap(px(8.))
                .items_start()
                .child(
                    div()
                        .id(id)
                        .role(role)
                        .aria_label(said.clone())
                        .test_support()
                        .w_full()
                        .text_start()
                        .child(said),
                )
                .children(converts)
                .into_any_element(),
        )
    }
}

fn is_picture(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| PICTURES.iter().any(|picture| extension.eq_ignore_ascii_case(picture)))
}

/// `icon` as GPUI draws it, whose pixels begin with blue.
pub(super) fn drawn(mut icon: Icon) -> Option<Arc<RenderImage>> {
    for pixel in icon.rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let pixels = image::RgbaImage::from_raw(icon.width, icon.height, icon.rgba)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

/// Why there are no icons.
pub(super) fn why(error: &io::Error) -> SharedString {
    match error.kind() {
        io::ErrorKind::Unsupported => t!("This file is only online. Download it first."),
        io::ErrorKind::NotFound => t!("There is no such file"),
        _ => reason(error),
    }
}

/// Makes `picture` into an icon at `ico`.
///
/// # Errors
///
/// When it can't, with the reason.
fn made(picture: &Path, ico: &Path) -> Result<(), SharedString> {
    picture_to_ico(picture, ico).map_err(|error| match error {
        PictureError::TooLarge | PictureError::OverLimit(_) => t!("The picture is too large"),
        PictureError::Unreadable => t!("The picture couldn't be read"),
        PictureError::Io(error) => why(&error),
    })
}

impl Drop for CustomizePage {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl PageView for CustomizePage {
    fn is_changed(&self, _: &App) -> bool {
        self.chosen.is_some()
    }

    fn save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        let Some(chosen) = self.chosen.clone() else {
            return Task::ready(Ok(()));
        };
        let (path, link, picked) = (self.path.clone(), self.link, chosen.clone());
        let writing = cx.background_spawn(async move {
            let icon = match &picked {
                Choice::Default => None,
                Choice::Icon(picked) => Some(picked),
            };
            if link {
                return set_link_icon(&path, icon)
                    .map(|()| None)
                    .map_err(|error| reason(&error));
            }
            let icon = icon.map(|icon| Place {
                file: icon.file.clone(),
                index: icon.index,
            });
            folder_icon::give(&path, icon.as_ref()).map_err(|error| error.to_string().into())
        });
        cx.spawn(async move |this, cx| {
            let changed = match writing.await {
                Ok(changed) => changed,
                Err(reason) => {
                    return Err(vec![Failure {
                        what: t!("Icon"),
                        reason,
                    }]);
                }
            };
            // Ctrl+Z in the main window takes it back.
            cx.update(|cx| {
                if let Some((change, explorer)) = changed.zip(try_explorer(cx)) {
                    explorer.update(cx, |explorer, cx| explorer.remember_icon(change, cx));
                }
            });
            this.update(cx, |this, cx| {
                // Another may have been chosen since.
                if this.chosen == Some(chosen) {
                    this.chosen = None;
                }
                cx.notify();
            })
            .ok();
            Ok(())
        })
    }

    fn moved(&mut self, to: &[PathBuf], _: &mut Context<Self>) {
        if let [path] = to {
            self.path.clone_from(path);
        }
    }
}

impl Render for CustomizePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page is only drawn while it is open.
        if matches!(self.state, State::Closed) {
            self.load(self.file.clone(), false, window, cx);
        }
        let p = palette(cx);
        let head = row_start()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_start()
                    .truncate()
                    .child(t!("Choose an icon")),
            )
            .child(
                Button::new("fg-properties-icon-default")
                    .label(t!("Restore default"))
                    .disabled(self.chosen == Some(Choice::Default))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.chosen = Some(Choice::Default);
                        cx.notify();
                    })),
            );
        let file = row_start()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.typed).aria_label(t!("File with the icons"))),
            )
            .child(
                Button::new("fg-properties-icon-browse")
                    .label(t!("Browse"))
                    .disabled(matches!(self.state, State::Converting))
                    .on_click(cx.listener(|_, _, window, cx| Self::browse(window, cx))),
            );
        col()
            .id("fg-properties-customization")
            .role(Role::TabPanel)
            .aria_label(t!("Customization"))
            .test_support()
            .size_full()
            .p(parts::AROUND)
            .child(
                card(&p)
                    .size_full()
                    .min_h_0()
                    .p(px(12.))
                    .gap(px(12.))
                    .child(head)
                    .child(parts::divider(&p))
                    .child(file)
                    .children(self.told(cx))
                    .child(self.grid(&p, cx)),
            )
    }
}
