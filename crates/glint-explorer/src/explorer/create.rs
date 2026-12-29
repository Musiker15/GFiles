//! New folder, New file and the New menu's kinds.
//!
//! A new item is made in the open folder, named in the interface's language as File Explorer names it ("New
//! folder", "New folder (2)"), the folder is read again with it selected, and its name goes into the rename box.
//! Undo recycles it. A search shown in the tab ends first: the new item belongs to the folder.

use super::change_archive::ArchiveWhat;
use super::model::{Explorer, Seen};
use super::ops::notify_failed;
use super::ops_types::{Failing, NewItem, NewKind, OpNotice};
use super::shift::why;
use super::types::{ExplorerEvent, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::shift::{Folder, Shift};
use glint_model::location::Location;
use glint_model::merged;
use glint_model::paths::{base_name, into_text};
use glint_win::shell::device::is_on_device;
use gpui_kit::{Context, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The New menu's kinds are read again after this long (an app installed since then shows up).
const KINDS_FRESH: Duration = Duration::from_secs(30);

/// Whether a new item gets its name in the rename box once it shows, or has it already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// The rename box opens on it, as on "New folder".
    InPlace,
    /// It is named already, as New's quick folders are.
    Given,
}

/// The folder that new ones go to, whatever is shown by the time they are made.
#[derive(Clone, Debug)]
pub struct PlaceForNew {
    tab: TabId,
    folder: Location,
    /// What the tab showed then.
    seen: Option<Seen>,
}

impl Explorer {
    /// File Explorer's New menu kinds on this PC, as last read; each look starts another read in the background
    /// where the last is older than 30 s, and [`ExplorerEvent::NewKindsChanged`] says when it brings something
    /// new.
    pub fn new_kinds(&mut self, cx: &mut Context<Self>) -> Arc<[NewKind]> {
        self.load_new_kinds(cx);
        self.ops.new_kinds.clone()
    }

    /// Reads the New menu's kinds, unless they were read lately or are being read. A failed read leaves the kinds as
    /// they were and is tried again at the next look.
    pub fn load_new_kinds(&mut self, cx: &mut Context<Self>) {
        let fresh = self.ops.kinds_asked.is_some_and(|at| at.elapsed() < KINDS_FRESH);
        if self.ops.kinds_loading || fresh {
            return;
        }
        self.ops.kinds_loading = true;
        let reading = self.source.new_kinds();
        cx.spawn(async move |this, cx| {
            let found = reading.await;
            this.update(cx, |this, cx| {
                this.ops.kinds_loading = false;
                if let Ok(kinds) = found {
                    this.ops.kinds_asked = Some(Instant::now());
                    if kinds[..] != this.ops.new_kinds[..] {
                        this.ops.new_kinds = Arc::from(kinds);
                        cx.emit(ExplorerEvent::NewKindsChanged);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Where a new item can be made: the open folder, if it is a folder on disk that can be changed. Says why not
    /// when it can't (an archive, a folder Windows keeps closed, a server's list of shares).
    fn new_item_folder(&mut self, cx: &mut Context<Self>) -> Option<(TabId, Location)> {
        let tab = self.active_tab_id();
        let folder = self.tabs.get(&tab)?.location.clone();
        if !folder.is_folder_path() {
            return None;
        }
        if self.archive_of(Some(tab)).is_some() {
            self.not_in_archive_notice(tab, cx);
            return None;
        }
        if self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return None;
        }
        if Self::kept_notice(self.tabs.get(&tab)?.keeper(), cx) {
            return None;
        }
        Some((tab, folder))
    }

    /// A search shown in the tab ends (stopped if it runs) and its filter clears: the new item is in the folder.
    pub(super) fn end_search(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let running = t.find.as_ref().map(|f| f.running);
        if running.is_none() && t.filter.is_empty() {
            return;
        }
        // Left for the folder, the results are what Forward brings back.
        let left = running.is_some().then(|| t.visit());
        self.update_tab(tab, |t| {
            t.find = None;
            t.filter.clear();
            if let Some(left) = left {
                t.step_back_from_search(left);
            }
        });
        if let Some(was_running) = running {
            self.stop_find_job(tab, was_running);
            cx.emit(ExplorerEvent::FindDropped { tab, was_running });
            self.after_find_ended(tab, cx);
        } else {
            self.rebuild_rows(tab, cx);
            self.tab_changed(tab, cx);
        }
    }

    /// Creates "New folder" (or "New Text Document.txt") in the open folder and starts renaming it, named in the
    /// interface's language as File Explorer names it in Windows' own.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_item(&mut self, item: NewItem, cx: &mut Context<Self>) -> Task<()> {
        let name = match item {
            // For translators: the name a new folder is given on the disk, as File Explorer names it.
            NewItem::Folder => crate::t!("New folder").to_string(),
            // For translators: the name a new text file is given on the disk, before its ".txt", as File Explorer
            // names it.
            NewItem::File => format!("{}.txt", crate::t!("New Text Document")),
        };
        self.make_item(&name, item, Naming::InPlace, cx)
    }

    /// Creates a folder named `name` in the open folder (numbered when the name is taken) and selects it: one of New's
    /// quick folders, which is named already, so no rename box opens.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_folder_named(&mut self, name: &str, cx: &mut Context<Self>) -> Task<()> {
        self.make_item(name, NewItem::Folder, Naming::Given, cx)
    }

    /// Where new folders go if they are asked for now. Says why not when nothing can be made in what is shown.
    pub fn place_for_new(&mut self, cx: &mut Context<Self>) -> Option<PlaceForNew> {
        let (tab, folder) = self.new_item_folder(cx)?;
        let seen = self.seen(tab);
        Some(PlaceForNew { tab, folder, seen })
    }

    /// Makes `folders` in `place`, each a path below it and after the one it is in, all or none. One that is there
    /// already stays as it is. One step of Undo takes away those that were made, as far as nothing is in them. Resolves
    /// how many were made, or why none was.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_folders(
        &mut self,
        place: PlaceForNew,
        folders: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> Task<Result<usize, String>> {
        let PlaceForNew { tab, folder, seen } = place;
        // In a library they go where a new folder does.
        let root = merged::target(&folder.to_path_buf());
        let first: Vec<PathBuf> = folders
            .iter()
            .filter(|path| path.components().count() == 1)
            .map(|path| root.join(path))
            .collect();
        let shift = Shift {
            make: folders.iter().map(|path| Folder::new(root.join(path))).collect(),
            ..Shift::default()
        };
        let making = self.source.shift(shift);
        cx.spawn(async move |this, cx| {
            let mut done = making.await.map_err(|error| error.to_string())?;
            if !done.failed.is_empty() {
                let left = done.failed.len();
                let (path, error) = done.failed.swap_remove(0);
                return Err(why(&path, &error, left));
            }
            let made = done.back.remove.len();
            let navigation = this
                .update(cx, |this, cx| {
                    if made > 0 {
                        this.remember_undo(UndoWhat::NewFolders(made), UndoAction::Shift(done.back), cx);
                    }
                    // A person who moved on keeps their place and the search they started since.
                    if !this.still_shows(tab, seen) {
                        return Task::ready(false);
                    }
                    this.end_search(tab, cx);
                    this.show_in(tab, folder, Some(first), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                navigation.await;
            }
            Ok(made)
        })
    }

    /// Remembers for Undo that `made` was just made, as `what` says. A phone has no Recycle Bin that would take it back.
    pub(super) fn remember_made(&mut self, what: UndoWhat, made: &Path, cx: &mut Context<Self>) {
        if !is_on_device(made) {
            self.remember_undo(what, UndoAction::Recycle(vec![made.to_path_buf()]), cx);
        }
    }

    /// Creates `name`, a folder or an empty file, in the open folder, numbered like File Explorer when the name is
    /// taken; reads the folder again with it selected and starts renaming it where `naming` says so. Undo recycles it.
    fn make_item(&mut self, name: &str, item: NewItem, naming: Naming, cx: &mut Context<Self>) -> Task<()> {
        if item == NewItem::Folder
            && let Some(making) = self.make_folder_in_archive(name, naming, cx)
        {
            return making;
        }
        let Some((tab, folder)) = self.new_item_folder(cx) else {
            return Task::ready(());
        };
        let seen = self.seen(tab);
        let creating = self.source.create_entry(Path::new(&folder.os_text()), name, item);
        cx.spawn(async move |this, cx| {
            let created = match creating.await {
                Ok(created) => created,
                Err(error) => return notify_failed(&this, cx, Failing::Create(item), error),
            };
            let navigation = this
                .update(cx, |this, cx| {
                    let name = base_name(&into_text(&created)).to_owned();
                    let what = match item {
                        NewItem::Folder => UndoWhat::NewFolder(name),
                        NewItem::File => UndoWhat::NewFile(name),
                    };
                    this.remember_made(what, &created, cx);
                    // A person who moved on keeps their place and the search they started since.
                    if !this.still_shows(tab, seen) {
                        return Task::ready(false);
                    }
                    this.end_search(tab, cx);
                    this.show_in(tab, folder, Some(vec![created.clone()]), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                // Not shown when the person has moved on meanwhile: then nothing is renamed.
                let shown = navigation.await;
                if shown && naming == Naming::InPlace {
                    this.update(cx, |this, cx| this.rename_made(tab, &created, cx)).ok();
                }
            }
        })
    }

    /// [`Explorer::make_item`] for a folder in the archive that the active tab shows. `None` when it shows none that can be
    /// changed.
    fn make_folder_in_archive(&mut self, name: &str, naming: Naming, cx: &mut Context<Self>) -> Option<Task<()>> {
        let tab = self.active_tab_id();
        let archive = self.archive_of(Some(tab)).filter(|archive| archive.changeable())?;
        let (archive, dest) = (archive.outer.clone(), self.tabs.get(&tab)?.location.to_path_buf());
        let what = ArchiveWhat::NewFolder {
            dest,
            name: name.to_owned(),
            naming: naming == Naming::InPlace,
        };
        let making = Self::edit_archive(self.archive_edit(archive, what, tab), cx);
        Some(cx.spawn(async move |_, _| {
            making.await;
        }))
    }

    /// Makes a file of a kind Windows' New menu has (a Word document, a zip…) in the open folder, named as File
    /// Explorer names it, and starts renaming it; one its app makes is selected once it's there.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_of_kind(&mut self, kind: NewKind, cx: &mut Context<Self>) -> Task<()> {
        let Some((tab, folder)) = self.new_item_folder(cx) else {
            return Task::ready(());
        };
        // The app that makes one, or the template that is copied, needs a folder on a disk.
        if Self::device_notice(&[folder.to_path_buf()], cx) {
            return Task::ready(());
        }
        let seen = self.seen(tab);
        let making = self.source.new_file(Path::new(&folder.os_text()), &kind.ext);
        cx.spawn(async move |this, cx| {
            let created = match making.await {
                Ok(created) => created,
                Err(error) => {
                    return notify_failed(
                        &this,
                        cx,
                        Failing::MakeNew {
                            kind: kind.name.clone(),
                        },
                        error,
                    );
                }
            };
            let navigation = this
                .update(cx, |this, cx| {
                    match &created {
                        Some(created) => {
                            let what = UndoWhat::NewFile(base_name(&into_text(created)).to_owned());
                            this.remember_made(what, created, cx);
                        }
                        None => cx.emit(ExplorerEvent::Operation(OpNotice::AppIsMakingIt {
                            kind: kind.name.clone(),
                        })),
                    }
                    // A person who moved on keeps their place and the search they started since.
                    if !this.still_shows(tab, seen) {
                        return Task::ready(false);
                    }
                    this.end_search(tab, cx);
                    this.show_in(tab, folder, created.clone().map(|c| vec![c]), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                // Not shown when the person has moved on meanwhile: then nothing is renamed.
                let shown = navigation.await;
                if let Some(created) = created.filter(|_| shown && !kind.by_app) {
                    this.update(cx, |this, cx| this.rename_made(tab, &created, cx)).ok();
                }
            }
        })
    }
}
