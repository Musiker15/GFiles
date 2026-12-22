//! What GFiles keeps of its look that Glint has no place for: how wide the sidebar is and whether it shows, whether the
//! toolbar does, and how high the rows are. It is a file beside Glint's saved state, read before the first frame and
//! written once nothing has changed for a moment.

use crate::NAME;
use crate::window::FilesWindow;
use fg_views::layout_menu::{row_size, set_row_size};
use fg_views::sidebar;
use glint_explorer::persistence;
use glint_explorer::platform::secondary;
use glint_kit::kit::prelude::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The file, beside `state.json`.
const FILE: &str = "gfiles.json";
/// How long nothing has to change before it is written, so dragging the sidebar's edge writes once.
const QUIET: Duration = Duration::from_millis(500);

/// What is kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub(crate) sidebar_width: f32,
    pub(crate) sidebar_open: bool,
    pub(crate) toolbar_shown: bool,
    /// The step of the lists' rows, 1 to 5.
    pub(crate) row_size: usize,
}

impl Default for Look {
    /// Files' own: a sidebar of 255 px (`AppearanceSettingsService.cs`, `SidebarWidth`), and rows of 36 px.
    fn default() -> Self {
        Self {
            sidebar_width: 255.,
            sidebar_open: true,
            toolbar_shown: true,
            row_size: 2,
        }
    }
}

/// The look as it was read or last written, and where it goes.
struct Kept {
    look: Look,
    /// None where nothing may be written: another window's process, or a measured run.
    file: Option<PathBuf>,
    /// The look now, where it is another one than was written.
    waiting: Option<Look>,
    /// Writes it soon.
    soon: Option<Task<()>>,
}

impl Global for Kept {}

/// What `bytes` say, each part on its own: one that is missing or makes no sense is Files' own.
pub(crate) fn parse(bytes: &[u8]) -> Look {
    let read: Value = serde_json::from_slice(bytes).unwrap_or_default();
    let own = Look::default();
    let flag = |key: &str, own: bool| read.get(key).and_then(Value::as_bool).unwrap_or(own);
    Look {
        sidebar_width: read
            .get("sidebar_width")
            .and_then(|value| serde_json::from_value::<f32>(value.clone()).ok())
            .filter(|width| width.is_finite())
            .unwrap_or(own.sidebar_width),
        sidebar_open: flag("sidebar_open", own.sidebar_open),
        toolbar_shown: flag("toolbar_shown", own.toolbar_shown),
        row_size: read
            .get("row_size")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or(own.row_size),
    }
}

/// Reads the look and gives it to the sidebar and the lists. Before the first window.
pub(crate) fn init(cx: &mut App) {
    init_at(cx, persistence::state_path().map(|state| state.with_file_name(FILE)));
    cx.on_app_quit(|cx| {
        flush(cx);
        std::future::ready(())
    })
    .detach();
}

/// [`init`] with the file at `file`.
pub(crate) fn init_at(cx: &mut App, file: Option<PathBuf>) {
    let bytes = file.as_ref().and_then(|file| std::fs::read(file).ok());
    let mut look = parse(&bytes.unwrap_or_default());
    // Each keeps within its own bounds, which are then what is kept.
    sidebar::set_width(cx, px(look.sidebar_width));
    set_row_size(cx, look.row_size);
    look.sidebar_width = f32::from(sidebar::width(cx));
    look.row_size = row_size(cx);
    cx.set_global(Kept {
        look,
        file: file.filter(|_| !secondary::is_secondary()),
        waiting: None,
        soon: None,
    });
}

/// Writes nothing from now on: a measured run leaves the app as it found it.
pub(crate) fn leave_alone(cx: &mut App) {
    if cx.has_global::<Kept>() {
        cx.global_mut::<Kept>().file = None;
    }
}

/// The look a new window starts with.
pub(crate) fn of_start(cx: &App) -> Look {
    cx.try_global::<Kept>()
        .map_or_else(Look::default, |kept| kept.waiting.unwrap_or(kept.look))
}

/// Takes in how `window` looks now, and writes it soon if that is new. Drawn, every window says so: whatever changed
/// it draws the window again.
pub(crate) fn follow(window: &FilesWindow, cx: &mut App) {
    let look = Look {
        sidebar_width: f32::from(sidebar::width(cx)),
        sidebar_open: window.sidebar_shown,
        toolbar_shown: window.toolbar_shown,
        row_size: row_size(cx),
    };
    let Some(kept) = cx.try_global::<Kept>() else { return };
    if kept.file.is_none() || look == kept.waiting.unwrap_or(kept.look) {
        return;
    }
    let soon = cx.spawn(async move |cx| {
        cx.background_executor().timer(QUIET).await;
        if let Some((file, look)) = cx.update(take) {
            cx.background_spawn(async move { write(&file, look) }).await;
        }
    });
    let kept = cx.global_mut::<Kept>();
    kept.waiting = Some(look);
    kept.soon = Some(soon);
}

/// Writes the look now, if it changed since it was written, and waits for it: for the app's end.
pub(crate) fn flush(cx: &mut App) {
    if let Some((file, look)) = take(cx) {
        write(&file, look);
    }
}

/// The look to write and where, once.
fn take(cx: &mut App) -> Option<(PathBuf, Look)> {
    if !cx.has_global::<Kept>() {
        return None;
    }
    let kept = cx.global_mut::<Kept>();
    let look = kept.waiting.take()?;
    kept.look = look;
    Some((kept.file.clone()?, look))
}

fn write(file: &Path, look: Look) {
    let text = json!({
        "sidebar_width": look.sidebar_width,
        "sidebar_open": look.sidebar_open,
        "toolbar_shown": look.toolbar_shown,
        "row_size": look.row_size,
    });
    if let Err(error) = persistence::write_atomic(file, format!("{text:#}\n").as_bytes()) {
        glint_core::crash::note(format_args!("{NAME} couldn't keep the window's look: {error}"));
    }
}
