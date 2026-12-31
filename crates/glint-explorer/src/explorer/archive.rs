//! Archives, disk images and previous versions: Compress to, Pack archive, Extract here, copying out of an archive
//! (the other pane, the clipboard, a drag), opening a file from an archive, mounting a disc image and opening a
//! previous version. Each operation is a task that asks the [`Source`]. The heavy part is glint-core's, in a lane per
//! job (the tab's for what goes out of an archive, one of its own otherwise), and the UI thread only awaits. Only
//! Compress refuses items in an archive or a closed folder before it starts, with the matching
//! [`Notice`](super::types::Notice), and the others leave that refusal to glint-core. Slow
//! work tells the person through [`ExplorerEvent::Archive`]: a notice after 400 ms (500 ms for small jobs) with the
//! percent and a Stop button ([`Explorer::stop_archive_work`]), the files core had to leave out, and a failure with its
//! reason. The caller asks for Compress's password, starts the drag of extracted copies
//! ([`start_drag_out`](crate::platform::dragdrop::start_drag_out)) and words the notices, and the doc of each method
//! says what to do with its result.

use super::archive_types::{
    ArchiveFailure, ArchiveNotice, CompressFormat, Doing, ExtractTo, OpenHow, Packing, ProgressSink, Promise, Skipped,
    SkippedVerb, StageProgress, StagePurpose, Staged, Subject,
};
use super::errors::ArchiveError;
use super::model::Explorer;
use super::nav::same_item;
use super::open::{could_not_open, open_with};
use super::ops::run_op;
use super::ops_types::{ArchiveJob, Confirmation, Deleting, FileOp};
use super::source::{CompressRequest, Fut, Source};
use super::tab::Tab;
use super::types::{ExplorerEvent, Handoff, NavOptions, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_model::archives::split_name;
use glint_model::entries::{FileEntry, is_archived, is_closed, is_on_device};
use glint_model::habits::habits;
use glint_model::location::Location;
use glint_model::paths::{Keeper, base_name, into_text, is_device_path, parent_path, same_path};
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// One archive job in progress.
struct Run {
    /// Its lane in core: the tab's for what goes out of an archive, its own otherwise (core cancels a lane whole).
    lane: String,
    /// What Stop sets for work that isn't core's ([`Explorer::run_work`]).
    stop: Option<Arc<AtomicBool>>,
    doing: Doing,
    /// Its notice is on screen.
    shown: bool,
    /// The last percent told.
    percent: Option<u8>,
    /// Waits out the delay before the notice shows; dropped (cancelled) when the work ends.
    _timer: Task<()>,
    /// Carries core's progress to the model; dropped when the work ends.
    _progress: Task<()>,
}

/// The name of an archive after the item called `name`: a folder's whole name, a file's without its extension.
fn archive_stem(name: &str, dir: bool) -> String {
    // A name that starts with its only dot (".gitignore") loses all of it and becomes ".zip".
    match name.rsplit_once('.') {
        Some((stem, _)) if !dir => stem.to_owned(),
        _ => name.to_owned(),
    }
}

/// Which lane a job runs in: core cancels a lane whole, so a Stop must reach only its own job.
#[derive(Clone, Copy)]
pub(super) enum Lane {
    /// The tab's lane, for what goes out of an archive: the newest job in it takes over.
    Tab,
    /// A lane of its own, numbered beside the tab's.
    Own,
}

/// What the archive actions keep in the [`Explorer`]: the jobs running and the drag that is ready.
#[derive(Default)]
pub(super) struct ArchiveState {
    runs: HashMap<u64, Run>,
    /// Copies extracted for a drag that didn't start (the button came up while they were being made), by the
    /// items' key: the next drag of the same items starts at once.
    ready_drag: Option<(String, Vec<String>)>,
}

impl ArchiveState {
    /// How many archive jobs run now.
    pub(super) fn running(&self) -> usize {
        self.runs.len()
    }

    /// Every running job's id and lane, by id, for a test that checks each job has its own.
    #[cfg(test)]
    pub(super) fn lanes(&self) -> Vec<(u64, String)> {
        let mut lanes: Vec<(u64, String)> = self.runs.iter().map(|(&id, run)| (id, run.lane.clone())).collect();
        lanes.sort();
        lanes
    }
}

/// The items of a drag as one key: their paths in lower case, a line each.
fn drag_key(paths: &[String]) -> String {
    paths.join("\n").to_lowercase()
}

impl Explorer {
    /// A job starts: its notice shows if it is still running after [`Doing::shows_after`]. Pair with
    /// [`Explorer::end_archive_work`]. Returns its id (shared with the busy toasts' numbering), its lane and where
    /// core reports progress to.
    fn begin_archive_work(&mut self, doing: Doing, lane: Lane, cx: &mut Context<Self>) -> (u64, String, ProgressSink) {
        self.ops.busy_seq += 1;
        let id = self.ops.busy_seq;
        let lane = match lane {
            Lane::Tab => self.active_tab_id().to_string(),
            Lane::Own => self.archive_lane(),
        };
        let (sink, stream) = async_channel::unbounded::<StageProgress>();
        let delay = doing.shows_after();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.show_archive_work(id, cx)).ok();
        });
        let progress = cx.spawn(async move |this, cx| {
            while let Ok(progress) = stream.recv().await {
                if this
                    .update(cx, |this, cx| this.archive_progress(id, progress, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.archives.runs.insert(
            id,
            Run {
                lane: lane.clone(),
                stop: None,
                doing,
                shown: false,
                percent: None,
                _timer: timer,
                _progress: progress,
            },
        );
        (id, lane, sink)
    }

    /// The lane a job of its own takes: numbered, since the tab's lane is where what goes out of an archive runs and
    /// a newer job there takes over. Core cancels a lane whole, so no other job may hold this one.
    fn archive_lane(&self) -> String {
        let tab = self.active_tab_id();
        let mut n = 1;
        loop {
            let lane = format!("{tab}.{n}");
            if !self.archives.runs.values().any(|run| run.lane == lane) {
                return lane;
            }
            n += 1;
        }
    }

    fn show_archive_work(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(run) = self.archives.runs.get_mut(&id) {
            run.shown = true;
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Shown {
                id,
                doing: run.doing.clone(),
                percent: run.percent,
            }));
        }
    }

    /// Core reported how far a job has come. Only a changed percent is told.
    fn archive_progress(&mut self, id: u64, progress: StageProgress, cx: &mut Context<Self>) {
        let Some(run) = self.archives.runs.get_mut(&id) else {
            return;
        };
        let percent = progress.percent();
        if run.percent == Some(percent) {
            return;
        }
        run.percent = Some(percent);
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Progress {
            id,
            doing: run.doing.clone(),
            percent,
            done: progress.done,
            total: progress.total,
            shown: run.shown,
        }));
    }

    /// The job ended: its notice goes, and the taskbar progress once nothing else runs.
    pub(super) fn end_archive_work(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(run) = self.archives.runs.remove(&id) else {
            return;
        };
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Ended {
            id,
            was_shown: run.shown,
            idle: self.is_idle(),
        }));
    }

    /// The Stop button of an archive notice: the job `id` (from [`ArchiveNotice::Shown`]) stops
    /// and leaves nothing behind. A job that has ended is left alone.
    pub fn stop_archive_work(&mut self, id: u64) {
        if let Some(run) = self.archives.runs.get(&id).filter(|run| run.doing.stoppable()) {
            match &run.stop {
                Some(stop) => stop.store(true, Ordering::SeqCst),
                None => self.source.cancel_stage(&run.lane),
            }
        }
    }

    /// Runs an app's own `work` off this thread with the notice of archive work: how far it is, and a Stop that sets the
    /// flag `work` looks at. The work goes on when the task is dropped.
    pub fn run_work<T: Send + 'static>(
        &mut self,
        doing: Doing,
        work: impl FnOnce(&AtomicBool, &ProgressSink) -> T + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Option<T>> {
        let (id, _, sink) = self.begin_archive_work(doing, Lane::Own, cx);
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(run) = self.archives.runs.get_mut(&id) {
            run.stop = Some(stop.clone());
        }
        let (done, answer) = async_channel::bounded(1);
        cx.background_executor()
            .spawn(async move { done.try_send(work(&stop, &sink)).ok() })
            .detach();
        let ending = cx.spawn(async move |this, cx| {
            let made = answer.recv().await.ok();
            this.update(cx, |this, cx| this.end_archive_work(id, cx)).ok();
            made
        });
        let (told, hearing) = async_channel::bounded(1);
        cx.spawn(async move |_, _| told.try_send(ending.await).ok()).detach();
        cx.spawn(async move |_, _| hearing.recv().await.ok().flatten())
    }
}

