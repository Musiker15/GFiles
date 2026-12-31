//! What a tab runs in its lane, with progress and Cancel: a selection staged out of archives for Windows' file engine
//! to copy from, Compress, Pack archive, and Extract here.

use super::change::{self, Change};
use super::copies::check_ratio;
use super::extract::Extraction;
use super::open::spot;
use super::read::ItemIndex;
use super::tree::{ROOT, Tree};
use super::unpack::{Job, extract_jobs, work_of};
use super::{
    Error, Failure, Format, Opened, StageProgress, add, compress, extract, guarded, is_inside, is_read_only, parts,
    state,
};
use crate::host::async_runtime::spawn_blocking;
use crate::host::ipc::Channel;
use crate::{device, fsx};
use glint_model::archives::{LEAST_PART, Packing, unpacked_name};
use glint_model::paths::{into_text, is_device_path};
use glint_win::memory::Wiping;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A file that couldn't be had (password-protected, damaged…), with the reason.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// The path as the window writes it.
    pub path: String,
    /// Why it couldn't be extracted, as a sentence.
    pub reason: String,
}

/// What files are staged out of archives for, which decides how long their folder stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePurpose {
    /// A copy made in Glint, whose folder is deleted once the copy is done.
    Copy,
    /// Files for the clipboard or a drag, whose folder Glint deletes once they are off the clipboard.
    Out,
    /// Files that a program opens, chosen in its file dialog: read-only copies, whose folder stays as the one of
    /// [`Self::Out`] does.
    Program,
}

/// What a staging, a compression, an addition to an archive or an extraction made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Staged {
    /// The folder they're in, to delete once they're copied. After Extract here, the folder made (or the one file,
    /// for a single compressed file). After Pack archive, the archive's folder.
    pub folder: String,
    /// The copy of each item asked for (in that order) that could be made, folders with what they hold. After
    /// Compress or Pack archive, the archive is `paths[0]`.
    pub paths: Vec<String>,
    /// Files that couldn't be extracted, and why.
    pub skipped: Vec<Skipped>,
    /// The bytes the extracted files take once unpacked.
    pub bytes: u64,
}

/// Extracts files and folders from archives into a new staging folder, keeping their folders, for Windows' file engine
/// to copy from, for the other pane or for other apps as `purpose` says. Files on a phone are copied there: only Windows
/// reports that, and can be told to stop it. Reports progress, and stops when the tab `lane` cancels. Files that can't be
/// extracted (encrypted, damaged…) are left out and reported, and it fails when nothing could be.
///
/// # Errors
///
/// When a path is neither in an archive nor on a phone, the files don't fit on the drive, nothing could be extracted, or
/// the tab cancels.
pub async fn archive_stage(
    paths: Vec<String>,
    purpose: StagePurpose,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| Ok(stage(&paths, purpose, cancel, &on_progress)?)).await
}

/// Runs `work` with a Cancel of its own for the tab `lane` (`cancel_archive_stage`); a newer run in
/// the tab cancels it.
///
/// # Errors
///
/// Any error from `work`, or when its task fails.
pub(super) async fn in_lane<T: Send + 'static>(
    lane: String,
    work: impl FnOnce(&AtomicBool) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let cancel = Arc::new(AtomicBool::new(false));
    let previous = state().stages.insert(lane.clone(), cancel.clone());
    if let Some(previous) = previous {
        previous.store(true, Ordering::SeqCst);
    }
    let ours = cancel.clone();
    let result = spawn_blocking(move || {
        let _awake = crate::queue::keep_awake();
        work(&cancel)
    })
    .await;
    // Unless a newer run in the tab took its place (its Cancel must keep working).
    let mut guard = state();
    if guard
        .stages
        .get(&lane)
        .is_some_and(|current| Arc::ptr_eq(current, &ours))
    {
        guard.stages.remove(&lane);
    }
    result?
}

