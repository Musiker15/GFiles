//! Cut, copy and paste.
//!
//! Files go on the clipboard the way File Explorer puts them, so they paste there too, and files copied there
//! paste here. Cut items show dimmed until pasted ([`Explorer::cut_paths`]). A paste is a copy or move through
//! Windows' file engine (or the copy queue where Settings say so). Files that another program has there without a path are
//! written to disk first, and with no files at all, a picture or text on the clipboard becomes a new file.

use super::archive::{fetching, unstage};
use super::archive_types::Promise;
use super::change_archive::{Ground, refused};
use super::model::Explorer;
use super::nav::same_item;
use super::ops::{keeper_of, listed_by, notify_failed, queues, run_op_busy};
use super::ops_types::{ArchiveJob, ClipboardFiles, ClipboardMode, Failing, FileOp, JobKind, OpNotice, Working};
use super::queue::{Asker, queue_take};
use super::source::Source;
use super::types::{ExplorerEvent, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::fsx::{Unreported, unreported};
use glint_model::entries::child_path;
use glint_model::paths::{base_name, into_text, is_folder_path, is_in_recycle_bin, name_there};
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Explorer {
    /// Paths cut to the clipboard here, shown dimmed until pasted (`cut`).
    ///
    /// While a tab's order is frozen this also holds the items that went from it (`freeze.rs`): their rows stay,
    /// dimmed the same way.
    #[must_use]
    pub fn cut_paths(&self) -> &Arc<HashSet<PathBuf>> {
        self.freezes.dim().unwrap_or(&self.ops.cut)
    }

    fn set_cut(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        let next: HashSet<PathBuf> = paths.into_iter().collect();
        if *self.ops.cut == next {
            return;
        }
        self.ops.cut = Arc::new(next);
        self.freezes.refresh_dim(&self.ops.cut);
        cx.emit(ExplorerEvent::CutChanged);
        cx.notify();
    }

    /// Ctrl+C and Ctrl+X: puts `paths` on the clipboard, copied or cut as `mode` says. Cut items show dimmed. From
    /// an archive, files are extracted first ([`ArchiveJob::ToClipboard`]); they can't be cut, and neither can a share
    /// itself. The Recycle Bin and folders Windows keeps closed say so instead.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_to_clipboard(&mut self, paths: Vec<PathBuf>, mode: ClipboardMode, cx: &mut Context<Self>) -> Task<()> {
        if paths.is_empty() {
            return Task::ready(());
        }
        if mode == ClipboardMode::Cut && self.closed_of(None) {
            self.closed_notice(None, cx);
            return Task::ready(());
        }
        if mode == ClipboardMode::Cut && Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        // They can be cut, for a paste in Glint ([`Explorer::restore_into`]).
        if mode == ClipboardMode::Copy && (self.recycle_bin_of(None) || recycled(&paths)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if self.archive_of(None).is_some() {
            match mode {
                ClipboardMode::Cut => Self::read_only_notice(cx),
                ClipboardMode::Copy => {
                    // Extracted first: the clipboard carries files. Pasting (here or in File Explorer) copies them.
                    // Paths inside an archive are text.
                    let paths = paths.into_iter().map(into_text).collect();
                    cx.emit(ExplorerEvent::FromArchive(ArchiveJob::ToClipboard { paths }));
                }
            }
            return Task::ready(());
        }
        let setting = self.source.clipboard_set_files(paths.clone(), mode);
        cx.spawn(async move |this, cx| {
            let result = setting.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => {
                    let cut = match mode {
                        ClipboardMode::Cut => paths.clone(),
                        ClipboardMode::Copy => Vec::new(),
                    };
                    this.set_cut(cut, cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::OnClipboard {
                        count: paths.len(),
                        mode,
                    }));
                }
                Err(error) => cx.emit(ExplorerEvent::Operation(OpNotice::Failed {
                    what: Failing::Clipboard,
                    message: error.to_string(),
                })),
            })
            .ok();
        })
    }

    /// Files extracted from an archive for the clipboard are on it: the second half of
    /// [`ArchiveJob::ToClipboard`]. They are copies, so nothing shows as cut.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copied_staged(&mut self, staged: Vec<PathBuf>, cx: &mut Context<Self>) -> Task<()> {
        let count = staged.len();
        let setting = self.source.clipboard_set_files(staged, ClipboardMode::Copy);
        cx.spawn(async move |this, cx| {
            let result = setting.await;
            this.update(cx, |this, cx| match result {
                Ok(()) => {
                    this.set_cut(Vec::new(), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::OnClipboard {
                        count,
                        mode: ClipboardMode::Copy,
                    }));
                }
                Err(error) => cx.emit(ExplorerEvent::Operation(OpNotice::Failed {
                    what: Failing::Clipboard,
                    message: error.to_string(),
                })),
            })
            .ok();
        })
    }

    /// Ctrl+V: pastes files copied or cut here or in File Explorer into `dest` (the open folder by default)
    /// (`paste`), and those that another program has for it without a path. With no files on the clipboard, a picture or
    /// text on it becomes a new file named in place.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn paste(&mut self, dest: Option<&Path>, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.map_or_else(|| self.current_dest(), Path::to_path_buf);
        if let Ground::Inside(archive) = self.ground(&dest) {
            return self.paste_into_archive(archive, dest, cx);
        }
        let Some(tab) = self.paste_target(&dest, cx) else {
            return Task::ready(());
        };
        let reading = self.source.clipboard_get_files();
        cx.spawn(async move |this, cx| {
            let files = match reading.await {
                Ok(files) => files,
                Err(error) => return notify_failed(&this, cx, Failing::ReadClipboard, error),
            };
            match files.filter(|f| !f.paths.is_empty()) {
                Some(files) => paste_files(&this, cx, files, dest, tab).await,
                None => paste_the_rest(&this, cx, dest, tab).await,
            }
        })
    }

    /// Paste into the folder `dest` of `archive`: always a copy, so what was cut stays where it is, and stays cut for a
    /// paste elsewhere.
    fn paste_into_archive(&mut self, archive: PathBuf, dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let reading = self.source.clipboard_get_files();
        cx.spawn(async move |this, cx| {
            let files = match reading.await {
                Ok(files) => files,
                Err(error) => return notify_failed(&this, cx, Failing::ReadClipboard, error),
            };
            let files = files.filter(|f| !f.paths.is_empty());
            let promised = files.is_none()
                && this
                    .read_with(cx, |this, _| this.source.clipboard_promises())
                    .unwrap_or(false);
            if promised {
                return put_fetched(&this, cx, Promise::Copied, archive, dest).await;
            }
            let putting = this.update(cx, |this, cx| {
                if let Some(files) = files {
                    if recycled(&files.paths) {
                        Self::recycled_notice(cx);
                        return Task::ready(false);
                    }
                    return this.put_into(archive, dest, files.paths, cx);
                }
                cx.emit(ExplorerEvent::Operation(OpNotice::NoFilesOnClipboard));
                Task::ready(false)
            });
            if let Ok(putting) = putting {
                putting.await;
            }
        })
    }

    /// Where a paste goes when no folder is given: the active tab's location as a path, every unit kept, or the folder
    /// of a library that gets what is put into it.
    pub(super) fn current_dest(&self) -> PathBuf {
        glint_model::merged::target(&self.current_location().to_path_buf())
    }

    /// Checks that `dest` can be pasted into, saying why not if it can't; the active tab's id if it can.
    pub(super) fn paste_target(&mut self, dest: &Path, cx: &mut Context<Self>) -> Option<TabId> {
        let tab = self.active_tab_id();
        if !pastes_into(dest) || Self::kept_notice(listed_by(dest), cx) {
            return None;
        }
        let here = self
            .tabs
            .get(&tab)
            .is_some_and(|t| same_item(dest, Path::new(&t.location.os_text())));
        let ground = self.ground(dest);
        if ground != Ground::Disk {
            refused(&ground, cx);
            return None;
        }
        if here && self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return None;
        }
        Some(tab)
    }

    /// Paste with the copy queue: what's on the clipboard copied (or, cut, moved) into `dest` in turn, with Pause
    /// and Resume, and checked after copying (Settings → Copying and deleting). What the queue doesn't do is pasted as ever
    /// (`queues`).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn paste_queued(&mut self, dest: Option<&Path>, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.map_or_else(|| self.current_dest(), Path::to_path_buf);
        if !pastes_into(&dest) || Self::kept_notice(listed_by(&dest), cx) {
            return Task::ready(());
        }
        match self.ground(&dest) {
            Ground::Disk => {}
            Ground::Inside(archive) => return self.paste_into_archive(archive, dest, cx),
            ground @ Ground::ReadOnly => {
                refused(&ground, cx);
                return Task::ready(());
            }
        }
        let reading = self.source.clipboard_get_files();
        cx.spawn(async move |this, cx| {
            let files = match reading.await {
                Ok(files) => files,
                Err(error) => return notify_failed(&this, cx, Failing::ReadClipboard, error),
            };
            let Some(files) = files.filter(|f| !f.paths.is_empty()) else {
                // The queue has nothing to do for files that their program has yet to make: they come once, by a paste.
                let pasting = this.update(cx, |this, cx| {
                    if this.source.clipboard_promises() {
                        return Some(this.paste(Some(&dest), cx));
                    }
                    cx.emit(ExplorerEvent::Operation(OpNotice::NoFilesOnClipboard));
                    None
                });
                if let Ok(Some(pasting)) = pasting {
                    pasting.await;
                }
                return;
            };
            let kind = match files.mode {
                ClipboardMode::Cut => JobKind::Move,
                ClipboardMode::Copy => JobKind::Copy,
            };
            let is_staged = |this: &Self| files.paths.iter().any(|path| this.source.is_staged(path));
            // What came out of an archive may go before the queue is done with it, and the queue brings nothing back from the
            // Recycle Bin.
            // What the queue doesn't do is pasted as ever.
            if recycled(&files.paths)
                || !queues(&files.paths, &dest)
                || this.read_with(cx, |this, _| is_staged(this)).unwrap_or(false)
            {
                if let Ok(pasting) = this.update(cx, |this, cx| this.paste(Some(&dest), cx)) {
                    pasting.await;
                }
                return;
            }
            match queue_take(&this, cx, kind, files.paths, dest, Asker::User).await {
                Ok(()) if files.mode == ClipboardMode::Cut => forget_cut(&this, cx).await,
                Ok(()) => {}
                // A cut the queue won't take moved nothing: it stays on the clipboard for a paste elsewhere.
                Err(error) => notify_failed(&this, cx, Failing::Queue(kind), error),
            }
        })
    }
}