/// Runs `work` as a job with a notice, progress and Stop, then says which files had to be left out and, on
/// failure, why. Resolves the result: `Err(ArchiveError::Cancelled)` when stopped (said by nothing), the
/// reason when it failed (said as `failure`).
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when the job was stopped or the explorer is gone; otherwise what `work` failed with.
async fn staging(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    doing: Doing,
    lane: Lane,
    verb: SkippedVerb,
    failure: ArchiveFailure,
    work: impl FnOnce(&dyn Source, &str, ProgressSink) -> Fut<Result<Staged, ArchiveError>>,
) -> Result<Staged, ArchiveError> {
    let result = staged(this, cx, doing, lane, verb, work).await;
    if let Err(error) = &result {
        archive_failed(this, cx, failure, error);
    }
    result
}

/// Moves the archive at `path`, all of which was extracted, to the Recycle Bin where Settings say so. It stays, and that
/// is said, where the bin wouldn't take it without a question, and while a tab shows what is in it.
async fn recycle_extracted(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, path: PathBuf) {
    if !habits().recycle_extracted {
        return;
    }
    let Ok(looking) = this.update(cx, |this, _| this.source.archive_for_the_bin(&path)) else {
        return;
    };
    let files = looking.await;
    let shown = this.update(cx, |this, _| {
        // Any of its volumes may be the one that was opened.
        let of_it = |outer: &Path| files.iter().flatten().any(|file| same_item(outer, file));
        let inside = |tab: &Tab| tab.archive().is_some_and(|archive| of_it(&archive.outer));
        this.tabs.values().any(inside)
    });
    let gone = match files {
        Some(paths) if shown.is_ok_and(|shown| !shown) => {
            let op = FileOp::Delete {
                paths,
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            };
            run_op(this, cx, op).await.is_ok_and(|completed| completed)
        }
        _ => false,
    };
    if !gone {
        let name = into_text(path.file_name().unwrap_or_default());
        this.update(cx, |_, cx| {
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Stays { name }));
        })
        .ok();
    }
}