/// Compresses `paths` (files and folders on disk) into a new archive in `folder` named `name`, packed as `packing` says
/// and numbered like Explorer's if it's taken ("photos (2).zip"), with progress. Cancel (the tab `lane`) or a failure
/// leaves nothing behind, and files that can't be read are left out and reported. The archive is `paths[0]` of what
/// comes back, or its parts are `paths`.
///
/// # Errors
///
/// When `folder` or a path is inside an archive, a tar is given a password or is to be split, the new archive can't be
/// made, nothing could be read, or the tab cancels.
pub async fn archive_compress(
    paths: Vec<String>,
    folder: String,
    name: String,
    lane: String,
    packing: Packing,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    // The password in `packing` is let go of before this is, and wiped then.
    let wiping = Wiping::start();
    let mut packing = packing;
    if is_read_only(&folder) || paths.iter().any(|p| is_inside(p)) {
        return Err(fsx::Error::ReadOnlyArchive.into());
    }
    if packing.password.is_some() && !packing.format.can_have_password() {
        return Err(Error::TarPassword);
    }
    packing.part = packing
        .part
        .filter(|_| packing.format.can_be_split())
        .map(|part| part.max(LEAST_PART));
    in_lane(lane, move |cancel| {
        let (_wiping, packing) = (wiping, packing);
        let zip = if packing.part.is_some() {
            parts::free_base(Path::new(&folder), &name)?
        } else {
            fsx::create_numbered(&folder, &name, fsx::NewItem::File)?.into()
        };
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        match compress::compress_as(&paths, &zip, &packing, cancel, &|done, total| {
            let _ = on_progress.send(StageProgress { done, total });
        }) {
            Ok(packed) => Ok(Staged {
                folder,
                // The window takes paths as text.
                paths: packed.files.into_iter().map(into_text).collect(),
                skipped: packed.skipped,
                bytes: packed.bytes,
            }),
            Err(e) => {
                // The parts of a split one are gone already, and what has its name by now is somebody else's.
                if packing.part.is_none() {
                    fsx::tidy(std::fs::remove_file(&zip));
                }
                Err(e.into())
            }
        }
    })
    .await
}

/// Adds `paths` (files and folders on disk) at the top of the zip or 7z `archive` for Pack archive, numbering a name
/// already there ("report (2).pdf") and reporting progress. The new archive is written next to it and takes its place
/// only once it reads back as written, so Cancel (the tab `lane`) or a failure leaves the archive as it was. Files
/// that can't be read are left out and reported. The archive is `paths[0]` of what comes back.
///
/// # Errors
///
/// When the archive can't be added to (see [`AddError`](super::AddError)) or read, a path is inside another archive,
/// nothing could be read, the new archive can't be written or take the old one's place, or the tab cancels.
pub async fn archive_add(
    paths: Vec<PathBuf>,
    archive: PathBuf,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| {
        let (bytes, skipped) = add::add_to(&paths, &archive, cancel, &|done, total| {
            let _ = on_progress.send(StageProgress { done, total });
        })?;
        // The window takes paths as text.
        Ok(Staged {
            folder: into_text(archive.parent().unwrap_or(&archive)),
            paths: vec![into_text(&archive)],
            skipped,
            bytes,
        })
    })
    .await
}

/// Makes `change` to the zip, 7z or tar `archive` (compressed or not), reporting progress. The new archive is written
/// next to it and takes its place only once it reads back as planned, so Cancel (the tab `lane`) or a failure leaves the
/// archive as it was. What comes back has the archive as its `folder`, and as its `paths` where what was put in, renamed
/// or made is in it.
///
/// # Errors
///
/// When the archive can't be changed (see [`AddError`](super::AddError)) or read, it wants a password that wasn't given,
/// nothing of what is to go in could be read, the new archive can't be written or take the old one's place, or the tab
/// cancels.
pub async fn archive_change(
    archive: PathBuf,
    change: Change,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| {
        let changed = change::change(&archive, &change, cancel, &|done, total| {
            let _ = on_progress.send(StageProgress { done, total });
        })?;
        let folder = into_text(&archive);
        Ok(Staged {
            paths: changed.made.iter().map(|made| format!("{folder}\\{made}")).collect(),
            folder,
            skipped: changed.skipped,
            bytes: changed.bytes,
        })
    })
    .await
}

/// The files that `paths` would meet by their names in `folder` of `archive`, by their paths in it, for the person to
/// be asked what becomes of them before [`archive_change`].
///
/// # Errors
///
/// When the archive can't be changed or read, or the blocking task fails.
pub async fn archive_taken(archive: PathBuf, folder: String, paths: Vec<PathBuf>) -> Result<Vec<String>, Error> {
    spawn_blocking(move || change::taken_names(&archive, &folder, &paths)).await?
}

