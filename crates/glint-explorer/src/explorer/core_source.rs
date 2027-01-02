//! [`CoreSource`] is the [`Source`] the app uses, which runs each call through glint-core on core's runtime.

use super::actions_types::{Measured, PinState, QuarterTurn};
use super::archive_types::{
    ArchiveChange, ExtractTo, OpenHow, ProgressSink, Promise, StageProgress, StagePurpose, Staged,
};
use super::errors::{
    AccessError, ArchiveError, ClipboardError, CreateError, EjectError, FileOpError, FindError, InsideError,
    MountError, NewMenuError, OpenError, OpenWithError, QueueError, ResolveError, RevealError, ShellError, SizesError,
    VersionError,
};
use super::everything::Beside;
use super::find_types::{FindOptions, Found, SearchIndex};
use super::inside::InsideRequest;
use super::ops_types::{
    ClipboardFiles, ClipboardMode, FileOp, ItemResult, JobKind, MoveItem, NewItem, NewKind, Performed,
};
use super::source::{CompressRequest, DriveList, Effect, Fut, Resolved, Source};
use super::types::{KnownFolder, KnownId, ListError, Listed};
use crate::core_bridge;
use crate::unheard::{Unheard, unheard};
use glint_core::access::Access;
use glint_core::archive::{ExtractPurpose, Forgotten};
use glint_core::held::{Going, Held};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::host::ipc::Channel;
use glint_core::host::{AppHandle, Manager as _, Window};
use glint_core::links;
use glint_core::queue::Origin;
use glint_core::shell::Mover;
use glint_core::shift::{Shift, Shifted};
use glint_model::covers::{self, Covers};
use glint_model::entries::by_name;
use glint_model::location::Location;
use glint_model::merged;
use glint_model::paths::into_text;
use glint_win::network::Mapping;
use glint_win::text::exact_path;
use std::collections::HashMap;
use std::ffi::OsString;
use std::future::ready;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// [`Source`] backed by glint-core.
pub struct CoreSource {
    app: AppHandle,
    /// Searches being ended on a blocking thread: a search started after waits for them, so a late Stop can't
    /// end the new search in the same lane.
    cancels: Arc<Mutex<Vec<async_channel::Receiver<()>>>>,
}

impl CoreSource {
    /// A source for the app handle `core_bridge::init` made (`cx.global::<Core>().app.clone()`).
    #[must_use]
    pub fn new(app: AppHandle) -> Self {
        CoreSource {
            app,
            cancels: Arc::default(),
        }
    }

    /// The window shell dialogs and watchers belong to: the main window, else any.
    fn window(&self) -> Option<Window> {
        core_bridge::main_window_of(&self.app)
    }
}

/// A folder with this many items or more has its rows made on several threads.
const ROWS_ON_THREADS: usize = 4096;

/// core's answer for a folder, as the explorer keeps it: the entries core read become rows directly (each name is
/// moved, not copied; its path, lowercase name and extension are made beside it), a big folder's on several
/// threads. Runs on the thread that read the folder.
fn shape(listing: glint_core::fsx::Listing) -> Listed {
    use glint_core::fsx::Listing;
    use rayon::prelude::*;
    match listing {
        Listing::Folder {
            path,
            entries,
            elapsed,
            from_index,
            archive,
        } => {
            let row = |entry| core_bridge::file_entry(entry, &path, None);
            let rows: Vec<glint_model::entries::FileEntry> = if entries.len() >= ROWS_ON_THREADS {
                entries.into_par_iter().map(row).collect()
            } else {
                entries.into_iter().map(row).collect()
            };
            Listed {
                entries: Arc::from(rows),
                // glint-core names the folder it listed as text.
                path: Location::parse(&path),
                elapsed,
                // glint-core names the archive and the file it is in as text.
                archive: archive.map(|a| glint_model::entries::InArchive {
                    path: Location::parse(&a.path),
                    outer: PathBuf::from(a.outer),
                    format: a.format,
                    entries: a.entries,
                    cached: a.cached,
                    read_ms: a.read_ms,
                }),
                from_index,
            }
        }
        Listing::Items {
            location,
            entries,
            origins,
            elapsed,
        } => {
            let mut origins = origins.into_iter();
            let rows: Vec<glint_model::entries::FileEntry> = entries
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, "", origins.next()))
                .collect();
            Listed {
                entries: Arc::from(rows),
                // glint-core names the place it listed as text.
                path: Location::parse(&location),
                elapsed,
                archive: None,
                from_index: false,
            }
        }
    }
}

/// A library as the tests of this crate write one: a folder on each line, the last of which gets what is put into it.
#[cfg(test)]
pub(super) fn library_of_lines(file: &Path) -> Option<merged::Merged> {
    let folders: Vec<PathBuf> = std::fs::read_to_string(file).ok()?.lines().map(PathBuf::from).collect();
    Some(merged::Merged {
        name: "Papers".into(),
        into: folders.last()?.clone(),
        folders,
    })
}