/// Says why archive work failed, unless it was stopped.
pub(super) fn archive_failed(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    what: ArchiveFailure,
    error: &ArchiveError,
) {
    if matches!(error, ArchiveError::Cancelled) {
        return;
    }
    let message = error.to_string();
    this.update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed { what, message }));
    })
    .ok();
}

/// [`staging`], but a failure is the caller's to say.
///
/// # Errors
///
/// What `work` failed with, or that it was stopped.
pub(super) async fn staged(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    doing: Doing,
    lane: Lane,
    verb: SkippedVerb,
    work: impl FnOnce(&dyn Source, &str, ProgressSink) -> Fut<Result<Staged, ArchiveError>>,
) -> Result<Staged, ArchiveError> {
    let begun = this.update(cx, |this, cx| {
        let (id, lane, sink) = this.begin_archive_work(doing, lane, cx);
        (this.source.clone(), id, lane, sink)
    });
    let Ok((source, id, lane, sink)) = begun else {
        return Err(ArchiveError::Cancelled);
    };
    let result = work(&*source, &lane, sink).await;
    this.update(cx, |this, cx| {
        this.end_archive_work(id, cx);
        if let Ok(staged) = &result
            && !staged.skipped.is_empty()
        {
            cx.emit(ExplorerEvent::Archive(skipped_notice(&staged.skipped, verb)));
        }
    })
    .ok();
    result
}

/// A small job with a notice but no progress or Stop, such as opening a file from an archive, mounting, or copying
/// out a version. Resolves what the work did, or `None` when the explorer is gone; a failure is the caller's to say.
pub(super) async fn busy_work<T, E>(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    doing: Doing,
    work: impl FnOnce(&dyn Source) -> Fut<Result<T, E>>,
) -> Option<Result<T, E>> {
    let begun = this.update(cx, |this, cx| {
        let (id, _, _) = this.begin_archive_work(doing, Lane::Tab, cx);
        (this.source.clone(), id)
    });
    let (source, id) = begun.ok()?;
    let result = work(&*source).await;
    this.update(cx, |this, cx| this.end_archive_work(id, cx)).ok();
    Some(result)
}

/// The warning for files core left out: the first three by name, how many more, and the first one's reason.
fn skipped_notice(skipped: &[Skipped], verb: SkippedVerb) -> ArchiveNotice {
    ArchiveNotice::Skipped {
        count: skipped.len(),
        names: skipped.iter().take(3).map(|s| base_name(&s.path).to_string()).collect(),
        more: skipped.len().saturating_sub(3),
        reason: skipped.first().map(|s| s.reason.clone()).unwrap_or_default(),
        verb,
    }
}

/// Extracts `paths` (in an archive) for Windows' file engine to copy or a program to open, with progress once it takes a
/// moment and a Stop button. Those on a phone are copied, which Windows shows and stops. What can't be had is told.
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when the extraction was stopped; otherwise why it failed.
pub(super) async fn extracting(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    paths: Vec<String>,
    purpose: StagePurpose,
) -> Result<Staged, ArchiveError> {
    let subject = Subject::of(&paths);
    let (doing, failure) = if paths.iter().any(|path| is_device_path(path)) {
        (Doing::CopyingOut(subject.clone()), ArchiveFailure::CopyOut(subject))
    } else {
        let doing = Doing::ExtractingFromArchive(subject.clone());
        (doing, ArchiveFailure::Extract(subject))
    };
    // What goes out of an archive shares the tab's lane, where a newer one takes over; a copy into the other pane
    // is a job of its own, so its Stop ends only it.
    let lane = match purpose {
        StagePurpose::Out | StagePurpose::Program => Lane::Tab,
        StagePurpose::Copy => Lane::Own,
    };
    staging(
        this,
        cx,
        doing,
        lane,
        SkippedVerb::Extracted,
        failure,
        move |source, lane, sink| source.stage(paths, purpose, lane, sink),
    )
    .await
}