/// Extract here: a whole archive on disk into a new folder next to it named after it, as Explorer's
/// Extract All does ("photos" for photos.zip or photos.tar.gz, numbered if taken), with the same
/// limits and checks as every extraction, and progress. A single compressed file is written next to
/// it instead ("notes.txt" for notes.txt.gz), as gzip -d would. Cancel (the tab `lane`) or a failure
/// leaves nothing behind; files that can't be extracted are left out and reported. The folder (or the
/// one file) is `folder` of what comes back.
///
/// # Errors
///
/// When `path` isn't an archive Glint reads or is empty, the new folder can't be made, nothing could be extracted, or
/// the tab cancels.
pub async fn archive_extract_here(
    path: String,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| extract_beside(&path, cancel, &on_progress)).await
}

/// Extract here's work: the archive at `path` (on disk) into a new folder next to it, or a single
/// compressed file as the file itself; `folder` of what comes back is what was made.
///
/// # Errors
///
/// When `path` isn't an archive Glint reads or is empty, the new folder can't be made, nothing could be extracted, or
/// `cancel` is set.
pub(crate) fn extract_beside(
    path: &str,
    cancel: &AtomicBool,
    on_progress: &Channel<StageProgress>,
) -> Result<Staged, Error> {
    // Made from text, so each part is text too.
    let archive = Path::new(path);
    let (Some(parent), Some(folder_name)) = (
        archive.parent().and_then(Path::to_str),
        archive.file_name().and_then(OsStr::to_str).map(unpacked_name),
    ) else {
        return Err(Failure::NotFound.into());
    };
    let spot = spot(path).ok_or(Failure::NotFound)??;
    let tree = &spot.archive.tree;
    let tops: Vec<(String, &str)> = tree
        .node(spot.node)
        .children
        .iter()
        .map(|&c| (format!("{path}\\{}", tree.node(c).name), &*tree.node(c).name))
        .collect();
    if let (Format::Single(_), [(top, name)]) = (spot.archive.format, tops.as_slice()) {
        let file = fsx::create_numbered(parent, name, fsx::NewItem::File)?;
        let named = Path::new(&file)
            .file_name()
            .and_then(OsStr::to_str)
            .map(str::to_owned)
            .unwrap_or_default();
        return match guarded(|| {
            stage_into(
                Path::new(parent),
                std::slice::from_ref(top),
                Some(&named),
                cancel,
                on_progress,
            )
        }) {
            // Its one file came out, or `stage_into` failed with why it didn't.
            Ok(staged) if !staged.paths.is_empty() => Ok(Staged { folder: file, ..staged }),
            other => {
                fsx::tidy(std::fs::remove_file(&file));
                Err(other.map_or_else(Error::from, |_| Failure::NotFound.into()))
            }
        };
    }
    let tops: Vec<String> = tops.into_iter().map(|(top, _)| top).collect();
    let folder = fsx::create_numbered(parent, folder_name, fsx::NewItem::Folder)?;
    match guarded(|| stage_into(Path::new(&folder), &tops, None, cancel, on_progress)) {
        Ok(staged) if !staged.paths.is_empty() => Ok(with_left_out(Staged { folder, ..staged }, &spot.archive, path)),
        // Nothing in it: a file that failed made `stage_into` fail with why.
        other => {
            fsx::tidy(std::fs::remove_dir_all(&folder));
            Err(other.map_or_else(Error::from, |_| Error::Empty))
        }
    }
}

/// Where an extraction puts what is in an archive. Nothing that is there already is replaced: what comes is numbered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtractTo {
    /// Right into this folder, which is made when it isn't there.
    Into(PathBuf),
    /// One item at the archive's top goes right into this folder, several into a new one in it, named after the archive.
    Smart(PathBuf),
    /// Into a new folder in this one, named after the archive, whatever is in it.
    Own(PathBuf),
}

/// The whole archive on disk extracted where `to` says, with the limits, checks and progress of every extraction.
/// `paths` of what comes back is what was made, and `folder` where that is. Cancel (the tab `lane`) or a failure leaves
/// nothing behind.
///
/// # Errors
///
/// Those of [`archive_extract_here`], and when the folder is in a read-only archive.
pub async fn archive_extract_to(
    path: String,
    to: ExtractTo,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| extract_to(&path, &to, cancel, &on_progress)).await
}