impl Explorer {
    /// Paste as link: what is on the clipboard linked into `dest` (the open folder by default) instead of copied: a
    /// junction for a folder, a hardlink for a file on the same drive, a shortcut across drives. Nothing on the
    /// clipboard moves, even a cut. Every link made is a step of its own for Ctrl+Z, which removes the link only.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn paste_as_links(&mut self, dest: Option<&Path>, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.map_or_else(|| self.current_dest(), Path::to_path_buf);
        let Some(tab) = self.paste_target(&dest, cx) else {
            return Task::ready(());
        };
        let reading = self.source.clipboard_get_files();
        cx.spawn(async move |this, cx| {
            let files = match reading.await {
                Ok(files) => files.filter(|f| !f.paths.is_empty()),
                Err(error) => return notify_failed(&this, cx, Failing::ReadClipboard, error),
            };
            let Some(files) = files else {
                this.update(cx, |_, cx| {
                    cx.emit(ExplorerEvent::Operation(OpNotice::NoFilesOnClipboard));
                })
                .ok();
                return;
            };
            if recycled(&files.paths) {
                this.update(cx, |_, cx| Self::recycled_notice(cx)).ok();
                return;
            }
            let links = link_into(&this, cx, files.paths, &dest, |_| Failing::Link).await;
            if links.is_empty() {
                return;
            }
            let navigation = this
                .update(cx, |this, cx| this.show_again(tab, &dest, links, cx))
                .ok()
                .flatten();
            if let Some(navigation) = navigation {
                navigation.await;
            }
        })
    }
}

