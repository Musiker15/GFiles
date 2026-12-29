//! Changing what is in an archive: files put into it, and what is in it deleted, renamed or given a new folder.
//!
//! glint-core writes a new archive beside the old one, reads it back, and only then puts it in the old one's place, so a
//! stop or a failure leaves the archive as it was. There is no Recycle Bin in an archive and no undo step, so deleting
//! always asks first ([`Request::DeleteInArchive`]). Going in is always a copy: what was cut or dragged stays where it
//! is. Names that are taken are asked about ([`Request::TakenInArchive`]), and so is a password that wasn't given
//! ([`Request::ArchivePassword`]).
//!
//! Only a zip, a 7z or a tar that is a file of its own on disk can be changed ([`changeable`](glint_model::entries::InArchive::changeable)). In others,
//! [`Notice::ReadOnly`] says so.

use super::actions_types::Request;
use super::archive::{Lane, archive_failed, busy_work, staged};
use super::archive_types::{
    ArchiveChange, ArchiveFailure, ArchiveNotice, Doing, SkippedVerb, Staged, Subject, TakenInArchive,
};
use super::errors::ArchiveError;
use super::model::{Explorer, Seen};
use super::nav::same_item;
use super::ops::droppable;
use super::rename::AfterRename;
use super::types::{ExplorerEvent, Notice, TabId};
use glint_model::entries::{FileEntry, inside_archive};
use glint_model::paths::into_text;
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::path::{Path, PathBuf};

/// What is to be done in an archive, as far as it is known: [`Request`]s carry it to the window and back.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveEdit {
    /// The archive file on disk.
    pub archive: PathBuf,
    /// What is done in it.
    pub what: ArchiveWhat,
    /// The tab it was asked for in, and what that showed.
    tab: TabId,
    seen: Option<Seen>,
}

/// What is done in an archive. Paths in it are whole ones, which start with the archive's own.
#[derive(Clone, Debug, PartialEq)]
pub enum ArchiveWhat {
    /// Files and folders on disk are copied into it.
    Put {
        /// What goes in.
        paths: Vec<PathBuf>,
        /// The folder that takes them.
        dest: PathBuf,
        /// What happens to a file whose name is taken there; `None` until it is asked.
        taken: Option<TakenInArchive>,
    },
    /// Items in it are deleted, for good.
    Delete {
        /// Which ones.
        paths: Vec<PathBuf>,
        /// What is selected then.
        next: Option<PathBuf>,
    },
    /// One gets another name.
    Rename {
        /// Which one.
        entry: Box<FileEntry>,
        /// Its new name.
        name: String,
        /// What follows.
        then: AfterRename,
    },
    /// A new folder.
    NewFolder {
        /// Where it goes.
        dest: PathBuf,
        /// What it is called, numbered when that is taken.
        name: String,
        /// Whether its name goes into the rename box.
        naming: bool,
    },
}

/// What a folder is to somebody who wants to change what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    /// It is on disk.
    Disk,
    /// It is in this archive, which can be changed.
    Inside(PathBuf),
    /// It is in an archive that can't be.
    ReadOnly,
}

impl ArchiveEdit {
    /// The change as glint-core does it. `None` while it isn't known what happens to taken names, or for paths that aren't
    /// in the archive.
    fn change(&self) -> Option<ArchiveChange> {
        let inside = |path: &Path| inside_archive(&self.archive, path);
        Some(match &self.what {
            ArchiveWhat::Put { paths, dest, taken } => ArchiveChange::Put {
                paths: paths.clone(),
                folder: inside(dest)?,
                taken: (*taken)?,
            },
            ArchiveWhat::Delete { paths, .. } => {
                ArchiveChange::Delete(paths.iter().map(|path| inside(path)).collect::<Option<_>>()?)
            }
            ArchiveWhat::Rename { entry, name, .. } => ArchiveChange::Rename {
                path: inside(&entry.path)?,
                name: name.clone(),
            },
            ArchiveWhat::NewFolder { dest, name, .. } => ArchiveChange::NewFolder {
                folder: inside(dest)?,
                name: name.clone(),
            },
        })
    }

    /// The archive's name, which is only shown.
    fn name(&self) -> String {
        into_text(self.archive.file_name().unwrap_or_default())
    }

    fn doing(&self) -> Doing {
        match &self.what {
            ArchiveWhat::Put { paths, .. } => Doing::AddingTo {
                what: subject(paths),
                archive: self.name(),
            },
            _ => Doing::ChangingArchive(self.name()),
        }
    }

    fn failure(&self) -> ArchiveFailure {
        match &self.what {
            ArchiveWhat::Put { paths, .. } => ArchiveFailure::AddTo {
                what: subject(paths),
                archive: self.name(),
            },
            _ => ArchiveFailure::ChangeArchive(self.name()),
        }
    }
}