/// The work of [`archive_extract_to`].
///
/// # Errors
///
/// The same as its.
fn extract_to(
    path: &str,
    to: &ExtractTo,
    cancel: &AtomicBool,
    on_progress: &Channel<StageProgress>,
) -> Result<Staged, Error> {
    let name = Path::new(path)
        .file_name()
        .and_then(OsStr::to_str)
        .map(unpacked_name)
        .ok_or(Failure::NotFound)?;
    let spot = spot(path).ok_or(Failure::NotFound)??;
    let tree = &spot.archive.tree;
    let children = &tree.node(spot.node).children;
    let tops: Vec<String> = children
        .iter()
        .map(|&child| format!("{path}\\{}", tree.node(child).name))
        .collect();
    let (ExtractTo::Into(folder) | ExtractTo::Smart(folder) | ExtractTo::Own(folder)) = to;
    let made = make_folders(folder)?;
    let done = guarded(|| {
        let own = match to {
            ExtractTo::Into(_) => false,
            ExtractTo::Smart(_) => tops.len() > 1,
            ExtractTo::Own(_) => true,
        };
        Ok(if own {
            in_one_folder(folder, name, &tops, cancel, on_progress)
        } else {
            beside_the_rest(folder, name, &tops, cancel, on_progress)
        })
    })
    .map_err(Error::from)
    .flatten();
    if done.is_err() {
        for empty in &made {
            fsx::tidy(std::fs::remove_dir(empty));
        }
    }
    done.map(|staged| with_left_out(staged, &spot.archive, path))
}

/// `staged`, all of the archive at `path`, with what never was among the items that were extracted: whoever takes the
/// archive for unpacked has to know of it.
fn with_left_out(mut staged: Staged, archive: &Opened, path: &str) -> Staged {
    let left_out = archive.left_out.iter().map(|(inside, why)| Skipped {
        path: if inside.is_empty() {
            path.to_owned()
        } else {
            format!("{path}\\{}", inside.replace('/', "\\"))
        },
        reason: why.to_string(),
    });
    staged.skipped.extend(left_out);
    staged
}

/// Makes `folder` and those above it, and says which weren't there, the innermost first.
///
/// # Errors
///
/// When Windows can't make one.
fn make_folders(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let missing: Vec<PathBuf> = folder
        .ancestors()
        .take_while(|above| !above.exists())
        .map(Path::to_path_buf)
        .collect();
    match std::fs::create_dir_all(folder) {
        Ok(()) => Ok(missing),
        Err(error) => {
            for made in missing.iter().filter(|made| made.exists()) {
                fsx::tidy(std::fs::remove_dir(made));
            }
            Err(fsx::Error::from(error).into())
        }
    }
}

/// Extracts `tops` into a new folder in `folder` called `name`.
///
/// # Errors
///
/// When it can't be made, nothing comes out, or `cancel` is set. The new folder is gone again then.
fn in_one_folder(
    folder: &Path,
    name: &str,
    tops: &[String],
    cancel: &AtomicBool,
    on_progress: &Channel<StageProgress>,
) -> Result<Staged, Error> {
    let new = fsx::create_numbered(&into_text(folder), name, fsx::NewItem::Folder)?;
    match stage_into(Path::new(&new), tops, None, cancel, on_progress) {
        Ok(staged) if !staged.paths.is_empty() => Ok(Staged {
            folder: into_text(folder),
            paths: vec![new],
            ..staged
        }),
        other => {
            fsx::tidy(std::fs::remove_dir_all(&new));
            Err(other.map_or_else(Error::from, |_| Error::Empty))
        }
    }
}

/// Extracts `tops` right into `folder`, by way of a folder in it: what is called the same there is seen only once
/// everything came out, and a failure leaves nothing.
///
/// # Errors
///
/// As [`in_one_folder`]'s, and when what came out can't be moved into `folder`.
fn beside_the_rest(
    folder: &Path,
    name: &str,
    tops: &[String],
    cancel: &AtomicBool,
    on_progress: &Channel<StageProgress>,
) -> Result<Staged, Error> {
    let on_the_way = fsx::create_numbered(&into_text(folder), &format!("~{name}"), fsx::NewItem::Folder)?;
    let result = match stage_into(Path::new(&on_the_way), tops, None, cancel, on_progress) {
        Ok(staged) if staged.paths.is_empty() => Err(Error::Empty),
        Ok(staged) => move_into(folder, &staged.paths).map(|paths| Staged {
            folder: into_text(folder),
            paths,
            ..staged
        }),
        Err(failure) => Err(failure.into()),
    };
    fsx::tidy(std::fs::remove_dir_all(&on_the_way));
    result
}