/// The folders that `file` stands for, listed as one. One that can't be read is left out, as on a drive that is away,
/// unless there is no other.
///
/// # Errors
///
/// When the file says nothing, or none of its folders can be read.
async fn list_merged(file: PathBuf) -> Result<Listed, ListError> {
    let location = Location::from_path(&file);
    let reading = async_runtime::spawn_blocking(move || merged::read(&file)).await;
    let Some(merged) = reading.ok().flatten() else {
        let path = location.text().into_owned();
        let gone = glint_core::fsx::Error::NotFound(path.clone());
        return Err(ListError::other(&path, gone.to_string()));
    };
    let (mut entries, mut elapsed, mut failed) = (Vec::new(), 0., None);
    let mut any = false;
    for folder in &merged.folders {
        match glint_core::fsx::list_folder(into_text(folder.clone()), shape).await {
            Ok(listed) => {
                any = true;
                elapsed += listed.elapsed;
                entries.extend(listed.entries.iter().cloned());
            }
            Err(error) => failed = Some(error),
        }
    }
    if let Some(error) = failed.filter(|_| !any) {
        return Err(error);
    }
    // As the engine sorts one: folders first, then by name.
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| by_name(a, b)));
    Ok(Listed {
        path: location,
        entries: Arc::from(entries),
        elapsed,
        archive: None,
        from_index: false,
    })
}

impl Source for CoreSource {
    fn list(&self, location: &Location) -> Fut<Result<Listed, ListError>> {
        if let Location::Disk(file) = location
            && merged::is(file)
        {
            let running = async_runtime::spawn(list_merged(file.clone()));
            return Box::pin(async move {
                running
                    .await
                    .unwrap_or_else(|e| Err(ListError::other("", e.to_string())))
            });
        }
        // glint-core lists a folder, a folder in an archive or a place by its path as text.
        let path = location.text().into_owned();
        let job = async move {
            // Read and made into rows on one blocking thread: one trip there and back.
            glint_core::fsx::list_folder(path, shape).await
        };
        let running = async_runtime::spawn(job);
        Box::pin(async move {
            // Two layers: the core task may panic (outer Err), the folder may not list (inner Err).
            running
                .await
                .unwrap_or_else(|e| Err(ListError::other("", e.to_string())))
        })
    }

    fn stamp(&self, location: &Location) -> Fut<Option<f64>> {
        // No date says whether anything in several folders changed.
        if matches!(location, Location::Disk(file) if merged::is(file)) {
            return Box::pin(ready(None));
        }
        // glint-core reads a folder's date by its path as text.
        let path = location.text().into_owned();
        // A share that is slow to answer holds the thread it is asked on: not one of the runtime's few workers.
        let running = async_runtime::spawn_blocking(move || glint_core::fsx::folder_stamp(&path).ok());
        Box::pin(async move { running.await.ok().flatten() })
    }

    fn drives(&self) -> Fut<Result<DriveList, JoinError>> {
        let app = self.app.clone();
        let window = self.window();
        let (sender, late) = async_channel::unbounded();
        // Nobody listens any more once there is a newer list.
        let answered = move |late| unheard(sender.try_send(late), Unheard::Left);
        let running = async_runtime::spawn(async move {
            let drives = glint_core::fsx::list_drives(answered).await?;
            if let Some(window) = window {
                let list = |which: fn(&glint_core::fsx::Drive) -> bool| {
                    let drives = drives.iter().filter(|drive| which(drive));
                    drives.map(|drive| drive.path.clone()).collect()
                };
                let (roots, silent) = (
                    list(glint_core::fsx::Drive::is_ejectable),
                    list(|drive| drive.kind == glint_core::fsx::DriveKind::Unknown),
                );
                // Beside it: a drive that has to wake up for it doesn't hold up the list.
                async_runtime::spawn(async move {
                    if let Some(state) = app.try_state::<glint_core::watch::FolderWatcher>()
                        && let Err(error) = glint_core::watch::mind_drives(window, state, roots, silent).await
                    {
                        glint_core::crash::note(format_args!("a drive that is ejected isn't noticed: {error}"));
                    }
                });
            }
            Ok::<_, JoinError>(drives)
        });
        Box::pin(async move {
            let drives = running.await??;
            Ok(DriveList { drives, late })
        })
    }

