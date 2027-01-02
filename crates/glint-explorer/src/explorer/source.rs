//! Where the explorer gets folders from: glint-core in the app, a fake in tests.
//!
//! The model never calls glint-core directly. It holds a [`Source`], so the model tests list a fake disk and
//! never touch the real one. Every method returns a future the model awaits in a GPUI task:
//! [`CoreSource`](super::CoreSource) runs them on core's runtime, so the UI thread never waits, and decodes big
//! listings off the UI thread too.

use super::actions_types::{Measured, PinState, QuarterTurn};
use super::archive_types::{ArchiveChange, ExtractTo, OpenHow, Packing, ProgressSink, Promise, StagePurpose, Staged};
use super::errors::{
    AccessError, ArchiveError, ClipboardError, CreateError, EjectError, FileOpError, FindError, InsideError,
    MountError, NewMenuError, OpenError, OpenWithError, QueueError, ResolveError, RevealError, ShellError, SizesError,
    VersionError,
};
use super::everything::Beside;
use super::find_types::{FindOptions, Found, SearchIndex};
use super::inside::InsideRequest;
use super::ops_types::{ClipboardFiles, ClipboardMode, FileOp, JobKind, NewItem, NewKind, Performed};
use super::types::{Drive, KnownFolder, Late, ListError, Listed};
use glint_core::access::Access;
use glint_core::archive::Forgotten;
use glint_core::held::{Going, Held};
use glint_core::host::async_runtime::JoinError;
use glint_core::links;
use glint_core::queue::Origin;
use glint_core::shell::Mover;
use glint_core::shift::{Shift, Shifted};
use glint_model::covers::Covers;
use glint_model::location::Location;
use glint_win::network::Mapping;
use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

/// A future the model awaits on the UI thread (so it needn't be `Send`).
pub type Fut<T> = Pin<Box<dyn Future<Output = T>>>;

/// A typed location, checked: a file resolves too, so its folder can be opened with it selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// A folder or a place, which opens as it is. An archive and the folders in it count.
    Folder(Location),
    /// A file, whose folder opens with it selected.
    File(PathBuf),
}

/// Things the model does that nobody waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The folder shown, for the file dialog jump: Ctrl+Alt+G or Ctrl+G in a file dialog (`report_folder`, dialogs.rs).
    ReportFolder(String),
    /// The folders shown now, for the next start to read ahead (`startup_hint`, startup.rs).
    StartupHint(Vec<String>),
    /// The first folder was painted: with `GLINT_BENCH_START` set, the time since start is written and Glint
    /// quits (`bench_first_folder`, startup.rs; a no-op otherwise).
    BenchFirstFolder,
}

/// The drives, phones and WSL distributions, as [`Source::drives`] reads them.
#[derive(Debug)]
pub struct DriveList {
    /// All of them. One that is slow to answer is there as it was known before, or without its name and size.
    pub drives: Vec<Drive>,
    /// What wasn't quick enough for the list.
    pub late: async_channel::Receiver<Late>,
}

/// Everything the explorer reads from or tells to the outside world.
pub trait Source {
    /// A folder (or archive, remote, Recycle Bin, Recent, Gallery) listed and decoded. Never called for This PC.
    fn list(&self, location: &Location) -> Fut<Result<Listed, ListError>>;
    /// The folder's own last-write time in ms: a prefetched listing is good while it's the same.
    fn stamp(&self, location: &Location) -> Fut<Option<f64>>;
    /// The drives, phones and WSL distributions. It fails only when core's task gave no answer.
    fn drives(&self) -> Fut<Result<DriveList, JoinError>>;
    /// Home, Desktop, Documents… with their paths (the ones this PC has).
    fn known_folders(&self) -> Fut<Vec<KnownFolder>>;
    /// Checks a typed location, given with the spaces typed around it: a name on the disk may end in one.
    fn resolve(&self, text: &str) -> Fut<Result<Resolved, ResolveError>>;
    /// Starts the program that a typed line begins with, in `folder`: whether there is one of that name
    /// (`glint_core::shell::start_typed`).
    fn start_typed(&self, line: &str, folder: &Path) -> Fut<Result<bool, String>>;
    /// Opens a file as a double-click in File Explorer does; a shortcut to a folder comes back as that folder.
    fn open_item(&self, path: &Path) -> Fut<Result<Option<PathBuf>, OpenError>>;
    /// Get access to a folder Windows keeps closed. `Err(AccessError::Cancelled)` when the approval was declined.
    fn grant_access(&self, folder: &Path) -> Fut<Result<Access, AccessError>>;
    /// Watches exactly these folders; each change raises core's "dir-changed". Returns whether it took (false when
    /// there is no window yet to watch for: the model asks again at its next change).
    fn watch(&self, folders: Vec<PathBuf>) -> bool;
    /// Fire and forget.
    fn effect(&self, effect: Effect);