/// Has the files made that another program offers without a path, for Windows' file engine to copy, with progress once it
/// takes a moment and a Stop button. What can't be had is told.
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when it was stopped; otherwise why there are none.
pub(super) async fn fetching(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    promise: Promise,
) -> Result<Staged, ArchiveError> {
    let (verb, failure) = match promise {
        Promise::Copied => (SkippedVerb::Pasted, ArchiveFailure::Paste),
        Promise::Dropped => (SkippedVerb::Copied, ArchiveFailure::Drop),
    };
    let doing = Doing::Fetching(promise);
    staging(this, cx, doing, Lane::Own, verb, failure, move |source, lane, sink| {
        source.stage_promised(promise, lane, sink)
    })
    .await
}

/// Removes the staged copies in `folder`: they are done with, whether or not they went. A folder that stays is only disk
/// space.
pub(super) async fn unstage(source: &dyn Source, folder: &str) {
    if let Err(error) = source.unstage(Path::new(folder)).await {
        glint_core::crash::note(format_args!("couldn't remove the staging folder {folder}: {error}"));
    }
}

impl Explorer {
    /// The entries of the paths in the tab, in the order of `paths` (`None` for one the tab doesn't list): its
    /// listing's and a search's results. The paths are text, so an entry whose path isn't valid Unicode is never
    /// found.
    fn entries_for(&self, tab: TabId, paths: &[String]) -> Vec<Option<FileEntry>> {
        let mut found: Vec<Option<FileEntry>> = vec![None; paths.len()];
        let Some(t) = self.tabs.get(&tab) else {
            return found;
        };
        let wanted: HashMap<String, Vec<usize>> = paths.iter().enumerate().fold(HashMap::new(), |mut m, (i, p)| {
            m.entry(p.to_lowercase()).or_default().push(i);
            m
        });
        let listed = t.every_entry();
        let searched = t.find.iter().flat_map(|f| f.entries.iter());
        for entry in listed.chain(searched) {
            if let Some(at) = entry.path.to_str().and_then(|path| wanted.get(&path.to_lowercase())) {
                for &i in at {
                    if let Some(slot) = found.get_mut(i) {
                        slot.get_or_insert_with(|| entry.clone());
                    }
                }
            }
        }
        found
    }

    /// What an archive of `paths` is called without its ending, before anybody names it.
    #[must_use]
    pub fn archive_name(&self, paths: &[String]) -> String {
        let Some(first) = paths.first() else {
            return String::new();
        };
        match self
            .entries_for(self.active_tab_id(), std::slice::from_ref(first))
            .pop()
        {
            Some(Some(entry)) => archive_stem(&entry.name, entry.dir),
            _ => archive_stem(base_name(first), false),
        }
    }