/// Whether `paths` are of items in the Recycle Bin, which only a paste into a folder of a disk takes.
fn recycled(paths: &[PathBuf]) -> bool {
    paths.iter().any(|path| is_in_recycle_bin(path))
}

/// Copies `files`, or moves them when they were cut, into `dest`, and selects them there while `tab` still shows it.
async fn paste_files(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, files: ClipboardFiles, dest: PathBuf, tab: TabId) {
    let ClipboardFiles { paths: sources, mode } = files;
    if recycled(&sources) {
        let restoring = this.update(cx, |this, cx| this.restore_into(sources, &dest, cx));
        if let Ok(restoring) = restoring
            && restoring.await
        {
            forget_cut(this, cx).await;
        }
        return;
    }
    let count = sources.len();
    let names = sources.iter().map(|path| name_there(path).unwrap_or_default());
    let select: Vec<PathBuf> = names.map(|name| child_path(&dest, name)).collect();
    let to = dest.clone();
    let (op, working) = match mode {
        ClipboardMode::Cut => (FileOp::Move { sources, dest: to }, Working::Moving(count)),
        ClipboardMode::Copy => (FileOp::Copy { sources, dest: to }, Working::Copying(count)),
    };
    let done = match run_op_busy(this, cx, op, working).await {
        Ok(done) => done,
        Err(error) => return notify_failed(this, cx, Failing::Paste, error),
    };
    if done && mode == ClipboardMode::Cut {
        forget_cut(this, cx).await;
    }
    let navigation = this.update(cx, |this, cx| this.show_again(tab, &dest, select, cx));
    if let Ok(Some(navigation)) = navigation {
        navigation.await;
    }
}

