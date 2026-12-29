//! The Recycle Bin: Restore, Delete for good and Empty.
//!
//! What's in the bin is restored or deleted for good, never opened or changed where it is (the file list says
//! so). Restore puts each item back into the folder it was deleted from, made again if it's gone, with Undo. What to do
//! with one whose name is taken there is asked ([`Ask::Taken`]). Deleting for good is asked first ([`Ask::Purge`]);
//! emptying the bin is asked by Windows itself.

use super::change_archive::{Ground, refused};
use super::model::Explorer;
use super::ops::{ask_taken, listed_server, notify_failed, run_op_busy};
use super::ops_types::{Ask, Failing, FileOp, MoveItem, OpNotice, PurgeAsk, RecycleAsk, Taken, Working, Yes};
use super::types::ExplorerEvent;
use glint_core::fsx::in_remote_folder;
use glint_core::recycle::has_no_bin;
use glint_model::entries::{FileEntry, child_path, is_recycled};
use glint_model::merged;
use glint_model::paths::{into_text, is_bins_folder, volume_of};
use gpui_kit::{AppContext as _, AsyncApp, Context, Task, WeakEntity};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Whether an item at `path` in the Recycle Bin can't be put back into one once it is in `folder`, as on a stick or a share.
/// Where the Recycle Bin that it is in is on the same one, there is one for it.
pub(super) fn has_no_way_back(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (into_text(path), into_text(folder));
    // What is in a folder with a password, or in one that a server is shown in, isn't on the drive that its path names.
    if in_remote_folder(&folder) {
        return true;
    }
    !volume_of(&path).eq_ignore_ascii_case(volume_of(&folder)) && has_no_bin(&folder)
}

/// Whether the items at `paths` that were called `names` may leave the Recycle Bin for `dest`: asks where they can't come back into
/// one from there ([`Ask::NoWayBack`]).
async fn may_leave(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    paths: &[PathBuf],
    names: &[OsString],
    dest: &Path,
) -> bool {
    let Some(first) = names.first() else {
        return false;
    };
    let (name, count) = (into_text(first), names.len());
    let (paths, dest) = (paths.to_vec(), dest.to_path_buf());
    // Telling what a drive is can wait for the drive.
    let gone = cx.background_spawn(async move { paths.iter().any(|path| has_no_way_back(path, &dest)) });
    if !gone.await {
        return true;
    }
    let (yes, heard) = Yes::new();
    let question = Ask::NoWayBack(RecycleAsk { name, count, yes });
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(question))).ok();
    heard.recv().await.is_ok()
}

impl Explorer {
    /// Re-reads the Recycle Bin in the tabs on screen that show it: nothing watches it, so after what's done here
    /// and when the window is back in front.
    pub fn reload_recycle_bins(&mut self, cx: &mut Context<Self>) {
        for id in self.visible_tabs() {
            if self.recycle_bin_of(Some(id)) {
                self.reload(Some(id), cx).detach();
            }
        }
    }