    /// Compress to: `paths` (on disk) into an archive next to them (a zip unless `format` says a 7z or a tar.zst),
    /// named after the first one as Explorer does, then selected and renamed in place like a new folder. A zip or a
    /// 7z can have a `password`, which the caller asks for. Ctrl+Z takes it back.
    ///
    /// Items in an archive say the archive is read-only; items in a folder Windows keeps closed say
    /// so. Where the archive is made outside the folder on screen, [`ArchiveNotice::Compressed`] says so.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn compress(
        &mut self,
        paths: Vec<String>,
        format: CompressFormat,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let packing = Packing {
            password,
            ..format.into()
        };
        self.compress_with(paths, packing, None, cx)
    }

    /// Compress with options: as [`Explorer::compress`], packed as `packing` says and called `name` (without the
    /// ending) where one was given, which isn't asked for again. An archive that is split is several files: Ctrl+Z
    /// takes them all back.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn compress_with(
        &mut self,
        paths: Vec<String>,
        mut packing: Packing,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab = self.active_tab_id();
        let Some(first_path) = paths.first().cloned() else {
            return Task::ready(());
        };
        let entries = self.entries_for(tab, &paths);
        // An archive file on disk can be compressed; what is inside one can't (core says so too). A path the tab
        // doesn't list is judged by the tab.
        let unlisted = entries.iter().any(Option::is_none);
        if entries.iter().flatten().any(is_archived) || (unlisted && self.archive_of(Some(tab)).is_some()) {
            Self::read_only_notice(cx);
            return Task::ready(());
        }
        if entries.iter().flatten().any(is_closed) {
            self.closed_notice(Some(tab), cx);
            return Task::ready(());
        }
        let folder = parent_path(&first_path);
        if Self::kept_notice(Keeper::of_list(&folder), cx) || Self::device_notice(&[&folder], cx) {
            return Task::ready(());
        }
        let (first_name, first_dir) = match entries.first().and_then(Option::as_ref) {
            Some(first) => (first.name.clone(), first.dir),
            None => (base_name(&first_path).to_string(), false),
        };
        let named = name.is_some();
        let stem = name.unwrap_or_else(|| archive_stem(&first_name, first_dir));
        let name = format!("{stem}.{}", packing.format.ext());
        packing.password = packing.password.filter(|p| !p.is_empty());
        let subject = if paths.len() == 1 {
            Subject::One(first_name)
        } else {
            Subject::Many(paths.len())
        };
        let request = CompressRequest {
            paths,
            folder: folder.clone(),
            name,
            packing,
        };
        cx.spawn(async move |this, cx| {
            let staged = staging(
                &this,
                cx,
                Doing::Compressing(subject.clone()),
                Lane::Own,
                SkippedVerb::Added,
                ArchiveFailure::Compress(subject.clone()),
                move |source, lane, sink| source.compress(request, lane, sink),
            )
            .await;
            // Core names the archive it made as text: the one file, or every part, the first one first.
            let made: Vec<PathBuf> = staged
                .map(|staged| staged.paths.iter().map(PathBuf::from).collect())
                .unwrap_or_default();
            let Some(zip) = made.first().cloned() else {
                return;
            };
            // The parts of an archive have to keep one name.
            let whole = made.len() == 1;
            let navigation = this
                .update(cx, |this, cx| {
                    let name = into_text(zip.file_name().unwrap_or_default());
                    let name = split_name(&name).map(str::to_owned).unwrap_or(name);
                    this.remember_undo(UndoWhat::Compress(name), UndoAction::Recycle(made), cx);
                    // The folder is the first item's, named as text like the items.
                    let made_in = Location::parse(&folder);
                    let shown = this
                        .tabs
                        .get(&tab)
                        .is_some_and(|t| t.find.is_none() && t.location.same(&made_in));
                    if shown {
                        Some(this.show_in(tab, made_in, Some(vec![zip.clone()]), cx))
                    } else {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Compressed {
                            what: subject,
                            zip: zip.clone(),
                        }));
                        None
                    }
                })
                .ok()
                .flatten();
            // Named in place, like a new folder, once it is shown: not if the person has moved on meanwhile.
            if let Some(navigation) = navigation
                && navigation.await
                && whole
                && !named
            {
                this.update(cx, |this, cx| this.rename_made(tab, &zip, cx)).ok();
            }
        })
    }

    /// Pack archive (items dropped on a zip or a 7z): `paths` on disk added at the top of `archive`, a name already
    /// there numbered, then the archive selected where its folder is shown. Where it isn't shown,
    /// [`ArchiveNotice::Added`] says what was added. An add that fails or is stopped leaves the archive as it was.
    /// There is no undo step, since the archive is rewritten in place.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn add_to_archive(&mut self, paths: Vec<PathBuf>, archive: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        if paths.is_empty() || Self::device_notice(&paths, cx) {
            return Task::ready(());
        }
        let tab = self.active_tab_id();
        // Names are only shown.
        let name_of = |path: &Path| into_text(path.file_name().unwrap_or_default());
        let what = match paths.as_slice() {
            [one] => Subject::One(name_of(one)),
            _ => Subject::Many(paths.len()),
        };
        let archive_name = name_of(&archive);
        cx.spawn(async move |this, cx| {
            let target = archive.clone();
            let added = staging(
                &this,
                cx,
                Doing::AddingTo {
                    what: what.clone(),
                    archive: archive_name.clone(),
                },
                Lane::Own,
                SkippedVerb::Added,
                ArchiveFailure::AddTo {
                    what: what.clone(),
                    archive: archive_name,
                },
                move |source, lane, sink| source.add_to_archive(paths, &target, lane, sink),
            )
            .await;
            if added.is_err() {
                return;
            }
            let reading = this
                .update(cx, |this, cx| {
                    let folder = archive.parent().unwrap_or(&archive);
                    let reading = this.show_again(tab, folder, vec![archive.clone()], cx);
                    if reading.is_none() {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Added {
                            what,
                            archive: archive.clone(),
                        }));
                    }
                    reading
                })
                .ok()
                .flatten();
            if let Some(reading) = reading {
                reading.await;
            }
        })
    }

    /// Extract here: the archive file at `path` (on disk, not in another archive) into a new folder next to it, named
    /// after it (Explorer's Extract All); a single compressed file (.gz…) comes out as the file itself. Ctrl+Z takes
    /// it back. Shown selected where the archive is; elsewhere [`ArchiveNotice::Extracted`] offers to open it.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn extract_here(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        let subject = Subject::One(name.clone());
        cx.spawn(async move |this, cx| {
            let archive = path.clone();
            let staged = staging(
                &this,
                cx,
                Doing::Extracting(subject.clone()),
                Lane::Own,
                SkippedVerb::Extracted,
                ArchiveFailure::Extract(subject),
                move |source, lane, sink| source.extract_here(&archive, lane, sink),
            )
            .await;
            let Ok(staged) = staged else {
                return;
            };
            let whole = staged.skipped.is_empty();
            let navigation = this
                .update(cx, |this, cx| {
                    this.remember_undo(
                        UndoWhat::Extract(name),
                        // The folder extracted into is named as text.
                        UndoAction::Recycle(vec![PathBuf::from(&staged.folder)]),
                        cx,
                    );
                    // One file out of a .gz is shown where it is; a folder is opened.
                    let file =
                        staged.paths.len() == 1 && staged.paths.first().is_some_and(|p| same_path(p, &staged.folder));
                    let here = this
                        .tabs
                        .get(&tab)
                        .filter(|t| {
                            t.find.is_none()
                                && path
                                    .parent()
                                    .is_some_and(|folder| same_item(Path::new(&t.location.os_text()), folder))
                        })
                        .map(|t| t.location.clone());
                    if let Some(folder) = here {
                        Some(this.show_in(tab, folder, Some(vec![staged.folder.clone().into()]), cx))
                    } else {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Extracted {
                            archive: path.clone(),
                            // glint-core names what it made as text.
                            folder: PathBuf::from(&staged.folder),
                            file,
                        }));
                        None
                    }
                })
                .ok()
                .flatten();
            if let Some(navigation) = navigation {
                navigation.await;
            }
            if whole {
                recycle_extracted(&this, cx, path).await;
            }
        })
    }

    /// The archive file at `path` extracted where `to` says. Ctrl+Z takes what came out back. With `open` the folder it
    /// went to is opened, else it is shown selected where that folder is on screen; elsewhere
    /// [`ArchiveNotice::Extracted`] offers to.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn extract_to(&mut self, path: &Path, to: ExtractTo, open: bool, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let path = path.to_path_buf();
        let name = into_text(path.file_name().unwrap_or_default());
        let subject = Subject::One(name.clone());
        cx.spawn(async move |this, cx| {
            let archive = path.clone();
            let staged = staging(
                &this,
                cx,
                Doing::Extracting(subject.clone()),
                Lane::Own,
                SkippedVerb::Extracted,
                ArchiveFailure::Extract(subject),
                move |source, lane, sink| source.extract_to(&archive, to, lane, sink),
            )
            .await;
            let Ok(staged) = staged else {
                return;
            };
            let whole = staged.skipped.is_empty();
            let folder = PathBuf::from(&staged.folder);
            let made: Vec<PathBuf> = staged.paths.iter().map(PathBuf::from).collect();
            let navigation = this
                .update(cx, |this, cx| {
                    this.remember_undo(UndoWhat::Extract(name), UndoAction::Recycle(made.clone()), cx);
                    let here = Location::from_path(&folder);
                    let shown = this
                        .tabs
                        .get(&tab)
                        .is_some_and(|t| t.find.is_none() && t.location.same(&here));
                    if shown || open {
                        return Some(if shown {
                            this.show_in(tab, here, Some(made), cx)
                        } else {
                            let options = NavOptions {
                                select: Some(made),
                                ..NavOptions::in_tab(tab)
                            };
                            this.navigate_task(here, options, cx)
                        });
                    }
                    let (folder, file) = match made.as_slice() {
                        [one] => (one.clone(), true),
                        _ => (folder, false),
                    };
                    cx.emit(ExplorerEvent::Archive(ArchiveNotice::Extracted {
                        archive: path.clone(),
                        folder,
                        file,
                    }));
                    None
                })
                .ok()
                .flatten();
            if let Some(navigation) = navigation {
                navigation.await;
            }
            if whole {
                recycle_extracted(&this, cx, path).await;
            }
        })
    }

    /// What in the archive file at `path` wants a password that isn't known yet.
    #[must_use = "dropping the task stops asking"]
    pub fn wants_password(&self, path: &Path, cx: &Context<Self>) -> Task<Option<String>> {
        let asking = self.source.wants_password(path);
        cx.spawn(async move |_, _| asking.await)
    }

    /// The Open / Show button of [`ArchiveNotice::Extracted`]: opens the extracted `folder`, or shows a single
    /// extracted file in its folder, selected. Resolves whether it opened.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn show_extracted(&mut self, folder: &Path, file: bool, cx: &mut Context<Self>) -> Task<bool> {
        let location = Location::from_path(folder);
        if file {
            self.navigate_task(location.parent(), NavOptions::default().selecting(folder), cx)
        } else {
            self.navigate_task(location, NavOptions::default(), cx)
        }
    }
}