/// Moves `items` into `folder` on their drive, each numbered when its name is taken: where they are then.
///
/// # Errors
///
/// When one can't be moved. Those before it are gone again.
fn move_into(folder: &Path, items: &[String]) -> Result<Vec<String>, Error> {
    let mut moved: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        match move_numbered(folder, Path::new(item)) {
            Ok(path) => moved.push(into_text(path)),
            Err(error) => {
                for path in &moved {
                    extract::remove_tree(Path::new(path));
                }
                return Err(error);
            }
        }
    }
    Ok(moved)
}

/// Moves `item` into `folder` under the first form of its name that is free there.
///
/// # Errors
///
/// When none is, or Windows can't move it.
fn move_numbered(folder: &Path, item: &Path) -> Result<PathBuf, Error> {
    let name = item.file_name().unwrap_or_default();
    let kind = if item.is_dir() {
        fsx::NewItem::Folder
    } else {
        fsx::NewItem::File
    };
    for n in 1..10_000 {
        let to = folder.join(fsx::numbered(name, kind, n));
        match glint_win::files::move_no_replace(item, &to) {
            Ok(()) => return Ok(to),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(fsx::Error::from(error).into()),
        }
    }
    Err(fsx::Error::NoFreeName.into())
}

/// Extracts `paths` into a new folder for the copy engine to take from, one of this run's for a copy made in Glint or
/// one that outlasts the run for other apps. The folder is removed again unless something was extracted.
///
/// # Errors
///
/// When a path is neither in an archive nor on a phone, the files don't fit on the drive, nothing could be extracted, or
/// `cancel` is set.
pub(super) fn stage(
    paths: &[String],
    purpose: StagePurpose,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    if paths.iter().any(|path| fsx::in_locked_folder(Path::new(path))) {
        return Err(Failure::Protected);
    }
    let folder = match purpose {
        StagePurpose::Copy => extract::new_folder(Extraction::Copy)?,
        StagePurpose::Out | StagePurpose::Program => {
            // Older copies handed over (an hour or more ago) that aren't on the clipboard go now.
            extract::sweep_out(Duration::from_secs(3600));
            extract::new_out_folder()?
        }
    };
    let result = guarded(|| {
        let staged = if paths.iter().any(|path| is_device_path(path)) {
            device::stage(paths, &folder)?
        } else {
            stage_into(&folder, paths, None, cancel, progress)?
        };
        if purpose == StagePurpose::Program {
            for copy in &staged.paths {
                extract::make_read_only(Path::new(copy))?;
            }
        }
        Ok(staged)
    });
    if !matches!(&result, Ok(staged) if !staged.paths.is_empty()) {
        extract::remove_tree(&folder);
    }
    match result {
        // Nothing asked for is there: a file that failed made `stage_into` fail with why.
        Ok(staged) if staged.paths.is_empty() => Err(Failure::NotFound),
        other => other,
    }
}

/// The files to extract for `paths`, each with where it goes below `folder`, and the paths that
/// land in `folder` (one per path asked for).
///
/// # Errors
///
/// When a path isn't in an archive, or a folder can't be made.
fn plan_jobs(folder: &Path, paths: &[String], named: Option<&str>) -> Result<(Vec<Job>, Vec<String>), Failure> {
    let mut jobs = Vec::new();
    let mut staged = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (k, path) in paths.iter().enumerate() {
        let spot = spot(path).ok_or(Failure::NotFound)??;
        let top = named.map_or_else(|| spot.node().name.to_string(), str::to_string);
        // Two of the same name (search results from different folders) each get a folder of their own.
        let dest_top = if used.insert(top.to_lowercase()) {
            extract::inside(folder, &[&top])?
        } else {
            extract::inside(folder, &[&k.to_string(), &top])?
        };
        if spot.node().dir {
            for f in spot.archive.tree.folders_under(spot.node) {
                std::fs::create_dir_all(dest_top.join(relative(&spot.archive.tree, spot.node, f)))?;
            }
        }
        for file in spot.archive.tree.files_under(spot.node) {
            let rel = relative(&spot.archive.tree, spot.node, file);
            let parts: Vec<&str> = rel.split('\\').filter(|p| !p.is_empty()).collect();
            let dest = if parts.is_empty() {
                dest_top.clone()
            } else {
                extract::inside(&dest_top, &parts)?
            };
            let shown = if rel.is_empty() {
                path.clone()
            } else {
                format!("{}\\{rel}", path.trim_end_matches('\\'))
            };
            jobs.push(Job {
                archive: spot.archive.clone(),
                node: file,
                dest,
                path: shown,
            });
        }
        // The window takes the copies as text.
        staged.push(into_text(dest_top));
    }
    Ok((jobs, staged))
}