    fn known_folders(&self) -> Fut<Vec<KnownFolder>> {
        let running = async_runtime::spawn_blocking(known_folders);
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn resolve(&self, text: &str) -> Fut<Result<Resolved, ResolveError>> {
        let running = async_runtime::spawn(glint_core::fsx::resolve_path(text.to_string()));
        Box::pin(async move {
            let found = running.await??;
            // glint-core names what it found as text.
            Ok(if found.dir || merged::is(Path::new(&found.path)) {
                Resolved::Folder(Location::parse(&found.path))
            } else {
                Resolved::File(PathBuf::from(found.path))
            })
        })
    }

    fn start_typed(&self, line: &str, folder: &Path) -> Fut<Result<bool, String>> {
        let starting = glint_core::shell::start_typed(line.to_string(), folder.to_path_buf());
        let running = async_runtime::spawn(starting);
        Box::pin(async move {
            let started = running.await.map_err(|error| error.to_string())?;
            started.map_err(|error| error.to_string())
        })
    }

    fn open_item(&self, path: &Path) -> Fut<Result<Option<PathBuf>, OpenError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(OpenError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::open_item(window, path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn grant_access(&self, folder: &Path) -> Fut<Result<Access, AccessError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(AccessError::NoWindow) });
        };
        // glint-core asks for a folder named as text.
        let running = async_runtime::spawn(glint_core::access::grant_access(window, into_text(folder)));
        Box::pin(async move { Ok(running.await??) })
    }

    fn watch(&self, folders: Vec<PathBuf>) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let app = self.app.clone();
        // glint-core watches folders named as text.
        let folders = folders.into_iter().map(into_text).collect();
        // The watchers are core's. A folder that can't be watched only isn't refreshed live (F5 still does), so the
        // failure is noted rather than said.
        async_runtime::spawn(async move {
            let Some(state) = app.try_state::<glint_core::watch::FolderWatcher>() else {
                glint_core::crash::note(format_args!(
                    "no folder is refreshed live: core's watchers aren't set up"
                ));
                return;
            };
            if let Err(error) = glint_core::watch::watch_dirs(window, state, folders).await {
                glint_core::crash::note(format_args!("a folder on screen isn't refreshed live: {error}"));
            }
        });
        true
    }

    fn file_op(&self, op: FileOp, mover: Mover) -> Fut<Result<Performed, FileOpError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(FileOpError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::file_op(window, core_op(op), mover));
        Box::pin(async move {
            let done = running.await??;
            Ok(Performed {
                completed: done.completed,
                items: done
                    .items
                    .into_iter()
                    .map(|item| ItemResult {
                        from: item.from,
                        to: item.to,
                    })
                    .collect(),
                uncarried: done.uncarried,
            })
        })
    }

    fn in_the_way(&self, paths: Vec<PathBuf>, going: Going) -> Fut<Option<Held>> {
        let looking = async_runtime::spawn_blocking(move || {
            // A preview of this app's own may have one of them open.
            let texts: Vec<String> = paths.iter().map(into_text).collect();
            let _freed = glint_core::host::previews::release(&texts);
            glint_core::held::in_the_way(&paths, going)
        });
        Box::pin(async move { looking.await.ok().flatten() })
    }

    fn queue_wants(&self, kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<bool> {
        let running = async_runtime::spawn(glint_core::shell::is_for_queue(kind, sources, merged::target(&dest)));
        Box::pin(async move { running.await.unwrap_or(false) })
    }

    fn queue_add(
        &self,
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        origin: Origin,
    ) -> Fut<Result<u64, QueueError>> {
        // The queue takes the paths themselves: a name can hold an unpaired surrogate, which text can't.
        let running = async_runtime::spawn(glint_core::queue::queue_add(
            self.app.clone(),
            kind,
            sources,
            merged::target(&dest),
            origin,
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_set_files(&self, paths: Vec<PathBuf>, mode: ClipboardMode) -> Fut<Result<(), ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_set_files(window, paths, mode));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_get_files(&self) -> Fut<Result<Option<ClipboardFiles>, ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_get_files(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_clear(&self) -> Fut<Result<(), ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_clear(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_paste_file(&self, folder: &Path) -> Fut<Result<Option<PathBuf>, ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        // glint-core makes the pasted file in a folder given as text, and names it as text.
        let running = async_runtime::spawn(glint_core::shell::clipboard_paste_file(
            window,
            into_text(merged::target(folder)),
        ));
        Box::pin(async move { Ok(running.await??.map(PathBuf::from)) })
    }

    fn paste_as_links(&self, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<Result<links::Report, JoinError>> {
        let running = async_runtime::spawn(links::paste_as_links(sources, merged::target(&dest)));
        Box::pin(async move { running.await? })
    }

    fn names_before(&self, paths: Vec<PathBuf>) -> Fut<Result<Vec<OsString>, FileOpError>> {
        let running = async_runtime::spawn(glint_core::recycle::names_before(paths));
        Box::pin(async move { Ok(running.await??) })
    }

    fn recycle_empty(&self) -> Fut<Result<bool, FileOpError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(FileOpError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::recycle::recycle_empty(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn create_entry(&self, parent: &Path, name: &str, item: NewItem) -> Fut<Result<PathBuf, CreateError>> {
        // glint-core makes the item in a folder given as text.
        let running = async_runtime::spawn(glint_core::fsx::create_entry(
            into_text(merged::target(parent)),
            name.to_string(),
            item,
        ));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn new_kinds(&self) -> Fut<Result<Vec<NewKind>, NewMenuError>> {
        let running = async_runtime::spawn(glint_core::newmenu::new_kinds());
        Box::pin(async move { Ok(running.await??) })
    }

    fn new_file(&self, folder: &Path, ext: &str) -> Fut<Result<Option<PathBuf>, NewMenuError>> {
        // The New menu's files are made in a folder given as text.
        let running = async_runtime::spawn(glint_core::newmenu::new_file(
            into_text(merged::target(folder)),
            ext.to_string(),
        ));
        Box::pin(async move { Ok(running.await??.map(PathBuf::from)) })
    }

    fn eject(&self, path: &str) -> Fut<Result<(), EjectError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(EjectError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::eject_drive(window, path.into()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn map_drive(&self, mapping: Mapping) -> Fut<Result<bool, EjectError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(EjectError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::map_drive(window, mapping));
        Box::pin(async move { Ok(running.await??) })
    }

    fn unmap_drive(&self, path: &str) -> Fut<Result<(), EjectError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(EjectError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::unmap_drive(window, path.into()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn stage(
        &self,
        paths: Vec<String>,
        purpose: StagePurpose,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_stage(
            paths,
            purpose,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn compress(
        &self,
        request: CompressRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_compress(
            request.paths,
            request.folder,
            request.name,
            lane.to_string(),
            request.packing,
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn add_to_archive(
        &self,
        paths: Vec<PathBuf>,
        archive: &Path,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_add(
            paths,
            archive.to_path_buf(),
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn change_archive(
        &self,
        archive: &Path,
        change: ArchiveChange,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_change(
            archive.to_path_buf(),
            change,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn taken_in_archive(
        &self,
        archive: &Path,
        folder: String,
        paths: Vec<PathBuf>,
    ) -> Fut<Result<Vec<String>, ArchiveError>> {
        let looking = async_runtime::spawn(glint_core::archive::archive_taken(archive.to_path_buf(), folder, paths));
        Box::pin(async move { Ok(looking.await??) })
    }

    fn extract_here(&self, path: &Path, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>> {
        // Core's archive calls take paths as text.
        let path = into_text(path);
        let running = async_runtime::spawn(glint_core::archive::archive_extract_here(
            path,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn shift(&self, shift: Shift) -> Fut<Result<Shifted, JoinError>> {
        let running = async_runtime::spawn(glint_core::shift::shift(shift));
        Box::pin(async move { running.await? })
    }

    fn forget_passwords(&self, shown: &[String], unused: Duration) -> Forgotten {
        glint_core::archive::forget_passwords(shown, unused)
    }

    fn idle(&self) -> Duration {
        glint_win::input::idle()
    }

    fn extract_to(
        &self,
        path: &Path,
        to: ExtractTo,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        // Core's archive calls take paths as text.
        let running = async_runtime::spawn(glint_core::archive::archive_extract_to(
            into_text(path),
            to,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn archive_for_the_bin(&self, path: &Path) -> Fut<Option<Vec<PathBuf>>> {
        let path = path.to_path_buf();
        let looking = async_runtime::spawn_blocking(move || glint_core::archive::for_the_bin(&path));
        Box::pin(async move { looking.await.ok().flatten() })
    }

    fn wants_password(&self, path: &Path) -> Fut<Option<String>> {
        let asking = async_runtime::spawn(glint_core::archive::archive_wants_password(into_text(path)));
        Box::pin(async move { asking.await.ok().flatten() })
    }

    fn cancel_stage(&self, lane: &str) {
        glint_core::archive::cancel_archive_stage(lane);
    }

    fn clipboard_promises(&self) -> bool {
        glint_core::archive::clipboard_promises()
    }

    fn stage_promised(
        &self,
        promise: Promise,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let (lane, channel) = (lane.to_string(), progress_channel(progress));
        let running = match promise {
            Promise::Copied => async_runtime::spawn(glint_core::archive::clipboard_stage(lane, channel)),
            Promise::Dropped => async_runtime::spawn(glint_core::archive::dropped_stage(lane, channel)),
        };
        Box::pin(async move { Ok(running.await??) })
    }

    fn forget_dropped(&self) {
        glint_core::archive::forget_dropped();
    }

    fn is_staged(&self, path: &Path) -> bool {
        glint_core::archive::is_staged(path)
    }

    fn unstage(&self, folder: &Path) -> Fut<Result<(), ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_unstage(folder.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn extract_file(&self, path: &str) -> Fut<Result<PathBuf, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_extract(
            path.to_string(),
            ExtractPurpose::Open,
        ));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn mount_image(&self, path: &Path) -> Fut<Result<Option<String>, MountError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(MountError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::mount_disk_image(window, path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn mounts_by_default(&self, path: &Path) -> Fut<bool> {
        let running = core_bridge::call(glint_core::shell::mounts_by_default(path.to_path_buf()));
        Box::pin(async move { running.await.unwrap_or(false) })
    }

    fn version_copy(&self, path: &Path) -> Fut<Result<PathBuf, VersionError>> {
        let running = async_runtime::spawn(glint_core::versions::version_copy(path.to_path_buf()));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn all_exist(&self, paths: Vec<PathBuf>) -> Fut<bool> {
        let running = async_runtime::spawn_blocking(move || paths.iter().all(|path| exact_path(path).exists()));
        Box::pin(async move { running.await.unwrap_or(false) })
    }

    fn missing(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>> {
        let running = async_runtime::spawn_blocking(move || {
            // Whether each drive or share answers. What is on one that doesn't may still be there.
            let mut answers: HashMap<PathBuf, bool> = HashMap::new();
            let mut gone = |path: &PathBuf| {
                std::fs::symlink_metadata(exact_path(path)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
                    && path.ancestors().last().is_some_and(|root| {
                        let root = answers.entry(root.to_path_buf());
                        *root.or_insert_with_key(|root| root.metadata().is_ok())
                    })
            };
            paths.into_iter().filter(|path| gone(path)).collect::<Vec<_>>()
        });
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn open_with(&self, path: &Path, how: &OpenHow) -> Fut<Result<(), OpenWithError>> {
        match how {
            OpenHow::Default => {
                let opening = self.open_item(path);
                Box::pin(async move { opening.await.map(drop).map_err(OpenWithError::Open) })
            }
            OpenHow::Picker => {
                let Some(window) = self.window() else {
                    return Box::pin(async { Err(OpenWithError::NoWindow) });
                };
                let running = async_runtime::spawn(glint_core::shell::open_with(window, path.to_path_buf()));
                Box::pin(async move { Ok(running.await??) })
            }
            // The program starts on a blocking thread; it isn't waited for.
            OpenHow::Editor(editor) | OpenHow::EditorAt { editor, .. } => {
                let editor = editor.clone();
                let args: Vec<OsString> = match how {
                    // The program is known by its name, read as text; the file keeps its own units.
                    OpenHow::EditorAt { line, .. } => {
                        glint_model::editor::editor_args(&into_text(&editor), path, *line)
                    }
                    _ => vec![path.as_os_str().to_owned()],
                };
                let running = async_runtime::spawn_blocking(move || {
                    use std::os::windows::process::CommandExt as _;
                    std::process::Command::new(&editor)
                        .args(&args)
                        .creation_flags(glint_win::process::WITH_ERROR_BOXES)
                        .spawn()
                        .map(drop)
                });
                Box::pin(async move { running.await?.map_err(OpenWithError::Editor) })
            }
        }
    }

    fn find(
        &self,
        lane: &str,
        roots: Vec<String>,
        query: String,
        options: FindOptions,
    ) -> Fut<Result<async_channel::Receiver<Found>, FindError>> {
        let (sender, receiver) = async_channel::unbounded::<Found>();
        // Runs on core's search thread, so rows are made there, never on the UI thread.
        let channel = Channel::new(move |event| {
            sender
                .try_send(found_from(event))
                .map_err(|_| glint_core::host::Error::Gone)
        });
        let waits = std::mem::take(&mut *self.cancels.lock().unwrap_or_else(PoisonError::into_inner));
        let (app, lane) = (self.app.clone(), lane.to_string());
        let running = async_runtime::spawn(async move {
            for wait in waits {
                // Closed, with nothing sent, when that search's end is done.
                while wait.recv().await.is_ok() {}
            }
            let state = app.try_state::<glint_core::AppState>().ok_or(FindError::NotReady)?;
            let options = core_options(options);
            let roots = roots.iter().flat_map(|root| merged::folders(Path::new(root)));
            let roots = roots.map(into_text).collect();
            glint_core::find::find_files(&state, roots, query, options, channel, lane).map_err(FindError::from)
        });
        Box::pin(async move {
            running.await??;
            Ok(receiver)
        })
    }

    fn cancel_find(&self, lane: &str) {
        let (done, wait) = async_channel::bounded::<()>(1);
        {
            let mut cancels = self.cancels.lock().unwrap_or_else(PoisonError::into_inner);
            cancels.retain(|w| !w.is_closed());
            cancels.push(wait);
        }
        let (app, lane) = (self.app.clone(), lane.to_string());
        // Ending a search kills fd's process: not on the UI thread.
        async_runtime::spawn_blocking(move || {
            if let Some(state) = app.try_state::<glint_core::AppState>() {
                glint_core::find::cancel_find(&state, &lane);
            }
            drop(done);
        });
    }

    fn inside_start(&self, request: InsideRequest) -> Fut<Result<(), InsideError>> {
        let Some(window) = self.window() else {
            return Box::pin(ready(Err(InsideError::NoWindow)));
        };
        let Some(state) = self.app.try_state::<glint_core::AppState>() else {
            return Box::pin(ready(Err(InsideError::NotReady)));
        };
        let search = glint_core::TextSearch {
            query: request.query,
            path: request.path,
            matching: request.matching,
            text: request.text,
            documents: request.documents,
            exclusions: request.exclusions,
            everything: request.everything,
        };
        let starting = glint_core::run_text_search(window, search, request.id, request.max_results, &state);
        Box::pin(async move { Ok(starting.await?) })
    }

    fn inside_cancel(&self) {
        if let Some(state) = self.app.try_state::<glint_core::AppState>() {
            glint_core::cancel_search(&state);
        }
    }

    fn entries_of(&self, paths: Vec<PathBuf>) -> Fut<Vec<glint_model::entries::FileEntry>> {
        let running = async_runtime::spawn_blocking(move || {
            paths
                .iter()
                .map(|path| {
                    let entry = glint_core::fsx::entry_for_path(path, false);
                    glint_model::entries::with_details(
                        glint_model::entries::RawEntry {
                            name: entry.name,
                            path: entry.path,
                            dir: entry.dir,
                            size: entry.size,
                            modified: entry.modified,
                            created: entry.created,
                            attrs: entry.attrs,
                            origin: None,
                        },
                        "",
                    )
                })
                .collect::<Vec<_>>()
        });
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn covers(&self, folder: &Path) -> Fut<Covers> {
        let folder = folder.to_path_buf();
        let (found, finding) = async_channel::bounded(1);
        glint_core::aware::pool::spawn(glint_core::aware::Lane::Quiet, move || {
            // Nobody waits for it any more: the folder was scrolled past before its turn came.
            if found.is_closed() {
                return;
            }
            // A folder that can't be read shows nothing of what is in it.
            let first = glint_core::fsx::read_some(&folder, covers::LOOKED_AT).unwrap_or_default();
            let rows = first
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, &folder, None));
            let _ = found.try_send(covers::covers(rows));
        });
        Box::pin(async move { finding.recv().await.unwrap_or_default() })
    }

    fn search_index(&self) -> Fut<Option<SearchIndex>> {
        let running = core_bridge::call(glint_core::index::index_status());
        Box::pin(async move {
            let info = running.await.ok()?;
            let drives = info.volumes.iter().map(|v| (v.volume.as_str(), v.state));
            Some(SearchIndex::of(info.state, info.version.as_deref(), drives))
        })
    }

    fn reveal(&self, paths: Vec<PathBuf>) -> Fut<Result<(), RevealError>> {
        let running = async_runtime::spawn_blocking(move || super::shell_win::reveal(&paths));
        Box::pin(async move { running.await? })
    }

    fn forget_recent(&self, paths: Vec<String>) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::recent::recent_forget(paths));
        Box::pin(async move { Ok(running.await??) })
    }

    fn want_everything(&self, on: bool) {
        glint_core::everything::want(on);
    }

    fn everything(&self) -> Fut<Option<Beside>> {
        let running = core_bridge::call(glint_core::everything::status());
        Box::pin(async move {
            let info = running.await.ok()?;
            matches!(info.state, glint_core::everything::State::Ready).then_some(Beside {
                drives: info.drives,
                knows_sizes: info.knows_sizes,
            })
        })
    }

    fn set_wallpaper(&self, path: &Path) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::set_desktop_wallpaper(path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn rotate_image(&self, path: &Path, turn: QuarterTurn) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::rotate_image(path.to_path_buf(), turn));
        Box::pin(async move { Ok(running.await??) })
    }

    fn set_cloud_pin(&self, paths: Vec<PathBuf>, state: PinState) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::set_cloud_pin(paths, state));
        Box::pin(async move { Ok(running.await??) })
    }

    fn folder_sizes(&self, path: &str, lane: &str, index_only: bool) -> Fut<Result<Measured, SizesError>> {
        let (app, path, lane) = (self.app.clone(), path.to_string(), lane.to_string());
        let running = async_runtime::spawn(async move {
            let state = app.try_state::<glint_core::AppState>().ok_or(SizesError::NotReady)?;
            glint_core::sizes::folder_sizes(state, path, Some(index_only), lane)
                .await
                .map_err(SizesError::from)
        });
        Box::pin(async move {
            let found = running.await??;
            Ok(Measured {
                total: found.total,
                sizes: found.sizes,
                elapsed: found.elapsed,
                engine: found.engine.to_string(),
            })
        })
    }

    fn cancel_folder_sizes(&self, lane: &str) {
        let (app, lane) = (self.app.clone(), lane.to_string());
        // Ending the sizing worker's process is not for the UI thread.
        async_runtime::spawn_blocking(move || {
            if let Some(state) = app.try_state::<glint_core::AppState>() {
                glint_core::sizes::cancel_folder_sizes(&state, &lane);
            }
        });
    }

    fn effect(&self, effect: Effect) {
        match effect {
            Effect::ReportFolder(path) => glint_core::dialogs::report_folder(path),
            // Writes a small file: not on the UI thread.
            Effect::StartupHint(paths) => {
                async_runtime::spawn_blocking(move || glint_core::startup::startup_hint(paths));
            }
            Effect::BenchFirstFolder => glint_core::startup::bench_first_folder(&self.app),
        }
    }
}

/// A channel core's staging work reports to: only a changed percent is passed on (core reports often).
fn progress_channel(sink: ProgressSink) -> Channel<StageProgress> {
    let last = std::sync::atomic::AtomicI64::new(-1);
    Channel::new(move |progress: StageProgress| {
        let percent = i64::from(progress.percent());
        if last.swap(percent, std::sync::atomic::Ordering::Relaxed) != percent {
            // Core keeps going and finishes on its own when the work was left.
            unheard(sink.try_send(progress), Unheard::Left);
        }
        Ok(())
    })
}

/// A search's options as core has them.
fn core_options(options: FindOptions) -> glint_core::find::FindOptions {
    glint_core::find::FindOptions {
        away: options.away,
        hidden: options.hidden,
        respect_ignore: options.respect_ignore,
        exclude: options.exclude,
        max_results: options.max_results,
        index: glint_core::find::IndexOptions {
            fuzzy: options.matching.fuzzy,
            rank: options.matching.rank,
            marks: options.matching.marks,
        },
    }
}

/// What core's search said, as a [`Found`].
fn found_from(event: glint_core::find::FindEvent) -> Found {
    use glint_core::find::FindEvent;
    match event {
        FindEvent::Started { engine } => Found::Started { engine },
        FindEvent::Found(entries) => Found::Entries(
            entries
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, "", None))
                .collect(),
        ),
        FindEvent::Marked(marked) => Found::Marked(marked),
        FindEvent::Away(drives) => Found::Away(drives),
        FindEvent::Error(error) => Found::Error(error),
        FindEvent::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        } => Found::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        },
    }
}

/// A file operation as glint-core takes it.
fn core_op(op: FileOp) -> glint_core::shell::FileOp {
    use glint_core::shell::{Back, FileOp as Core};
    let back = |items: Vec<MoveItem>| -> Vec<Back> {
        items
            .into_iter()
            .map(|item| Back {
                path: item.path,
                folder: item.folder,
                name: item.name,
            })
            .collect()
    };
    match op {
        FileOp::Copy { sources, dest } => Core::Copy {
            sources,
            dest: merged::target(&dest),
        },
        FileOp::Move { sources, dest } => Core::Move {
            sources,
            dest: merged::target(&dest),
        },
        FileOp::Delete { paths, how, confirm } => Core::Delete { paths, how, confirm },
        FileOp::Rename { path, name } => Core::Rename { path, name },
        FileOp::MoveBack { items } => Core::MoveBack { items: back(items) },
        FileOp::Restore { items, taken } => Core::Restore {
            items: back(items),
            taken,
        },
        FileOp::Purge { paths } => Core::Purge { paths },
        FileOp::CopyInto { items } => Core::CopyInto { items: back(items) },
    }
}

/// Home, Desktop, Documents, Downloads, Pictures, Music and Videos as Windows has them for this account, those that
/// exist, without a trailing separator.
pub(crate) fn known_folders() -> Vec<KnownFolder> {
    use glint_win::shell::KnownFolder as Windows;
    let wanted = [
        (KnownId::Home, Windows::Profile),
        (KnownId::Desktop, Windows::Desktop),
        (KnownId::Documents, Windows::Documents),
        (KnownId::Downloads, Windows::Downloads),
        (KnownId::Pictures, Windows::Pictures),
        (KnownId::Music, Windows::Music),
        (KnownId::Videos, Windows::Videos),
    ];
    wanted
        .into_iter()
        .filter_map(|(id, folder)| known_folder(id, &folder.path().ok()?))
        .collect()
}

/// The known folder `id` at `path`, without its closing separators, or `None` when nothing is left. Every unit of a
/// path that isn't valid Unicode is kept.
fn known_folder(id: KnownId, path: &Path) -> Option<KnownFolder> {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
    while units
        .last()
        .is_some_and(|&unit| unit == u16::from(b'\\') || unit == u16::from(b'/'))
    {
        units.pop();
    }
    (!units.is_empty()).then(|| KnownFolder {
        id,
        name: id.name(),
        path: PathBuf::from(OsString::from_wide(&units)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::fsx::{Entry, InArchive, Listing};
    use glint_model::location::Place;

    fn entry(name: &str, dir: bool, size: u64, attrs: u32) -> Entry {
        Entry {
            name: name.into(),
            dir,
            size,
            modified: 1_700_000_000_000,
            attrs,
            ..Entry::default()
        }
    }

    fn folder(path: &str, entries: Vec<Entry>) -> Listing {
        in_place(path, entries, None)
    }

    fn in_place(path: &str, entries: Vec<Entry>, archive: Option<InArchive>) -> Listing {
        Listing::Folder {
            path: path.to_string(),
            entries,
            elapsed: 2.5,
            from_index: false,
            archive,
        }
    }

    #[test]
    fn a_searchs_options_reach_core_as_they_are() {
        for on in [true, false] {
            let core = core_options(FindOptions {
                hidden: on,
                respect_ignore: !on,
                exclude: vec!["old".into()],
                max_results: Some(7),
                away: on,
                matching: crate::explorer::find_types::Matching {
                    fuzzy: on,
                    rank: !on,
                    marks: on,
                },
            });
            assert_eq!((core.away, core.hidden, core.respect_ignore), (on, on, !on));
            assert_eq!((core.index.fuzzy, core.index.rank, core.index.marks), (on, !on, on));
            assert_eq!((core.exclude, core.max_results), (vec!["old".to_owned()], Some(7)));
        }
    }

    #[test]
    fn a_library_is_listed_as_one_folder() {
        merged::read_with(library_of_lines);
        let root = std::env::temp_dir().join(format!("gfiles-merged-{}", std::process::id()));
        let (one, two) = (root.join("one"), root.join("two"));
        std::fs::create_dir_all(one.join("z")).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        for file in [
            one.join("b.txt"),
            one.join("à.txt"),
            two.join("a.txt"),
            two.join("a10.txt"),
            two.join("a9.txt"),
        ] {
            std::fs::write(file, "").unwrap();
        }
        let library = root.join("Papers.library-ms");
        let gone = root.join("gone");
        let text = [&one, &gone, &two]
            .map(|folder| folder.display().to_string())
            .join("\n");
        std::fs::write(&library, text).unwrap();
        let listed = async_runtime::block_on(list_merged(library.clone())).unwrap();
        let names: Vec<&str> = listed.entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["z", "a.txt", "à.txt", "a9.txt", "a10.txt", "b.txt"]);
        assert_eq!(listed.entries[5].path, one.join("b.txt"), "each is where it is");
        assert_eq!(merged::target(&library), two);
        // With none of them there it says so.
        std::fs::write(&library, gone.display().to_string()).unwrap();
        assert!(async_runtime::block_on(list_merged(library)).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_known_folder_loses_its_closing_separators_and_keeps_every_unit() {
        use std::os::windows::ffi::OsStringExt as _;
        let mut units: Vec<u16> = r"C:\Users\a".encode_utf16().collect();
        // An unpaired surrogate, which text can't hold.
        units.push(0xD800);
        let folder = PathBuf::from(OsString::from_wide(&units));
        units.extend(r"\/".encode_utf16());
        let known = known_folder(KnownId::Home, Path::new(&OsString::from_wide(&units)));
        assert_eq!(known.map(|k| k.path), Some(folder));
        assert_eq!(
            known_folder(KnownId::Desktop, Path::new(r"C:\Users\a\Desktop\")).map(|k| k.path),
            Some(PathBuf::from(r"C:\Users\a\Desktop"))
        );
        assert_eq!(known_folder(KnownId::Music, Path::new(r"\\")), None);
    }

    /// Core's entries become rows as they are: paths joined to the folder, lowercase names, extensions and the
    /// directory bit made beside them, whatever the names hold.
    #[test]
    fn a_folders_entries_become_rows() {
        let entries = vec![
            entry("Sub Folder", true, 0, 0),
            entry("Report.PDF", false, 5_000, 0x20),
            entry(".gitignore", false, 12, 0x2),
            entry("تقرير \u{1F600}.TXT", false, 7, 0),
            entry("no extension", false, 1, 0),
        ];
        let shaped = shape(folder("C:\\Work", entries));
        assert_eq!(shaped.path, Location::parse("C:\\Work"));
        assert_eq!((shaped.elapsed, shaped.from_index), (2.5, false));
        assert!(shaped.archive.is_none());
        let names: Vec<_> = shaped
            .entries
            .iter()
            .map(|e| (e.path.to_str(), e.lower.as_str(), e.ext()))
            .collect();
        assert_eq!(
            names,
            [
                (Some("C:\\Work\\Sub Folder"), "sub folder", ""),
                (Some("C:\\Work\\Report.PDF"), "report.pdf", "pdf"),
                (Some("C:\\Work\\.gitignore"), ".gitignore", ""),
                (Some("C:\\Work\\تقرير \u{1F600}.TXT"), "تقرير \u{1F600}.txt", "txt"),
                (Some("C:\\Work\\no extension"), "no extension", ""),
            ]
        );
        // What the interface reads of them.
        assert!(shaped.entries[0].dir && shaped.entries[0].attrs & glint_model::entries::attr::DIRECTORY != 0);
        assert_eq!(
            (
                shaped.entries[1].size,
                shaped.entries[1].attrs,
                shaped.entries[1].modified
            ),
            (5_000, 0x20, 1_700_000_000_000)
        );
        assert_eq!(shaped.entries[2].attrs, 0x2);
    }

    #[test]
    fn a_big_folders_rows_are_made_on_several_threads_and_stay_in_order() {
        let count = ROWS_ON_THREADS + 500;
        let entries: Vec<Entry> = (0..count)
            .map(|i| entry(&format!("file{i:05}.txt"), false, i as u64, 0))
            .collect();
        let shaped = shape(Listing::Folder {
            path: "C:\\Big".to_string(),
            entries,
            elapsed: 0.0,
            from_index: true,
            archive: None,
        });
        assert_eq!(shaped.entries.len(), count);
        assert!(shaped.from_index);
        assert!(
            shaped
                .entries
                .iter()
                .enumerate()
                .all(|(i, row)| row.size == i as u64 && row.name == format!("file{i:05}.txt"))
        );
    }

    #[test]
    fn a_folder_in_an_archive_says_so() {
        let archive = InArchive {
            path: "C:\\a.zip".into(),
            outer: "C:\\a.zip".into(),
            format: "zip",
            entries: 7,
            cached: true,
            read_ms: 0.0,
        };
        let shaped = shape(in_place(
            "C:\\a.zip\\docs",
            vec![entry("inside.txt", false, 3, 0)],
            Some(archive),
        ));
        assert_eq!(shaped.entries[0].path.as_os_str(), "C:\\a.zip\\docs\\inside.txt");
        let archive = shaped.archive.expect("in an archive");
        assert_eq!(
            (
                archive.path,
                archive.outer,
                archive.format,
                archive.entries,
                archive.cached
            ),
            (Location::parse("C:\\a.zip"), PathBuf::from("C:\\a.zip"), "zip", 7, true)
        );
    }

    /// The Recycle Bin's items keep their own paths, and each says where it was deleted from.
    #[test]
    fn items_keep_their_own_paths_and_where_they_came_from() {
        let item = |name: &str, path: &str| Entry {
            path: Some(path.into()),
            ..entry(name, false, 1, 0)
        };
        let shaped = shape(Listing::Items {
            location: glint_core::recycle::PLACE.to_string(),
            entries: vec![
                item("budget.xlsx", "C:\\$Recycle.Bin\\S-1\\$RQ2.xlsx"),
                item("ملاحظات.txt", "D:\\$Recycle.Bin\\S-1\\$R7A.txt"),
            ],
            origins: vec!["C:\\Users\\me\\Désktop".into(), "D:\\Notes".into()],
            elapsed: 0.5,
        });
        assert_eq!(shaped.path, Location::Place(Place::RecycleBin));
        let rows: Vec<_> = shaped
            .entries
            .iter()
            .map(|e| {
                (
                    e.name.as_str(),
                    e.path.to_str(),
                    e.origin.as_deref().and_then(|origin| origin.to_str()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "budget.xlsx",
                    Some("C:\\$Recycle.Bin\\S-1\\$RQ2.xlsx"),
                    Some("C:\\Users\\me\\Désktop")
                ),
                ("ملاحظات.txt", Some("D:\\$Recycle.Bin\\S-1\\$R7A.txt"), Some("D:\\Notes")),
            ]
        );
        assert_eq!(shaped.entries[1].ext(), "txt");
    }

    #[test]
    fn a_search_sends_rows_with_their_own_paths() {
        use glint_core::find::FindEvent;
        let found = found_from(FindEvent::Found(vec![Entry {
            path: Some("C:\\z\\Note.MD".into()),
            ..entry("Note.MD", false, 9, 0)
        }]));
        let Found::Entries(rows) = found else { panic!("rows") };
        assert_eq!((rows[0].path.to_str(), rows[0].ext()), (Some("C:\\z\\Note.MD"), "md"));
        assert!(matches!(
            found_from(FindEvent::Started {
                engine: glint_core::find::Engine::Index
            }),
            Found::Started {
                engine: glint_core::find::Engine::Index
            }
        ));
    }
}
