//! The button over the picture of songs (`EditAlbumCoverButton`), and what was chosen as their cover.

use super::{FRAME, GeneralPage, PICTURE};
use crate::properties::customize::{drawn, why};
use fg_properties::{About, Cover, PictureError, picture, takes_cover};
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Filter, Options};
use glint_kit::kit::prelude::*;
use glint_kit::kit::release_images;
use glint_kit::t;
use glint_kit::theme;
use glint_model::format::format_size;
use glint_model::grid::thumb_step;
use glint_model::num::nearest_f32;
use glint_views::components::file_grid::thumbnail::{Drawn, Look};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use std::io;
use std::path::Path;
use std::sync::Arc;

/// The pictures a cover can be made of.
const PICTURES: [&str; 4] = ["jpg", "jpeg", "png", "bmp"];
/// The mark on the button (`GeneralPage.xaml:125-134`).
const MARK: Pixels = px(32.);
pub(super) const GROUP: &str = "fg-properties-picture";

/// What the songs are to have as their cover.
#[derive(Clone)]
pub(super) struct NewCover {
    /// None where they are to have no picture any more.
    pub(super) cover: Option<Arc<Cover>>,
    shown: Option<Drawn>,
}

impl NewCover {
    /// What stands in the frame.
    pub(super) fn look(&self) -> Look {
        self.shown.clone().map_or(Look::Icon, Look::Picture)
    }

    /// Whether it is what was written.
    pub(super) fn is(&self, written: Option<&Arc<Cover>>) -> bool {
        match (&self.cover, written) {
            (Some(cover), Some(written)) => Arc::ptr_eq(cover, written),
            (None, None) => true,
            _ => false,
        }
    }
}

/// Whether all of `items` are songs, on this computer, whose cover can be changed.
pub(super) fn take_covers(items: &[About]) -> bool {
    items
        .iter()
        .all(|item| !item.folder && !item.online_only && item.library.is_none() && takes_cover(&item.path))
}

/// Why the picture isn't taken.
fn refused(error: &PictureError) -> SharedString {
    match error {
        PictureError::OverLimit(most) => {
            t!("The picture is larger than {size}", size = format_size(*most))
        }
        PictureError::TooLarge => t!("The picture is too large"),
        PictureError::Unreadable => t!("The picture couldn't be read"),
        PictureError::Io(error) => why(error),
    }
}

/// Why the cover wasn't written.
pub(super) fn unwritten(error: &io::Error) -> SharedString {
    match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::FileTooLarge => {
            t!("The tags of this file can't be changed")
        }
        _ => why(error),
    }
}

impl GeneralPage {
    /// Asks for the picture that is to be the cover.
    fn choose_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = Options::new()
            .title(t!("Change album cover"))
            .filter(Filter::new(t!("Pictures"), &PICTURES))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_file(options);
        let scale = window.scale_factor();
        // One that is still read is forgotten once another is chosen.
        self.choosing = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(path) = pickers::chosen(picked, cx).await else {
                return;
            };
            let read = cx.background_spawn(async move {
                let cover = picture(Path::new(&path))?;
                let shown = cover.preview(thumb_step(PICTURE, scale)).and_then(|icon| {
                    let longest = nearest_f32(icon.width.max(icon.height));
                    let [width, height] = [icon.width, icon.height].map(|side| nearest_f32(side) / longest * PICTURE);
                    Some((drawn(icon)?, width, height))
                });
                Ok::<_, PictureError>((Arc::new(cover), shown))
            });
            let read = read.await;
            this.update_in(cx, |this, window, cx| match read {
                Ok((cover, shown)) => {
                    let shown = shown.map(|(image, width, height)| Drawn {
                        image,
                        icon: false,
                        width,
                        height,
                        shown: 1.,
                    });
                    this.want_cover(
                        NewCover {
                            cover: Some(cover),
                            shown,
                        },
                        window,
                        cx,
                    );
                }
                Err(error) => {
                    this.refused = Some(refused(&error));
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn want_cover(&mut self, new: NewCover, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.cover.replace(new).and_then(|before| before.shown);
        release_images(window, before.map(|before| before.image));
        self.refused = None;
        cx.notify();
    }

    /// The button over the picture. It is there to be seen under the pointer, and with the keyboard on it.
    pub(super) fn cover_button(cx: &Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let button = Button::new("fg-properties-cover")
            .ghost()
            .size(FRAME)
            .tooltip(t!("More options"))
            .accessibility_label(t!("More options"))
            .child(
                row()
                    .size(MARK)
                    .justify_center()
                    .rounded_full()
                    .bg(theme::tokens(cx).popover)
                    .child(Icon::new(IconName::Ellipsis).size(px(12.))),
            )
            .dropdown_menu(move |menu, _, _| {
                let (change, remove) = (this.clone(), this.clone());
                menu.item(
                    PopupMenuItem::new(t!("Change album cover"))
                        .icon(IconName::Pencil)
                        .on_click(move |_, window, cx| {
                            change.update(cx, |this, cx| this.choose_cover(window, cx)).ok();
                        }),
                )
                .item(
                    PopupMenuItem::new(t!("Remove album cover"))
                        .icon(IconName::Trash)
                        .on_click(move |_, window, cx| {
                            remove
                                .update(cx, |this, cx| {
                                    this.choosing = None;
                                    let none = NewCover {
                                        cover: None,
                                        shown: None,
                                    };
                                    this.want_cover(none, window, cx);
                                })
                                .ok();
                        }),
                )
            });
        div()
            .id("fg-properties-cover-over")
            .absolute()
            .inset_0()
            .opacity(0.)
            .group_hover(GROUP, |over| over.opacity(1.))
            .focus_within(|over| over.opacity(1.))
            .child(button)
            .into_any_element()
    }

    /// Why the picture that was chosen isn't taken.
    pub(super) fn cover_refused(&self) -> Option<AnyElement> {
        let why = self.refused.clone()?;
        let told = div()
            .id("fg-properties-cover-refused")
            .role(Role::Alert)
            .aria_label(why.clone())
            .test_support()
            .text_start()
            .child(why);
        Some(told.into_any_element())
    }
}