/// Takes out the jobs that can't be extracted at all, and reports them in `missed` without trying.
fn drop_unextractable(jobs: &mut Vec<Job>, missed: &mut Vec<(String, Failure)>) {
    jobs.retain(|job| {
        let n = job.archive.tree.node(job.node);
        let item = n.item as ItemIndex;
        let problem = job
            .archive
            .source
            .problem(item)
            .map_or_else(|| check_ratio(&job.archive.source, item, n.size), Err);
        match problem {
            Err(e) => {
                missed.push((job.path.clone(), e));
                false
            }
            Ok(()) => true,
        }
    });
}

/// Tells `progress` how far a staging of `total` bytes is, a few times a second, or nothing when the total isn't known. What
/// it gives back takes each piece as it is written, and says whether to go on: not once `cancel` is set.
pub(super) fn counted<'a>(
    total: u64,
    cancel: &'a AtomicBool,
    progress: &'a Channel<StageProgress>,
) -> impl Fn(u64) -> bool + 'a {
    let done = std::cell::Cell::new(0u64);
    let last = std::cell::Cell::new(Instant::now());
    let tell = move |done| {
        if total > 0 {
            let _ = progress.send(StageProgress { done, total });
        }
    };
    tell(0);
    move |n| {
        done.set(done.get() + n);
        if last.get().elapsed() >= Duration::from_millis(100) {
            last.set(Instant::now());
            tell(done.get());
        }
        !cancel.load(Ordering::Relaxed)
    }
}

/// Extracts `paths` into `folder`, each by its own name, or by `named` (one path only: Extract here's
/// single file, under the free name it found).
///
/// # Errors
///
/// When a path isn't in an archive, the files don't fit on the drive, or `cancel` is set. When every file failed, or
/// every item asked for, with why the first file failed.
fn stage_into(
    folder: &Path,
    paths: &[String],
    named: Option<&str>,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    let (mut jobs, mut staged) = plan_jobs(folder, paths, named)?;
    let files = jobs.len();
    let mut missed = Vec::new();
    drop_unextractable(&mut jobs, &mut missed);
    let bytes = jobs
        .iter()
        .fold(0u64, |total, j| total.saturating_add(j.archive.tree.node(j.node).size));
    extract::check_space(folder, bytes)?;
    extract_jobs(folder, &jobs, work_of(&jobs), cancel, progress, &mut missed)?;
    // An item asked for whose files all failed isn't there to copy. Nor is one that something else took away, as a virus
    // scanner does.
    let mut gone = Vec::new();
    let mut asked = paths.iter();
    staged.retain(|p| {
        let there = Path::new(p).exists();
        gone.extend(asked.next().filter(|_| !there));
        there
    });
    // Nothing to copy when every file failed (empty folders alone are worth copying).
    if !missed.is_empty() && (missed.len() >= files || staged.is_empty()) {
        return Err(missed.swap_remove(0).1);
    }
    gone.retain(|top| !missed.iter().any(|(path, _)| path.starts_with(top.as_str())));
    let skipped = missed
        .into_iter()
        .chain(gone.into_iter().map(|top| (top.clone(), Failure::NotFound)))
        .map(|(path, failure)| Skipped {
            path,
            reason: failure.to_string(),
        })
        .collect();
    Ok(Staged {
        // The window takes the folder as text.
        folder: into_text(folder),
        paths: staged,
        skipped,
        bytes,
    })
}

/// The path of `node` below `top`, "\" between folders ("" for `top` itself).
pub(super) fn relative(tree: &Tree, top: u32, mut node: u32) -> String {
    let mut parts = Vec::new();
    while node != top && node != ROOT {
        parts.push(&*tree.node(node).name);
        node = tree.node(node).parent;
    }
    parts.reverse();
    parts.join("\\")
}

/// Stops the tab's running copy out of an archive.
pub fn cancel_archive_stage(lane: &str) {
    if let Some(cancel) = state().stages.get(lane) {
        cancel.store(true, Ordering::SeqCst);
    }
}

/// Deletes a staging folder once Windows' file engine has copied what's in it.
///
/// # Errors
///
/// `Error::NotExtracted` when `folder` isn't one Glint extracted to.
pub async fn archive_unstage(folder: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || {
        if !extract::is_ours(&folder) {
            return Err(Error::NotExtracted);
        }
        extract::remove_tree(&folder);
        Ok(())
    })
    .await?
}