/// Ctrl+V with no files on disk on the clipboard. Those that another program has for it are written into a folder of
/// Glint's own and pasted from there like any others. With none, the picture or text on it becomes a new file.
async fn paste_the_rest(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, dest: PathBuf, tab: TabId) {
    let Ok(source) = this.update(cx, |this, _| this.source.clone()) else {
        return;
    };
    if !source.clipboard_promises() {
        return paste_as_file(this, cx, &*source, dest, tab).await;
    }
    let Ok(staged) = fetching(this, cx, Promise::Copied).await else {
        return;
    };
    let files = ClipboardFiles {
        // The staged copies are named as text.
        paths: staged.paths.iter().map(PathBuf::from).collect(),
        mode: ClipboardMode::Copy,
    };
    paste_files(this, cx, files, dest, tab).await;
    unstage(&*source, &staged.folder).await;
}

/// Puts the files that another program has for the app without a path (`promise`) into the folder `dest` of `archive`.
pub(super) async fn put_fetched(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    promise: Promise,
    archive: PathBuf,
    dest: PathBuf,
) {
    let Ok(staged) = fetching(this, cx, promise).await else {
        return;
    };
    // The staged copies are named as text.
    let paths = staged.paths.iter().map(PathBuf::from).collect();
    let putting = this.update(cx, |this, cx| {
        (this.source.clone(), this.put_into(archive, dest, paths, cx))
    });
    // Not done can mean that names are taken there and the answer is still to come, which needs the files. What is left
    // of them goes with the app.
    if let Ok((source, putting)) = putting
        && putting.await
    {
        unstage(&*source, &staged.folder).await;
    }
}

