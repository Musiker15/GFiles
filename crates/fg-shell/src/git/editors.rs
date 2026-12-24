//! The code editors and the Git of this PC, for the settings, and a folder opened in the editor that is chosen.

use super::hub::{hub, off_the_window};
use fg_views::settings::{DevTools, editor};
use glint_explorer::core_bridge;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use std::path::PathBuf;

/// Changes what is known of the tools.
fn learn(cx: &mut App, change: impl FnOnce(&mut DevTools)) {
    let mut tools = cx.try_global::<DevTools>().cloned().unwrap_or_default();
    change(&mut tools);
    if cx.try_global::<DevTools>() != Some(&tools) {
        cx.set_global(tools);
        cx.refresh_windows();
    }
}

/// Looks for the editors, off the window's thread.
pub(super) fn look(cx: &mut App) {
    let backend = hub(cx).read(cx).backend();
    let looking = off_the_window(move || backend.editors(), cx);
    cx.spawn(async move |cx| {
        let editors = looking.await.unwrap_or_default();
        cx.update(|cx| learn(cx, |tools| tools.editors = editors));
    })
    .detach();
}

/// Asks which Git and which editors there are, for the settings.
pub(crate) fn ask_version(cx: &mut App) {
    look(cx);
    let backend = hub(cx).read(cx).backend();
    let asking = off_the_window(move || backend.version(), cx);
    cx.spawn(async move |cx| {
        let version = asking.await.flatten();
        cx.update(|cx| learn(cx, |tools| tools.git = Some(version)));
    })
    .detach();
}

/// Opens `folder` in the editor that is chosen.
pub(crate) fn open(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let Some((id, name)) = editor(cx) else { return };
    let opening = core_bridge::call(glint_core::openers::open_in(id.to_string(), folder));
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = opening.await {
                cx.update(|window, cx| {
                    let title = t!("Couldn't open {app}", app = name);
                    window.push_notification(Notification::error(error.to_string()).title(title), cx);
                })
                .ok();
            }
        })
        .detach();
}