impl Explorer {
    /// Does the work [`ExplorerEvent::FromArchive`] asks for: extracts the items, then finishes the job.
    ///
    /// - [`ArchiveJob::CopyTo`]: stages, copies the copies into the other pane's folder through Windows' file engine
    ///   (progress, *Replace or Skip*) and shows them there ([`Explorer::copy_staged`]), then removes the staged
    ///   copies.
    /// - [`ArchiveJob::PutInto`]: stages, and puts the copies into the archive in the other pane.
    /// - [`ArchiveJob::ToClipboard`]: stages, puts the copies on the clipboard ([`Explorer::copied_staged`]); Glint
    ///   removes them itself once they are off the clipboard.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn run_archive_job(job: ArchiveJob, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| match job {
            ArchiveJob::CopyTo {
                paths,
                target_tab,
                target,
            } => {
                if paths.is_empty() {
                    return;
                }
                let Ok(staged) = extracting(&this, cx, paths, StagePurpose::Copy).await else {
                    return;
                };
                let Ok(source) = this.update(cx, |this, _| this.source.clone()) else {
                    return;
                };
                // The staged copies are named as text.
                let copies = staged.paths.iter().map(PathBuf::from).collect();
                let copying = this.update(cx, |this, cx| this.copy_staged(copies, target_tab, target, cx));
                if let Ok(copying) = copying {
                    copying.await;
                }
                unstage(&*source, &staged.folder).await;
            }
            ArchiveJob::PutInto { paths, archive, dest } => {
                if paths.is_empty() {
                    return;
                }
                // They stay until glint-core clears them away, as what happens to taken names may yet be asked.
                let Ok(staged) = extracting(&this, cx, paths, StagePurpose::Out).await else {
                    return;
                };
                let copies = staged.paths.into_iter().map(PathBuf::from).collect();
                if let Ok(putting) = this.update(cx, |this, cx| this.put_into(archive, dest, copies, cx)) {
                    putting.await;
                }
            }
            ArchiveJob::ToClipboard { paths } => {
                if paths.is_empty() {
                    return;
                }
                let Ok(staged) = extracting(&this, cx, paths, StagePurpose::Out).await else {
                    return;
                };
                // The staged copies are named as text.
                let copies = staged.paths.into_iter().map(PathBuf::from).collect();
                if let Ok(setting) = this.update(cx, |this, cx| this.copied_staged(copies, cx)) {
                    setting.await;
                }
            }
        })
    }

    /// Dragging items out of an archive: they are extracted first (Windows' drag carries files), and the copies' paths
    /// come back. The caller then drags them as copies, with
    /// [`start_drag_out`](crate::platform::dragdrop::start_drag_out) and
    /// [`Offer::CopyOnly`](crate::platform::dragdrop::Offer::CopyOnly). If that drag ends
    /// [`DragEnd::Released`](crate::platform::dragdrop::DragEnd::Released) (the button came up while they were being
    /// made), call [`Explorer::drag_released`], and if it fails [`Explorer::drag_failed`]. A big selection can take
    /// longer to extract than the button is held: then the next drag of the same items finds them ready and resolves at
    /// once (unless they are gone meanwhile, when they are extracted again). `Err` is the reason (already told, except
    /// a cancel).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn drag_from_archive(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<String>, ArchiveError>> {
        let key = drag_key(&paths);
        let ready = self
            .archives
            .ready_drag
            .take()
            .and_then(|(ready, copies)| (ready == key).then_some(copies));
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            if let Some(copies) = ready
                && source.all_exist(copies.iter().map(PathBuf::from).collect()).await
            {
                return Ok(copies);
            }
            extracting(&this, cx, paths, StagePurpose::Out)
                .await
                .map(|staged| staged.paths)
        })
    }

    /// The drag of the copies [`Explorer::drag_from_archive`] made did not start (the button was already up): they
    /// are kept for the next drag of the same `paths`, and the person is told ([`ArchiveNotice::ReadyToDrag`]).
    pub fn drag_released(&mut self, paths: &[String], copies: Vec<String>, cx: &mut Context<Self>) {
        self.archives.ready_drag = Some((drag_key(paths), copies));
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::ReadyToDrag));
    }

    /// Forgets the copies kept by [`Explorer::drag_released`], once something was unblocked: they have the
    /// "downloaded" mark that their archive had when they were extracted. The next drag extracts them again.
    pub fn forget_ready_drag(&mut self) {
        self.archives.ready_drag = None;
    }

    /// Deletes the copies kept by [`Explorer::drag_released`], when they are of something in `archives`.
    pub(super) fn drop_ready_drag_of(&mut self, archives: &[String], cx: &mut Context<Self>) {
        let is_of_them = |(paths, _): &mut (String, Vec<String>)| {
            let mut paths = paths.lines().map(Location::parse);
            paths.any(|path| archives.iter().any(|archive| path.is_in(archive)))
        };
        let Some((_, copies)) = self.archives.ready_drag.take_if(is_of_them) else {
            return;
        };
        let source = self.source.clone();
        cx.spawn(async move |_, _| {
            for copy in copies {
                // A folder that stays is only disk space.
                if let Err(error) = source.unstage(Path::new(&copy)).await {
                    glint_core::crash::note(format_args!("couldn't remove the staging folder {copy}: {error}"));
                }
            }
        })
        .detach();
    }

    /// The drag of the extracted copies failed: says `Couldn't drag these items` with the message.
    pub fn drag_failed(message: String, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
            what: ArchiveFailure::Drag,
            message,
        }));
    }
}

