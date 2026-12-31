//! The windows for single previews: one for each file, beside the main window.

use crate::properties::placed;
use fg_views::preview_window::PreviewWindow;
use glint_explorer::platform::launch;
use glint_kit::kit::prelude::*;
use glint_kit::{interface_size, t, theme};
use glint_model::entries::FileEntry;
use glint_views::components::preview::apart;
use std::path::PathBuf;
use std::rc::Rc;

/// The window's size, and the least one that shows something of a file.
const SIZE: Size<Pixels> = size(px(900.), px(680.));
const LEAST: Size<Pixels> = size(px(360.), px(280.));
/// Each keeps what it shows in memory.
const MOST: usize = 12;

/// The windows that are open.
#[derive(Default)]
struct Windows(Vec<(AnyWindowHandle, WeakEntity<PreviewWindow>)>);

impl Global for Windows {}

/// Has the pane and Quick Look offer the window.
pub(crate) fn init(cx: &mut App) {
    apart::use_windows(cx, Rc::new(open));
}

/// Shows the preview of `entry`. If the file has a window already, that one comes to the front.
pub(crate) fn open(entry: &FileEntry, over: &mut Window, cx: &mut App) {
    let open = all_open(cx);
    // Windows takes a path in any case for the same file.
    let shown = open
        .iter()
        .find(|(path, _)| path.as_os_str().eq_ignore_ascii_case(&entry.path));
    if let Some((_, shown)) = shown
        && shown.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    if open.len() >= MOST {
        let full = Notification::info(t!("Close one of them first."));
        over.push_notification(full.title(t!("There are twelve preview windows already")), cx);
        return;
    }
    let grown = interface_size::times();
    let screen = over.display(cx);
    let wanted = size(SIZE.width * grown, SIZE.height * grown);
    // All of it is on the screen, however small that is.
    let size = screen.as_ref().map_or(wanted, |screen| {
        let there = screen.visible_bounds().size;
        size(wanted.width.min(there.width), wanted.height.min(there.height))
    });
    let at = Bounds::centered_at(over.bounds().center(), size).origin;
    let bounds = match &screen {
        Some(screen) => placed(at, size, screen.visible_bounds()),
        None => Bounds::new(at, size),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(entry.name.clone().into()),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(LEAST),
        display_id: screen.map(|screen| screen.id()),
        ..TitleBar::window_options()
    };
    let opened = crate::open_clear(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| PreviewWindow::new(entry, |_| launch::bring_to_front(), window, cx))
    });
    let (window, view) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't open the window of a preview: {error:#}"));
            return;
        }
    };
    let id = view.entity_id();
    cx.observe_release(&view, move |_, cx| {
        cx.default_global::<Windows>()
            .0
            .retain(|(_, view)| view.entity_id() != id);
    })
    .detach();
    cx.default_global::<Windows>().0.push((window, view.downgrade()));
}

/// Where the file of each open window is, and the window.
fn all_open(cx: &mut App) -> Vec<(PathBuf, AnyWindowHandle)> {
    let open = cx.default_global::<Windows>().0.clone();
    open.into_iter()
        .filter_map(|(window, view)| Some((view.upgrade()?.read(cx).path().to_path_buf(), window)))
        .collect()
}

/// The main window is gone: these go with it.
pub(crate) fn close_all(cx: &mut App) {
    for (_, window) in all_open(cx) {
        window.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Where the file of each open window is.
#[cfg(test)]
pub(crate) fn shown(cx: &mut App) -> Vec<PathBuf> {
    all_open(cx).into_iter().map(|(path, _)| path).collect()
}

/// The window of the file at `path`.
#[cfg(test)]
pub(crate) fn window_of(path: &std::path::Path, cx: &mut App) -> Option<AnyWindowHandle> {
    let mut open = all_open(cx).into_iter();
    open.find(|(shown, _)| shown == path).map(|(_, window)| window)
}