/// One item by its name, or several by how many they are.
fn subject(paths: &[PathBuf]) -> Subject {
    match paths {
        [one] => Subject::One(into_text(one.file_name().unwrap_or_default())),
        _ => Subject::Many(paths.len()),
    }
}

/// Says why `edit` failed, or asks for the password that is missing.
async fn failed(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, edit: ArchiveEdit, error: ArchiveError) {
    if !error.wants_password() {
        return archive_failed(this, cx, edit.failure(), &error);
    }
    let Ok(asking) = this.update(cx, |this, _| this.source.wants_password(&edit.archive)) else {
        return;
    };
    let inside = asking.await.map_or_else(|| edit.archive.clone(), PathBuf::from);
    this.update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Request(Request::ArchivePassword { inside, edit }));
    })
    .ok();
}

/// Finds out whether names are taken where `edit` puts files, and asks what happens to them if so. Answers with the
/// edit when it can go on.
async fn with_names(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, mut edit: ArchiveEdit) -> Option<ArchiveEdit> {
    let ArchiveWhat::Put {
        paths,
        dest,
        taken: taken @ None,
    } = &mut edit.what
    else {
        return Some(edit);
    };
    let folder = inside_archive(&edit.archive, dest)?;
    let (paths, archive) = (paths.clone(), edit.archive.clone());
    let doing = Doing::ReadingArchive(into_text(archive.file_name().unwrap_or_default()));
    let names = busy_work(this, cx, doing, |source| {
        source.taken_in_archive(&archive, folder, paths)
    })
    .await?;
    match names {
        Ok(names) if names.is_empty() => {
            // Folders go into those of their name, and a file whose name comes to be taken meanwhile loses nothing.
            *taken = Some(TakenInArchive::NotAsked);
            Some(edit)
        }
        Ok(names) => {
            this.update(cx, |_, cx| {
                cx.emit(ExplorerEvent::Request(Request::TakenInArchive { edit, names }));
            })
            .ok();
            None
        }
        Err(error) => {
            failed(this, cx, edit, error).await;
            None
        }
    }
}

impl Explorer {
    /// What `folder`, which a tab shows or lists, is to somebody who wants to change what is in it. The disk isn't asked.
    pub(super) fn ground(&self, folder: &Path) -> Ground {
        let mut ground = Ground::Disk;
        for archive in self.tabs.values().filter_map(super::Tab::archive) {
            if archive.inside(folder).is_none() {
                continue;
            }
            if archive.changeable() {
                ground = Ground::Inside(archive.outer.clone());
            } else if inside_archive(&archive.path.to_path_buf(), folder).is_some() {
                // An archive in one that can be changed.
                return Ground::ReadOnly;
            }
        }
        ground
    }

    /// Whether `folder` is in an archive that takes files and folders: a drop there copies into the archive.
    #[must_use]
    pub fn is_in_changeable_archive(&self, folder: &Path) -> bool {
        matches!(self.ground(folder), Ground::Inside(_))
    }

    /// `what`, to be done in `archive` for what `tab` shows now.
    pub(super) fn archive_edit(&self, archive: PathBuf, what: ArchiveWhat, tab: TabId) -> ArchiveEdit {
        ArchiveEdit {
            archive,
            what,
            tab,
            seen: self.seen(tab),
        }
    }

