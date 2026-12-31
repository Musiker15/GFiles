//! The windows for databases of `SQLite`: one for each file, beside the main window.

mod history;

use crate::properties::placed;
use fg_views::database::{DatabaseWindow, Host, sweep_copies};
use glint_core::locks::who_locks_now;
use glint_explorer::core_bridge;
use glint_explorer::platform::pickers::{self, Filter, Options};
use glint_kit::kit::prelude::*;
use glint_kit::{interface_size, t, theme};
use glint_model::file_types::{DELIMITED, WORKBOOKS};
use glint_model::paths::{into_text, is_network_path, parent_path};
use glint_views::components::preview::sheet;
use glint_win::volumes::{DriveType, drive_type};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// The window's size, and the least one that a table can be read in.
const SIZE: Size<Pixels> = size(px(1180.), px(720.));
const LEAST: Size<Pixels> = size(px(640.), px(400.));

/// The windows that are open.
#[derive(Default)]
struct Windows(Vec<(AnyWindowHandle, WeakEntity<DatabaseWindow>)>);

impl Global for Windows {}

/// Has the preview of a database open the window.
pub(crate) fn init(cx: &mut App) {
    let words = || t!("Edit database");
    sheet::use_databases(cx, words, Rc::new(open));
    if let Some(folder) = copies() {
        cx.background_spawn(async move { sweep_copies(&folder, SystemTime::now()) })
            .detach();
    }
}

/// The folder for the copies that are made before a database is written to.
fn copies() -> Option<PathBuf> {
    let data = glint_core::host::PathResolver.app_data_dir().ok()?;
    Some(data.join("database-copies"))
}

/// The file with what was run on each database.
fn history_file() -> Option<PathBuf> {
    let data = glint_core::host::PathResolver.app_data_dir().ok()?;
    Some(data.join(history::FILE))
}

/// Shows the database at `path`. If it has a window already, that one comes to the front.
pub(crate) fn open(path: PathBuf, over: &mut Window, cx: &mut App) {
    if let Some(shown) = window_of(&path, cx)
        && shown.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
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
            title: Some(title(&path)),
            ..TitleBar::title_bar_options()
        }),
        window_background: theme::window_background(cx),
        window_min_size: Some(LEAST),
        display_id: screen.map(|screen| screen.id()),
        ..TitleBar::window_options()
    };
    let opened = crate::open_clear(options, cx, move |window, cx| {
        interface_size::apply(window, cx);
        let host = Rc::new(Shell(path.clone()));
        cx.new(|cx| DatabaseWindow::new(path, host, window, cx))
    });
    let (window, view) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            glint_core::crash::note(format_args!("couldn't open the window of a database: {error:#}"));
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

/// The name of the file, as the taskbar shows it.
#[expect(clippy::disallowed_methods, reason = "it is shown, and names no file")]
fn title(path: &Path) -> SharedString {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

/// What each open window shows.
fn all_open(cx: &mut App) -> Vec<(PathBuf, AnyWindowHandle)> {
    let open = cx.default_global::<Windows>().0.clone();
    open.into_iter()
        .filter_map(|(window, view)| Some((view.upgrade()?.read(cx).path().to_path_buf(), window)))
        .collect()
}

/// The window that shows the database at `path` already.
fn window_of(path: &Path, cx: &mut App) -> Option<AnyWindowHandle> {
    let mut open = all_open(cx).into_iter();
    // Windows takes a path in any case for the same file.
    open.find(|(shown, _)| shown.as_os_str().eq_ignore_ascii_case(path))
        .map(|(_, window)| window)
}

/// The main window is gone: these go with it.
pub(crate) fn close_all(cx: &mut App) {
    for (_, window) in all_open(cx) {
        window.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// What each open window shows.
#[cfg(test)]
pub(crate) fn shown(cx: &mut App) -> Vec<PathBuf> {
    all_open(cx).into_iter().map(|(path, _)| path).collect()
}

/// The app, as the window of the database at this path sees it.
struct Shell(PathBuf);

impl Host for Shell {
    fn save_as(&self, name: &str, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>> {
        let options = Options::new()
            .title(t!("Save as a file"))
            .start(parent_path(&into_text(self.0.clone())))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::save_file(options, name);
        window.spawn(cx, async move |cx| pickers::chosen(picked, cx).await.map(PathBuf::from))
    }

    fn open_rows(&self, window: &mut Window, cx: &mut App) -> Task<Option<PathBuf>> {
        let kinds: Vec<&str> = DELIMITED.iter().chain(WORKBOOKS).copied().chain(["txt"]).collect();
        let options = Options::new()
            .title(t!("Import rows"))
            .start(parent_path(&into_text(self.0.clone())))
            .filter(Filter::new(t!("Tables and texts"), &kinds))
            .filter(Filter::new(t!("All files"), &["*"]))
            .owner(core_bridge::hwnd_of(window));
        let picked = pickers::open_file(options);
        window.spawn(cx, async move |cx| pickers::chosen(picked, cx).await.map(PathBuf::from))
    }

    fn copies(&self) -> Option<PathBuf> {
        copies()
    }

    fn is_remote(&self, path: &Path) -> bool {
        let on_drive = |path: &Path| {
            path.ancestors()
                .last()
                .is_some_and(|root| drive_type(root) == DriveType::Remote)
        };
        is_network_path(&into_text(path.to_path_buf())) || on_drive(path)
    }

    fn history(&self, path: &Path) -> Vec<String> {
        history_file().map_or_else(Vec::new, |file| history::of(&file, path))
    }

    fn keep_history(&self, path: &Path, history: Vec<String>, _: &mut App) {
        if let Some(file) = history_file()
            && let Err(error) = history::keep(&file, path, history)
        {
            glint_core::crash::note(format_args!("couldn't keep what was run on a database: {error}"));
        }
    }

    fn holders(&self, path: &Path, cx: &mut App) -> Task<Vec<String>> {
        let paths = vec![path.to_path_buf()];
        cx.background_spawn(async move {
            let report = who_locks_now(&paths);
            report.map_or_else(
                |_| Vec::new(),
                |report| report.processes.into_iter().map(|process| process.name).collect(),
            )
        })
    }
}