    /// A copy, move, rename, delete or restore through Windows' own file engine: its progress and conflict dialogs
    /// belong to the main window. `mover` says who moves what only needs a rename. Says what became of each item.
    fn file_op(&self, op: FileOp, mover: Mover) -> Fut<Result<Performed, FileOpError>>;
    /// What programs of this PC keep `paths` from going (`held::in_the_way`).
    fn in_the_way(&self, paths: Vec<PathBuf>, going: Going) -> Fut<Option<Held>>;
    /// Whether Glint's copy queue does this copy or move in place of Windows' engine, as it is too big to be done in a
    /// moment (`is_for_queue`).
    fn queue_wants(&self, kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<bool>;
    /// Adds a copy or move to Glint's copy queue (`queue_add`): the job's id. The queue tells how it goes with
    /// core's "copy-queue" event.
    fn queue_add(
        &self,
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        origin: Origin,
    ) -> Fut<Result<u64, QueueError>>;
    /// Puts files on the clipboard, copied or cut, the way File Explorer does.
    fn clipboard_set_files(&self, paths: Vec<PathBuf>, mode: ClipboardMode) -> Fut<Result<(), ClipboardError>>;
    /// The files copied or cut, here or in File Explorer, if the clipboard holds any.
    fn clipboard_get_files(&self) -> Fut<Result<Option<ClipboardFiles>, ClipboardError>>;
    /// Empties the clipboard.
    fn clipboard_clear(&self) -> Fut<Result<(), ClipboardError>>;
    /// Paste with no files on the clipboard: its picture or text as a new file in `folder`; the file made.
    fn clipboard_paste_file(&self, folder: &Path) -> Fut<Result<Option<PathBuf>, ClipboardError>>;
    /// Paste as link: links to `sources` made in `dest` (junctions, hardlinks, shortcuts), what was made and what
    /// couldn't be (`glint_core::links::paste_as_links`). It fails only when core's task gave no answer.
    fn paste_as_links(&self, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<Result<links::Report, JoinError>>;
    /// The names that the items at `paths` in the Recycle Bin had before (`glint_core::recycle::names_before`).
    fn names_before(&self, paths: Vec<PathBuf>) -> Fut<Result<Vec<OsString>, FileOpError>>;
    /// Empties the Recycle Bin, every drive's, without asking: whether it's empty now (false when it was cancelled).
    fn recycle_empty(&self) -> Fut<Result<bool, FileOpError>>;
    /// A folder or empty file in `parent`, numbered like Explorer when the name is taken: its path.
    fn create_entry(&self, parent: &Path, name: &str, item: NewItem) -> Fut<Result<PathBuf, CreateError>>;
    /// The kinds of file File Explorer's New menu has on this PC (`new_kinds`).
    fn new_kinds(&self) -> Fut<Result<Vec<NewKind>, NewMenuError>>;
    /// Makes a file of the kind with extension `ext` in `folder`: its path, or `None` when its app hasn't made
    /// it within a few seconds.
    fn new_file(&self, folder: &Path, ext: &str) -> Fut<Result<Option<PathBuf>, NewMenuError>>;
    /// Ejects a drive: a USB drive made safe to remove, a mounted disc image, a disc.
    fn eject(&self, path: &str) -> Fut<Result<(), EjectError>>;
    /// Gives a share a drive letter: whether it has it, which it doesn't when the person closed Windows' question for the
    /// account.
    fn map_drive(&self, mapping: Mapping) -> Fut<Result<bool, EjectError>>;
    /// Takes the letter off the network drive with this root (`glint_core::shell::unmap_drive`).
    fn unmap_drive(&self, path: &str) -> Fut<Result<(), EjectError>>;

    /// Extracts files and folders from archives (or downloads them from a remote connection) into a new staging folder,
    /// keeping their folders. Each tab works in its own `lane`; `progress` hears how far it has come, from any thread.
    /// Files that can't be had are in [`Staged::skipped`]; it is an `Err` when nothing could be, and
    /// `Err(ArchiveError::Cancelled)` when [`Source::cancel_stage`] stopped it.
    fn stage(
        &self,
        paths: Vec<String>,
        purpose: StagePurpose,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// Whether another program has files on the clipboard that have no path, and that it makes once they are asked for:
    /// attachments copied in Outlook, what was copied in a Remote Desktop window.
    fn clipboard_promises(&self) -> bool;
    /// Writes the files that another program offers without a path into a new staging folder, as
    /// [`stage`](Source::stage) does with those of an archive.
    fn stage_promised(&self, promise: Promise, lane: &str, progress: ProgressSink)
    -> Fut<Result<Staged, ArchiveError>>;
    /// Lets go of the files that were dropped without a path, as they can't go where they were dropped.
    fn forget_dropped(&self);
    /// Compress to: files and folders on disk into a new archive next to them. The archive is `paths[0]` of the answer,
    /// numbered like Explorer's if its name is taken.
    fn compress(
        &self,
        request: CompressRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// Pack archive: files and folders on disk added at the top of the zip or 7z `archive`, a name already there
    /// numbered. The archive is `paths[0]` of the answer, and an add that fails or is stopped leaves it as it was.
    fn add_to_archive(
        &self,
        paths: Vec<PathBuf>,
        archive: &Path,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// Changes what is in the zip, 7z or tar `archive`: a failure or a stop leaves it as it was. The full paths of what was
    /// put in, renamed or made are the `paths` of the answer.
    fn change_archive(
        &self,
        archive: &Path,
        change: ArchiveChange,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// The files that `paths` would meet by their names in the folder `folder` of `archive`, by their paths in it.
    fn taken_in_archive(
        &self,
        archive: &Path,
        folder: String,
        paths: Vec<PathBuf>,
    ) -> Fut<Result<Vec<String>, ArchiveError>>;
    /// Extract here: the archive on disk into a new folder next to it, named after it; a single compressed file
    /// (.gz...) comes out as the file itself. The folder (or file) is [`Staged::folder`].
    fn extract_here(&self, path: &Path, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>>;
    /// Moves items by their names alone, with the folders made and removed for it (`glint_core::shift`).
    fn shift(&self, shift: Shift) -> Fut<Result<Shifted, JoinError>>;
    /// The archive on disk extracted where `to` says. What was made is [`Staged::paths`], in [`Staged::folder`].
    fn extract_to(
        &self,
        path: &Path,
        to: ExtractTo,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// Every file of the archive on disk, when all can go to the Recycle Bin without a question (`archive::for_the_bin`).
    fn archive_for_the_bin(&self, path: &Path) -> Fut<Option<Vec<PathBuf>>>;
    /// What in the archive on disk wants a password that isn't known yet, for `archive_unlock`.
    fn wants_password(&self, path: &Path) -> Fut<Option<String>>;
    /// Stops the lane's running staging, compression or extraction. Not waited for.
    fn cancel_stage(&self, lane: &str);
    /// Whether the file at `path` is a copy that [`stage`](Source::stage) made, which goes when it is no longer needed.
    fn is_staged(&self, path: &Path) -> bool;
    /// Deletes a staging folder once its contents are copied.
    fn unstage(&self, folder: &Path) -> Fut<Result<(), ArchiveError>>;
    /// Forgets the passwords of archives that nothing has used for `unused`, with all that was read with them. Somebody is
    /// looking at the places `shown`, which uses the passwords of the archives they are in.
    fn forget_passwords(&self, shown: &[String], unused: Duration) -> Forgotten;
    /// How long nobody has touched the PC's keyboard or mouse.
    fn idle(&self) -> Duration;
    /// One file in an archive extracted to a read-only temporary copy, made once and reused: its
    /// path.
    fn extract_file(&self, path: &str) -> Fut<Result<PathBuf, ArchiveError>>;
    /// Mounts a disc or disk image as a drive: the drive (`F:\`) if one showed up.
    fn mount_image(&self, path: &Path) -> Fut<Result<Option<String>, MountError>>;
    /// Whether opening this image mounts it: Windows' own Mount is its default app.
    fn mounts_by_default(&self, path: &Path) -> Fut<bool>;
    /// A file in a shadow copy copied to a temporary folder, read-only, for its app to open.
    fn version_copy(&self, path: &Path) -> Fut<Result<PathBuf, VersionError>>;
    /// Opens a file on disk the way `how` says.
    fn open_with(&self, path: &Path, how: &OpenHow) -> Fut<Result<(), OpenWithError>>;
    /// Whether every one of these is still on disk (a drag's extracted copies may be gone by the next drag).
    fn all_exist(&self, paths: Vec<PathBuf>) -> Fut<bool>;
    /// Which of these are gone from the disk (search results brought back from the history). Only an answer of "not
    /// there" counts: a path Windows won't say anything about (closed to this account, a share that's offline) is
    /// not gone.
    fn missing(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>>;

    /// Starts a name search of `roots` for `query` in `lane`: the stream of what it says, ending with the search. Each
    /// tab searches in its own lane (its id), so a newer search in a tab ends that tab's older one and no other. An
    /// `Err` is a query core refuses (a bad filter, nothing to look for).
    fn find(
        &self,
        lane: &str,
        roots: Vec<String>,
        query: String,
        options: FindOptions,
    ) -> Fut<Result<async_channel::Receiver<Found>, FindError>>;
    /// Ends the lane's search, if one runs. A search started after this call isn't touched by it.
    fn cancel_find(&self, lane: &str);
    /// How instant search stands (`IndexInfo`), or `None` when that can't be said.
    fn search_index(&self) -> Fut<Option<SearchIndex>>;
    /// Starts a search inside files; what it finds arrives as core's `search-event`s
    /// ([`Explorer::inside_heard`](super::Explorer::inside_heard)). A search replaced by a newer one, or stopped
    /// while it starts, resolves to `Err(InsideError::Cancelled)`.
    fn inside_start(&self, request: InsideRequest) -> Fut<Result<(), InsideError>>;
    /// Stops the search inside files that runs. Never waits on the UI thread. A search started after this call isn't
    /// touched by it.
    fn inside_cancel(&self);
    /// These files as rows: each with its size and date as they are on disk now (a search inside files names
    /// only their paths). One that can't be read still gets its row.
    fn entries_of(&self, paths: Vec<PathBuf>) -> Fut<Vec<glint_model::entries::FileEntry>>;
    /// The files that stand for `folder` on its picture, from the first of its items; none when it can't be read.
    /// Looked up when nothing else wants the disk. One no longer waited for (its future dropped) isn't looked up.
    fn covers(&self, folder: &Path) -> Fut<Covers>;

    /// Shows items in File Explorer with them selected, one window for each folder they are in.
    fn reveal(&self, paths: Vec<PathBuf>) -> Fut<Result<(), RevealError>>;
    /// Takes items out of Recent; the files stay where they are.
    fn forget_recent(&self, paths: Vec<String>) -> Fut<Result<(), ShellError>>;
    /// Says whether searches by name and folder sizes ask an installed Everything first, as Settings has it.
    fn want_everything(&self, on: bool);
    /// What Everything answers for. `None` while it doesn't.
    fn everything(&self) -> Fut<Option<Beside>>;
    /// Sets the desktop background.
    fn set_wallpaper(&self, path: &Path) -> Fut<Result<(), ShellError>>;
    /// Turns a picture a quarter, as `turn` says, in place.
    fn rotate_image(&self, path: &Path, turn: QuarterTurn) -> Fut<Result<(), ShellError>>;
    /// Keeps cloud files on this device, frees up their space or leaves them to Windows.
    fn set_cloud_pin(&self, paths: Vec<PathBuf>, state: PinState) -> Fut<Result<(), ShellError>>;
    /// The sizes of a folder's subfolders: from the index when it has the folder, else with pdu (an archive's folders
    /// are in its list). With `index_only` it is an `Err` instead of running pdu when the index can't answer. Each tab
    /// measures in its own `lane`; `Err(SizesError::Cancelled)` when [`Source::cancel_folder_sizes`] stopped it.
    fn folder_sizes(&self, path: &str, lane: &str, index_only: bool) -> Fut<Result<Measured, SizesError>>;
    /// Stops the lane's measuring. Not waited for.
    fn cancel_folder_sizes(&self, lane: &str);
}

/// What Compress to is asked.
#[derive(Clone, Debug)]
pub struct CompressRequest {
    /// The files and folders on disk to pack.
    pub paths: Vec<String>,
    /// The folder the archive goes in.
    pub folder: String,
    /// The archive's name with its extension; numbered by core if it's taken.
    pub name: String,
    /// How it is packed: the format, how hard, the password and the size of its parts.
    pub packing: Packing,
}