    /// Copies `paths` into the folder `dest` of `archive`, after asking about names that are taken there.
    pub(super) fn put_into(
        &mut self,
        archive: PathBuf,
        dest: PathBuf,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        // What is packed is read by its path, and nothing on a phone has one.
        if Self::device_notice(&paths, cx) {
            return Task::ready(false);
        }
        let around = paths.iter().any(|path| !droppable(path, &dest));
        let what = ArchiveWhat::Put {
            paths,
            dest,
            taken: None,
        };
        let edit = self.archive_edit(archive, what, self.active_tab_id());
        if around {
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
                what: edit.failure(),
                message: crate::t!("An archive can't go into itself, nor can a folder that it is in").to_string(),
            }));
            return Task::ready(false);
        }
        Self::edit_archive(edit, cx)
    }

    /// The answer to [`Request::TakenInArchive`]: does `edit` with `taken` for the names that are taken.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn put_in_archive(mut edit: ArchiveEdit, answer: TakenInArchive, cx: &mut Context<Self>) -> Task<bool> {
        if let ArchiveWhat::Put { taken, .. } = &mut edit.what {
            *taken = Some(answer);
        }
        Self::edit_archive(edit, cx)
    }

    /// Does `edit`, then shows what came of it. Answers whether it was done: not when it failed or was stopped, nor when
    /// something has to be asked first.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn edit_archive(edit: ArchiveEdit, cx: &mut Context<Self>) -> Task<bool> {
        cx.spawn(async move |this, cx| {
            let (tab, stepping) = (
                edit.tab,
                matches!(
                    &edit.what,
                    ArchiveWhat::Rename {
                        then: AfterRename::Step(_),
                        ..
                    }
                ),
            );
            let done = edited(&this, cx, edit).await;
            if !done && stepping {
                // The box that Tab left open is there to be fixed or escaped.
                this.update(cx, |this, _| this.update_tab(tab, |t| t.rename_busy = false))
                    .ok();
            }
            done
        })
    }

    /// Shows what `edit` came to in the tabs that show the archive.
    fn show_edited(&mut self, edit: &ArchiveEdit, staged: &Staged, cx: &mut Context<Self>) -> Option<Task<bool>> {
        let ArchiveEdit {
            archive,
            what,
            tab,
            seen,
        } = edit;
        // By the paths that the tab lists them with, whose folder may be written in another case than the archive's.
        let made = |dest: &Path| -> Vec<PathBuf> {
            let names = staged.paths.iter().filter_map(|made| Path::new(made).file_name());
            names.map(|name| dest.join(name)).collect()
        };
        let (shown, reading) = match what {
            ArchiveWhat::Put { paths, dest, .. } => {
                let shown = if self.shows(*tab, dest) {
                    Some(*tab)
                } else {
                    self.showing(dest)
                };
                if shown.is_none() {
                    cx.emit(ExplorerEvent::Archive(ArchiveNotice::Added {
                        what: subject(paths),
                        archive: archive.clone(),
                    }));
                }
                let reading = shown.and_then(|id| {
                    let location = self.tabs.get(&id)?.location.clone();
                    Some(self.show_in(id, location, Some(made(dest)), cx))
                });
                (shown, reading)
            }
            ArchiveWhat::Delete { next, .. } => {
                let reading = self.still_shows(*tab, seen.clone()).then(|| {
                    let select = next.as_ref().map(|next| vec![next.clone()]);
                    self.show_in(*tab, self.tabs[tab].location.clone(), select, cx)
                });
                (Some(*tab), reading)
            }
            ArchiveWhat::Rename { entry, name, .. } => {
                let renamed = entry.path.with_file_name(name);
                let reading = self.show_renamed(*tab, entry, name, &renamed, seen.clone(), cx);
                (Some(*tab), reading)
            }
            ArchiveWhat::NewFolder { dest, .. } => {
                // A person who moved on keeps their place.
                let reading = self.still_shows(*tab, seen.clone()).then(|| {
                    self.end_search(*tab, cx);
                    let location = glint_model::location::Location::from_path(dest);
                    self.show_in(*tab, location, Some(made(dest)), cx)
                });
                (Some(*tab), reading)
            }
        };
        let others: Vec<TabId> = self
            .visible_tabs()
            .into_iter()
            .filter(|id| reading.is_none() || shown != Some(*id))
            .filter(|&id| {
                self.archive_of(Some(id))
                    .is_some_and(|other| same_item(&other.outer, archive))
            })
            .collect();
        for id in others {
            self.reload(Some(id), cx).detach();
        }
        reading
    }
}

/// [`Explorer::edit_archive`], without what follows a rename that didn't happen.
async fn edited(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, edit: ArchiveEdit) -> bool {
    let Some(edit) = with_names(this, cx, edit).await else {
        return false;
    };
    let Some(change) = edit.change() else {
        return false;
    };
    let work = staged(
        this,
        cx,
        edit.doing(),
        Lane::Own,
        SkippedVerb::Added,
        |source, lane, sink| source.change_archive(&edit.archive, change, lane, sink),
    );
    let staged = match work.await {
        Ok(staged) => staged,
        Err(error) => {
            failed(this, cx, edit, error).await;
            return false;
        }
    };
    let reading = this
        .update(cx, |this, cx| this.show_edited(&edit, &staged, cx))
        .ok()
        .flatten();
    let shown = match reading {
        Some(reading) => reading.await,
        None => false,
    };
    this.update(cx, |this, cx| match &edit.what {
        ArchiveWhat::NewFolder { naming: true, .. } if shown => {
            let made = this.tabs.get(&edit.tab).and_then(|t| t.selection.focus.clone());
            if let Some(made) = made {
                this.rename_made(edit.tab, &made, cx);
            }
        }
        ArchiveWhat::Rename {
            then: AfterRename::Step(next),
            ..
        } => this.finish_step(edit.tab, next.clone(), cx),
        _ => {}
    })
    .ok();
    true
}

/// What a change that no archive takes says ([`Explorer::not_in_archive_notice`]), for a folder that needn't be a tab's.
pub(super) fn refused(ground: &Ground, cx: &mut Context<Explorer>) {
    let why = match ground {
        Ground::Disk => return,
        Ground::Inside(_) => Notice::NotInArchive,
        Ground::ReadOnly => Notice::ReadOnly,
    };
    cx.emit(ExplorerEvent::Notice(why));
}