impl Explorer {
    /// Opens a file in an archive or on a phone with its app: a read-only temporary copy of it, so changes can't be lost
    /// silently. Failing says `Notice::CouldNotOpenFile`.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_archived(entry: &FileEntry, cx: &mut Context<Self>) -> Task<()> {
        Self::open_archived_with(entry, OpenHow::Default, cx)
    }

    /// "Open with" an app of your choice (or the editor in Settings) for a file in an archive or on a phone: the temporary
    /// copy is opened the way `how` says.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_archived_with(entry: &FileEntry, how: OpenHow, cx: &mut Context<Self>) -> Task<()> {
        // Both kinds of path are text.
        let path = into_text(entry.path.clone());
        let name = entry.name.clone();
        let doing = if is_on_device(entry) {
            Doing::CopyingOut(Subject::One(name))
        } else {
            Doing::ExtractingFile(name)
        };
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let copy = busy_work(&this, cx, doing, move |source| source.extract_file(&from)).await;
            match copy {
                Some(Ok(copy)) => {
                    if let Err(error) = open_with(&this, cx, &copy, &how).await {
                        could_not_open(&this, cx, Path::new(&path), error);
                    }
                }
                // Nothing is said when reading the archive was stopped or the explorer is gone.
                Some(Err(ArchiveError::Cancelled)) | None => {}
                Some(Err(error)) => could_not_open(&this, cx, Path::new(&path), error),
            }
        })
    }

    /// A file in a shadow copy (a previous version), opened as a read-only copy: apps can't open it where it is.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_version_file(path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let doing = Doing::CopyingOut(Subject::One(name));
            let copy = busy_work(&this, cx, doing, move |source| source.version_copy(&from)).await;
            match copy {
                Some(Ok(copy)) => {
                    if let Err(error) = open_with(&this, cx, &copy, &OpenHow::Default).await {
                        could_not_open(&this, cx, &path, error);
                    }
                }
                Some(Err(error)) => could_not_open(&this, cx, &path, error),
                None => {}
            }
        })
    }

    /// Mounts a disc image (.iso, .img, .vhd, .vhdx) as a drive, and opens the new drive in `tab` (the active one by
    /// default) if one is found. Says what it mounted as, or why it couldn't.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn mount_image(&mut self, path: &Path, tab: Option<TabId>, cx: &mut Context<Self>) -> Task<()> {
        let tab = tab.unwrap_or_else(|| self.active_tab_id());
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let mounted = busy_work(&this, cx, Doing::Mounting(name.clone()), move |source| {
                source.mount_image(&from)
            })
            .await;
            match mounted {
                Some(Ok(drive)) => {
                    // The new drive shows up in This PC and the sidebar.
                    if let Ok(reading) = this.update(cx, Explorer::refresh_drives) {
                        reading.await;
                    }
                    let navigation = this.update(cx, |this, cx| {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Mounted {
                            name,
                            drive: drive.clone(),
                        }));
                        // glint-core names the drive it mounted as text.
                        drive.map(|drive| this.navigate_task(Location::parse(&drive), NavOptions::in_tab(tab), cx))
                    });
                    if let Ok(Some(navigation)) = navigation {
                        navigation.await;
                    }
                }
                Some(Err(error)) => {
                    this.update(cx, |_, cx| {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
                            what: ArchiveFailure::Mount(name),
                            message: error.to_string(),
                        }));
                    })
                    .ok();
                }
                None => {}
            }
        })
    }

    /// A disc or disk image opens as it does from File Explorer: mounted (and its drive shown here, with no File
    /// Explorer window) when Windows' Mount is its default app, else in the app chosen for it.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_disk_image(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let path = path.to_path_buf();
        let asking = self.source.mounts_by_default(&path);
        cx.spawn(async move |this, cx| {
            let mounting = asking.await;
            let task = this.update(cx, |this, cx| {
                if mounting {
                    this.mount_image(&path, None, cx)
                } else {
                    let opening = this.open_file(&path, None, cx);
                    cx.spawn(async move |_, _| {
                        opening.await;
                    })
                }
            });
            if let Ok(task) = task {
                task.await;
            }
        })
    }

    /// Does the work [`ExplorerEvent::Handoff`] hands over: opens a previous version, a disk image or a file in an
    /// archive.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn handoff(&mut self, handoff: Handoff, cx: &mut Context<Self>) -> Task<()> {
        match handoff {
            Handoff::VersionFile(path) => Self::open_version_file(&path, cx),
            Handoff::DiskImage(path) => self.open_disk_image(&path, cx),
            Handoff::ArchivedFile(entry) => Self::open_archived(&entry, cx),
        }
    }
}