    /// Restore in the Recycle Bin: each item back into the folder it was deleted from (made again if it's gone),
    /// with Undo.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn restore_recycled(entries: &[FileEntry], cx: &mut Context<Self>) -> Task<()> {
        let items: Vec<MoveItem> = entries
            .iter()
            .filter(|e| is_recycled(e))
            .filter_map(|e| {
                // The listing keeps an item's name as it was before deletion only as text, so a name that isn't
                // Unicode comes back with U+FFFD in it.
                e.origin.as_ref().map(|folder| MoveItem {
                    path: e.path.clone(),
                    folder: folder.clone(),
                    name: e.name.clone().into(),
                })
            })
            .collect();
        Self::restore_items(items, Taken::Ask, cx)
    }

    /// Brings `items` back from the Recycle Bin, with Undo. `taken` says what to do with one whose name is taken, and
    /// is the answer to [`Ask::Taken`].
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn restore_items(items: Vec<MoveItem>, taken: Taken, cx: &mut Context<Self>) -> Task<()> {
        if items.is_empty() {
            return Task::ready(());
        }
        let count = items.len();
        cx.spawn(async move |this, cx| {
            let op = FileOp::Restore { items, taken };
            if let Err(error) = run_op_busy(&this, cx, op, Working::Restoring(count)).await
                && let Err(error) = ask_taken(&this, cx, error)
            {
                notify_failed(&this, cx, Failing::Restore, error);
            }
        })
    }

    /// Brings the items at `paths` in the Recycle Bin back into `dest` instead of the folder they were deleted from, under
    /// the names they had, and selects them where a tab on screen shows it. Whether they came, or are asked about.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub(super) fn restore_into(&mut self, paths: Vec<PathBuf>, dest: &Path, cx: &mut Context<Self>) -> Task<bool> {
        if is_bins_folder(dest) {
            Self::recycled_notice(cx);
            return Task::ready(false);
        }
        let ground = self.ground(dest);
        if ground != Ground::Disk || Self::shared_notice(listed_server(dest), cx) {
            if matches!(ground, Ground::Inside(_)) {
                Self::recycled_notice(cx);
            } else {
                refused(&ground, cx);
            }
            return Task::ready(false);
        }
        let dest = merged::target(dest);
        let naming = self.source.names_before(paths.clone());
        cx.spawn(async move |this, cx| {
            let names = match naming.await {
                Ok(names) => names,
                Err(error) => {
                    notify_failed(&this, cx, Failing::Restore, error);
                    return false;
                }
            };
            if !may_leave(&this, cx, &paths, &names, &dest).await {
                return false;
            }
            let select = names.iter().map(|name| child_path(&dest, name)).collect();
            let items: Vec<MoveItem> = paths
                .into_iter()
                .zip(names)
                .map(|(path, name)| MoveItem {
                    path,
                    folder: dest.clone(),
                    name,
                })
                .collect();
            let count = items.len();
            let op = FileOp::Restore {
                items,
                taken: Taken::Ask,
            };
            match run_op_busy(&this, cx, op, Working::Restoring(count)).await {
                Ok(true) => {}
                Ok(false) => return false,
                // What has one of the names there isn't what came, so nothing is selected.
                Err(error) => {
                    let asked = ask_taken(&this, cx, error);
                    return asked
                        .map_err(|error| notify_failed(&this, cx, Failing::Restore, error))
                        .is_ok();
                }
            }
            let shown = this.update(cx, |this, cx| {
                this.showing(&dest)
                    .and_then(|tab| this.show_again(tab, &dest, select, cx))
            });
            if let Ok(Some(navigation)) = shown {
                navigation.await;
            }
            true
        })
    }

    /// Delete for good in the Recycle Bin: asks first, naming the items as they were ([`Ask::Purge`]); the answer
    /// yes calls [`Explorer::confirm_purge`]. `next` is selected afterwards.
    pub fn purge_recycled(&mut self, entries: &[FileEntry], next: Option<&Path>, cx: &mut Context<Self>) {
        let items: Vec<&FileEntry> = entries.iter().filter(|e| is_recycled(e)).collect();
        if items.is_empty() {
            return;
        }
        cx.emit(ExplorerEvent::Ask(Ask::Purge(PurgeAsk {
            tab: self.active_tab_id(),
            paths: items.iter().map(|e| e.path.clone()).collect(),
            names: items.iter().map(|e| e.name.clone()).collect(),
            next: next.map(Path::to_path_buf),
        })));
    }

    /// The question of [`Ask::Purge`] or [`Ask::TooBig`] was answered yes: deletes the items for good, then selects the
    /// next one like Explorer does.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn confirm_purge(&mut self, ask: PurgeAsk, cx: &mut Context<Self>) -> Task<()> {
        if ask.paths.is_empty() {
            return Task::ready(());
        }
        let count = ask.paths.len();
        self.delete_shown(ask.tab, count, FileOp::Purge { paths: ask.paths }, ask.next, cx)
    }

    /// Empties the Recycle Bin, every drive's, which the window asked about already.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn empty_recycle_bin(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let emptying = self.source.recycle_empty();
        cx.spawn(async move |this, cx| {
            let result = emptying.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(true) => cx.emit(ExplorerEvent::Operation(OpNotice::EmptiedBin)),
                    // It was cancelled while it ran.
                    Ok(false) => {}
                    Err(error) => cx.emit(ExplorerEvent::Operation(OpNotice::Failed {
                        what: Failing::EmptyBin,
                        message: error.to_string(),
                    })),
                }
                this.reload_recycle_bins(cx);
            })
            .ok();
        })
    }
}