/// Links `sources` into `dest`, each link a step of its own for Ctrl+Z, and tells what was linked and what wasn't,
/// `failing` naming the failure from how many items weren't linked. Returns the links made: none from a phone or to one,
/// which is said.
pub(super) async fn link_into(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    sources: Vec<PathBuf>,
    dest: &Path,
    failing: impl FnOnce(usize) -> Failing,
) -> Vec<PathBuf> {
    let count = sources.len();
    let linking = this.update(cx, |this, cx| {
        let is_refused = Explorer::device_notice(&sources, cx) || Explorer::device_notice(&[dest], cx);
        (!is_refused).then(|| this.source.paste_as_links(sources, dest.to_path_buf()))
    });
    let Ok(Some(linking)) = linking else {
        return Vec::new();
    };
    let report = match linking.await {
        Ok(report) => report,
        Err(error) => {
            notify_failed(this, cx, failing(count), error);
            return Vec::new();
        }
    };
    this.update(cx, |this, cx| {
        let links: Vec<PathBuf> = report.made.iter().map(|made| made.path.clone()).collect();
        let mut last = None;
        for (made, link) in report.made.iter().zip(&links) {
            // A clone is a file of its own that may have been changed since: back to the Recycle Bin, as a pasted
            // copy goes. A link is only taken away (see glint_core::links).
            let undo = match made.kind {
                glint_core::links::Kind::Clone => UndoAction::Recycle(vec![link.clone()]),
                _ => UndoAction::RemoveLinks(vec![link.clone()]),
            };
            last = Some(this.remember_undo(UndoWhat::Link(base_name(&into_text(&made.path)).to_owned()), undo, cx));
        }
        if !report.made.is_empty() {
            cx.emit(ExplorerEvent::Operation(OpNotice::Linked {
                count: report.made.len(),
                dest: dest.to_path_buf(),
                undo: last.filter(|_| report.made.len() == 1),
            }));
        }
        if !report.failed.is_empty() {
            // Up to three reasons, as the copy queue's errors do.
            let detail = report
                .failed
                .iter()
                .take(3)
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>();
            cx.emit(ExplorerEvent::Operation(OpNotice::Failed {
                what: failing(report.failed.len()),
                message: detail.join("\n"),
            }));
        }
        links
    })
    .unwrap_or_default()
}

/// Whether files can be pasted into `dest`: any folder, but none of Glint's places (This PC, the Recycle Bin, Recent,
/// the Gallery), which are named by text.
fn pastes_into(dest: &Path) -> bool {
    dest.to_str().is_none_or(is_folder_path)
}

/// What was cut has been pasted: it shows normal again, and the clipboard is emptied.
async fn forget_cut(this: &WeakEntity<Explorer>, cx: &mut AsyncApp) {
    let Ok(source) = this.update(cx, |this, cx| {
        this.set_cut(Vec::new(), cx);
        this.source.clone()
    }) else {
        return;
    };
    // Files still on the clipboard would be moved again by the next paste, which then fails and says so.
    unreported(source.clipboard_clear().await, Unreported::NextStepReports);
}

/// Paste with no files on the clipboard: its picture or its text as a new file in `dest` (`"Pasted image <date>.png"`,
/// `"Pasted text <date>.txt"`), selected to be named in the folder shown, and Undo recycles it.
async fn paste_as_file(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, source: &dyn Source, dest: PathBuf, tab: TabId) {
    let made = match source.clipboard_paste_file(&dest).await {
        Ok(Some(made)) => made,
        Ok(None) => {
            this.update(cx, |_, cx| cx.emit(ExplorerEvent::Operation(OpNotice::NothingToPaste)))
                .ok();
            return;
        }
        Err(error) => return notify_failed(this, cx, Failing::Paste, error),
    };
    let navigation = this
        .update(cx, |this, cx| {
            this.remember_made(UndoWhat::Paste(base_name(&into_text(&made)).to_owned()), &made, cx);
            let shown = this.show_again(tab, &dest, vec![made.clone()], cx);
            if shown.is_none() {
                cx.emit(ExplorerEvent::Operation(OpNotice::PastedInto {
                    made: made.clone(),
                    dest: dest.clone(),
                }));
            }
            shown
        })
        .ok()
        .flatten();
    // Named in place once it is shown: not if the person has moved on meanwhile.
    if let Some(navigation) = navigation
        && navigation.await
    {
        this.update(cx, |this, cx| this.rename_made(tab, &made, cx)).ok();
    }
}
