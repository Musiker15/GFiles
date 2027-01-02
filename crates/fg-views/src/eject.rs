//! Ejecting a drive, from the sidebar, the home page and a drive's menu: a stick, a card, a disc or a USB hard disk. It
//! says how that went.

use crate::preview_window;
use crate::sidebar::id_of;
use fg_theme::FilesPalette;
use glint_core::fsx::Drive;
use glint_explorer::explorer::{self, drive_at, drive_name};
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_model::location::Location;
use glint_views::components::preview::text::unsaved::{self, Among};
use gpui_kit::component::tooltip::Tooltip;
use std::collections::HashSet;
use std::rc::Rc;

/// The button and its sign.
const BUTTON: Pixels = px(24.);
const SIGN: Pixels = px(14.);
const RADIUS: Pixels = px(4.);

/// The roots of the drives that are being ejected.
#[derive(Default)]
struct Ejecting(HashSet<String>);

impl Global for Ejecting {}

/// The drive at `place`, if it can be ejected.
#[must_use]
pub fn ejectable(place: &Location, cx: &App) -> Option<Drive> {
    let explorer = explorer::explorer(cx).read(cx);
    drive_at(explorer.drives(), place)
        .filter(|drive| drive.is_ejectable())
        .cloned()
}

/// Ejects `drive`, and says that it can be taken out, or why it stays.
pub fn eject(drive: &Drive, window: &mut Window, cx: &mut App) {
    let root = drive.path.clone();
    // What was changed in a preview there can't be saved any more once it is gone.
    let there = Among::At(root.clone());
    if unsaved::is_any_among(&there, cx) {
        let drive = drive.clone();
        let again = move |window: &mut Window, cx: &mut App| eject(&drive, window, cx);
        return unsaved::ask_before_leaving(&there, window, cx, Rc::new(again));
    }
    if !cx.default_global::<Ejecting>().0.insert(root.clone()) {
        return;
    }
    let name = drive_name(drive);
    let explorer = explorer::explorer(cx);
    window
        .spawn(cx, async move |cx| {
            // A video that is open would keep the drive. They are gone after the first of the two.
            cx.update(|_, cx| preview_window::leave(&root, cx)).ok();
            let Ok(ejecting) = cx.update(|_, cx| explorer.update(cx, |e, cx| e.eject(&root, cx))) else {
                return;
            };
            let ejected = ejecting.await;
            cx.update(|_, cx| {
                cx.default_global::<Ejecting>().0.remove(&root);
                explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
            })
            .ok();
            cx.update(|window, cx| {
                window.push_notification(
                    match ejected {
                        Ok(()) => Notification::success(t!("Safely ejected {name}", name = name)),
                        Err(why) => {
                            Notification::error(why.to_string()).title(t!("Couldn't eject {name}", name = name))
                        }
                    },
                    cx,
                );
            })
            .ok();
        })
        .detach();
}

/// The button that ejects `drive`, for the end of its row or tile.
pub(crate) fn button(key: &str, drive: &Drive, p: &FilesPalette) -> AnyElement {
    let label = t!("Safely eject {name}", name = drive_name(drive));
    let (hover, held) = (p.subtle_secondary, p.subtle_tertiary);
    let drive = drive.clone();
    row()
        .id(id_of("fg-eject", key))
        .role(Role::Button)
        .aria_label(label.clone())
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        .test_support()
        .flex_none()
        .size(BUTTON)
        .justify_center()
        .rounded(RADIUS)
        .hover(move |style| style.bg(hover))
        .active(move |style| style.bg(held))
        .child(icon(IconName::Unplug).size(SIGN).text_color(p.text_secondary))
        // Neither the press nor the click is the row's, which would open the drive.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            eject(&drive, window, cx);
        })
        .into_any_element()
}
