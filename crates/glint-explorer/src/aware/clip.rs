//! Watching the clipboard.
//!
//! Windows counts clipboard changes; asking for the count is free, reading what is on it is not, so the entity
//! looks at the count a little under twice a second and reads only when it moved.

use super::{Aware, try_shared};
use crate::core_bridge;
use crate::kit::prelude::*;
use glint_core::fsx::on_other_computer;
use glint_core::{recycle, shell};
use glint_model::aware::{Clip, ClipboardMode};
use glint_model::paths::{base_name, into_text, is_in_recycle_bin, parent_path};
use std::path::PathBuf;
use std::time::Duration;

/// How often the count is looked at.
pub(super) const EVERY: Duration = Duration::from_millis(700);
/// How many names a [`Clip::Files`] keeps.
const NAMES: usize = 5;

/// The task that runs for the life of the entity.
pub(super) fn watch(cx: &mut Context<Aware>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(EVERY).await;
            let looked = this.update(cx, |this, cx| {
                // Only while a window of the app is in front: nobody sees the answer otherwise.
                if cx.active_window().is_some() {
                    this.look_at_clipboard(cx);
                }
            });
            if looked.is_err() {
                return;
            }
        }
    })
}

impl Aware {
    /// Reads what is on the clipboard, if it changed since the last reading. A list that offers it asks as it opens: it
    /// may have been copied in another app a moment ago.
    pub fn look_at_clipboard(&mut self, cx: &mut Context<Self>) {
        let seq = (self.sources.clip_seq)();
        if self.clip_seen == Some(seq) {
            return;
        }
        self.clip_seen = Some(seq);
        let reading = (self.sources.clip)(cx);
        // This ends a reading still going, which can take seconds: whether a path is there is asked of a disk that may
        // be asleep.
        self.clip_reading = Some(cx.spawn(async move |this, cx| {
            let clip = reading.await;
            this.update(cx, |this, cx| {
                if this.clip == clip {
                    return;
                }
                this.clip = clip;
                cx.notify();
                // Text that is a checksum: whatever is selected is compared with it from now on.
                if this.copied().is_some() {
                    this.look_at_selection(cx);
                }
            })
            .ok();
        }));
    }
}

/// What is on the clipboard now, for a key or a click that acts on it: [`Aware::clip`] can be a moment behind.
pub fn clip_now(cx: &mut App) -> Task<Clip> {
    let Some(aware) = try_shared(cx) else {
        return Task::ready(Clip::Empty);
    };
    let read = aware.read(cx).sources.clip.clone();
    read(cx)
}

/// What is on the clipboard now, from Windows: files first, then what a paste would make a file of.
pub(super) fn read(cx: &mut App) -> Task<Clip> {
    let Some(main) = core_bridge::main_window(cx) else {
        return Task::ready(Clip::Empty);
    };
    cx.background_spawn(async move {
        let files = core_bridge::call(shell::clipboard_get_files(main.clone())).await;
        // Paste's tooltip shows these files by name, with the folder they came from.
        // Those of the Recycle Bin by the names they had. That they are there says nothing of a folder they came from.
        if let Ok(Some(files)) = &files
            && files.paths.iter().any(|path| is_in_recycle_bin(path))
        {
            let names = core_bridge::call(recycle::names_before(to_name(&files.paths))).await;
            let names: Vec<String> = names.unwrap_or_default().into_iter().map(into_text).collect();
            return restorable(files.paths.len(), files.mode, names);
        }
        if let Ok(Some(files)) = files
            && let paths = files.paths.into_iter().map(into_text).collect::<Vec<_>>()
            && let Some(clip) = files_clip(&paths, files.mode)
        {
            return clip;
        }
        // One that stays busy is taken for empty, which Paste says nothing of.
        core_bridge::call(shell::clipboard_kind(main)).await.unwrap_or_default()
    })
}

/// Those of `paths`, items of the Recycle Bin, that are looked at for their names. Any program can say that there are some,
/// and no server is asked only as it says so.
pub(super) fn to_name(paths: &[PathBuf]) -> Vec<PathBuf> {
    let here = |path: &&PathBuf| !on_other_computer(&into_text(path));
    paths.iter().take(NAMES).filter(here).cloned().collect()
}

/// `count` items cut in the Recycle Bin, the first of which had these `names`.
pub(super) fn restorable(count: usize, mode: ClipboardMode, names: Vec<String>) -> Clip {
    if names.is_empty() {
        return Clip::Empty;
    }
    Clip::Files {
        count,
        mode,
        from: None,
        names,
    }
}

/// Files copied or cut: how many, the first names, and the folder they all share. None when there are none.
pub(super) fn files_clip(paths: &[String], mode: ClipboardMode) -> Option<Clip> {
    let first = paths.first()?;
    let parent = parent_path(first);
    let shared = paths.iter().all(|path| parent_path(path).eq_ignore_ascii_case(&parent));
    Some(Clip::Files {
        count: paths.len(),
        mode,
        from: shared.then_some(parent),
        names: paths
            .iter()
            .take(NAMES)
            .map(|path| base_name(path).to_string())
            .collect(),
    })
}
