//! Files with the same content, of which one always stays.
//!
//! Compared by size first, then by their first and last bytes, and what is still alike as a whole with BLAKE3. Names
//! don't matter.

use super::programs::{self, Programs};
use super::search::{fd_paths, index_search};
use super::{
    Engines, Error, Found, JoinError, Phase, Report, Reporter, Run, ScanOptions, junk, keep_key, kept, now_ms,
    off_limits, spawn_blocking, unix_ms,
};
use crate::aware::twins::{Hashed, NOT_ON_DISK, Sampled, hash_file, sample_edges};
use crate::fsx::{in_remote_folder, lowercase, ms_since};
use glint_win::files::{Stamp, stamp};
use glint_win::volumes::NoDiskDialogs;
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

/// `FILE_ATTRIBUTE_SYSTEM`.
const SYSTEM: u32 = 0x4;

/// Folders not looked into below the one asked for, besides hidden ones and those programs are installed in: what is in
/// them is programs' own too, which need every file where it is.
const PROGRAMS: &[&str] = &["AppData", "Windows.old"];

/// The files of which a folder with a password holds at least one. They are alike, and both are needed.
pub const LOCKED_FOLDERS_HOLD: [&str; 2] = ["Locked by GFiles.json", "Locked by GFiles (copy).json"];

/// Files up to this long are read whole at once; of longer ones their first and last 4 KB are compared first.
const SHORT: u64 = 16 * 1024;

/// A file as it was before its content was read.
pub(super) struct Candidate {
    path: String,
    size: u64,
    date: i64,
    made: i64,
    stamp: Option<Stamp>,
}

impl Candidate {
    /// The file at `path`, unless it is a link, empty, Windows' own or not on this disk.
    fn at(path: String) -> Option<Candidate> {
        let meta = std::fs::symlink_metadata(&path).ok().filter(Metadata::is_file)?;
        (meta.len() > 0 && meta.file_attributes() & (SYSTEM | NOT_ON_DISK) == 0).then(|| Candidate {
            size: meta.len(),
            date: unix_ms(meta.modified().ok()),
            made: unix_ms(meta.created().ok()),
            stamp: None,
            path,
        })
    }
}

/// What a file's bytes say, as far as they were read.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Content {
    /// All of it.
    Whole(blake3::Hash),
    /// Its first and last bytes.
    Edges(blake3::Hash),
}

/// What came of reading a file.
enum Read {
    Content(Content, Stamp),
    /// It has more than one name, so deleting this one frees nothing.
    Linked,
    /// A program has it open, this account may not read it, or its file system can't say which file it is: then one file
    /// by two ways would look like two.
    Unreadable,
}

/// The first look into a file: whole when it is [`SHORT`], else its edges.
///
/// # Errors
///
/// When the run is stopped.
fn first_look(file: &Candidate, run: &Run) -> Result<Read, Error> {
    let path = Path::new(&file.path);
    let Ok(open) = File::open(path) else {
        return Ok(Read::Unreadable);
    };
    let Some(stamp) = stamp(&open).ok().filter(|stamp| stamp.identity.file_index != 0) else {
        return Ok(Read::Unreadable);
    };
    if stamp.names > 1 {
        return Ok(Read::Linked);
    }
    drop(open);
    let content = if file.size <= SHORT {
        whole(file, run)?
    } else {
        match sample_edges(path, file.size, &run.stop) {
            Sampled::Sample(edges) => Some(Content::Edges(blake3::hash(edges.as_slice()))),
            Sampled::Unreadable => None,
            Sampled::Stopped => return Err(Error::Cancelled),
        }
    };
    Ok(content.map_or(Read::Unreadable, |content| Read::Content(content, stamp)))
}

/// All of a file; None when it can't be read or has another length by now.
///
/// # Errors
///
/// When the run is stopped.
fn whole(file: &Candidate, run: &Run) -> Result<Option<Content>, Error> {
    match hash_file(Path::new(&file.path), file.size, &run.stop) {
        Hashed::Hash(hash) => Ok(Some(Content::Whole(hash))),
        Hashed::Unreadable => Ok(None),
        Hashed::Stopped => Err(Error::Cancelled),
    }
}

/// Folders whose files aren't compared, each looked at once.
pub(super) struct Closed {
    /// In small letters: the index spells a path as the disk does, whatever was asked for.
    root: PathBuf,
    known: HashMap<PathBuf, bool>,
}

impl Closed {
    pub(super) fn below(root: &str) -> Self {
        Closed {
            root: PathBuf::from(root.to_lowercase()),
            known: HashMap::new(),
        }
    }

    /// Whether `folder` is below the root.
    fn is_below(&self, folder: &Path) -> bool {
        let folder = PathBuf::from(lowercase(folder.as_os_str()));
        folder != self.root && folder.starts_with(&self.root)
    }

    /// Whether `folder` or one it is in has a password, or below the root is build output or a package cache: a project
    /// or a program needs all of that, and Developer junk has it as a whole.
    pub(super) fn has(&mut self, folder: &Path) -> bool {
        if let Some(&known) = self.known.get(folder) {
            return known;
        }
        let closed = LOCKED_FOLDERS_HOLD.iter().any(|name| folder.join(name).is_file())
            || (junk::is_made(folder) && self.is_below(folder))
            || folder.parent().is_some_and(|above| self.has(above));
        self.known.insert(folder.to_path_buf(), closed);
        closed
    }
}

/// The files below `root` that could have a double: those of a size that another one has too. By their size in the
/// index or on the disk, less what `options` keeps out.
///
/// # Errors
///
/// When fd can't look where the index can't, or the run is stopped.
fn of_one_size(
    root: &str,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
    engines: &mut Engines,
) -> Result<Vec<String>, Error> {
    let keep: HashSet<String> = options.keep.iter().map(|path| keep_key(path)).collect();
    let skip: Vec<&str> = programs::PLACES.iter().chain(PROGRAMS).copied().collect();
    // Below `root` only: looking in a folder that's in AppData, or in a program's, was asked for.
    let from = root.trim_end_matches('\\').len();
    let mut programs = Programs::default();
    let asked = programs::installed(&root.to_lowercase()) || programs.claim(Path::new(root));
    let mut sizes: HashMap<u64, Vec<String>> = HashMap::new();
    let mut files = 0;
    let mut take = |path: String, size: u64, attrs: u32| {
        let in_place = path
            .get(from..)
            .unwrap_or_default()
            .split('\\')
            .any(|part| skip.iter().any(|name| part.eq_ignore_ascii_case(name)));
        if size == 0
            || attrs & (SYSTEM | NOT_ON_DISK) != 0
            || in_place
            || off_limits(&path)
            || in_remote_folder(&path)
            || (!keep.is_empty() && kept(&keep, &path))
        {
            return;
        }
        files += 1;
        sizes.entry(size).or_default().push(path);
        progress.update(Phase::Searching, files, 0, 0);
    };
    let indexed = if use_index {
        index_search(root, &["file: size:>=1".into()], false, &skip, &run.stop, |hit| {
            if !hit.dir {
                take(hit.path, hit.size, hit.attrs);
            }
        })
    } else {
        None
    };
    run.stopped()?;
    engines.index = indexed.is_some();
    let rest = indexed.unwrap_or_else(|| vec![root.to_string()]);
    if !rest.is_empty() {
        engines.fd = true;
        for path in fd_paths(&["--type=file", "--size=+1b"], None, &rest, &skip, run)? {
            run.stopped()?;
            if let Some((size, _, attrs)) = super::stat_file(&path) {
                take(path, size, attrs);
            }
        }
    }
    let mut closed = Closed::below(root);
    // The index can hand a hit over and then fail, and fd finds the same file again.
    let mut seen = HashSet::new();
    let mut open = Vec::new();
    for path in sizes.into_values().filter(|paths| paths.len() > 1).flatten() {
        run.stopped()?;
        let lower = path.to_lowercase();
        let of_program = !asked && (programs::installed(&lower) || programs.hold(Path::new(&path)));
        if seen.insert(lower) && !of_program && !Path::new(&path).parent().is_some_and(|folder| closed.has(folder)) {
            open.push(path);
        }
    }
    Ok(open)
}

/// Those of `files` whose `key` another one has too.
fn shared<T, K: Eq + std::hash::Hash>(files: Vec<T>, key: impl Fn(&T) -> K) -> Vec<Vec<T>> {
    let mut groups: HashMap<K, Vec<T>> = HashMap::new();
    for file in files {
        groups.entry(key(&file)).or_default().push(file);
    }
    groups.into_values().filter(|group| group.len() > 1).collect()
}

/// Threads to compare on: one on a disk that has to seek, which is slower the more is read at once.
fn threads(root: &str) -> usize {
    let drive = Path::new(root).ancestors().last().unwrap_or_else(|| Path::new(root));
    if glint_win::volumes::seeks(drive).unwrap_or(false) {
        1
    } else {
        std::thread::available_parallelism().map_or(2, |cores| (cores.get() / 2).clamp(2, 8))
    }
}

/// How far comparing has got, from all its threads.
#[derive(Default)]
struct Compared {
    files: AtomicUsize,
    bytes: AtomicU64,
}

impl Compared {
    fn add(&self, bytes: u64, progress: &Reporter) {
        let files = self.files.fetch_add(1, Ordering::Relaxed) + 1;
        let bytes = self.bytes.fetch_add(bytes, Ordering::Relaxed) + bytes;
        progress.update(Phase::Comparing, files, 0, bytes);
    }
}

/// Groups of files below `root` with the same content, the one that frees the most first. Left out are empty files,
/// links, files with several names (hard links), files that aren't on this disk (reading would download them), folders
/// with a password, hidden folders and [`PROGRAMS`], and build output and package caches.
///
/// # Errors
///
/// When fd can't look where the index can't, the folder is [only shown here](Error::OnlyShown), or the run is stopped.
pub(super) fn find_same(
    root: &str,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let started = Instant::now();
    if in_remote_folder(root) {
        return Err(Error::OnlyShown);
    }
    let mut engines = Engines::default();
    progress.phase(Phase::Searching, 0, 0, 0);
    let paths = of_one_size(root, options, run, use_index, progress, &mut engines)?;
    run.stopped()?;
    progress.phase(Phase::Comparing, 0, 0, 0);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads(root))
        .thread_name(|n| format!("cleanup-compare-{n}"))
        .build()?;
    let (mut groups, mut held) = pool.install(|| compare(paths, options, run, progress))?;
    let frees = |group: &Vec<Candidate>| {
        let more = u64::try_from(group.len().saturating_sub(1)).unwrap_or(u64::MAX);
        group.first().map_or(0, |file| file.size.saturating_mul(more))
    };
    for group in &mut groups {
        group.1.sort_by_cached_key(|file| file.path.to_lowercase());
    }
    groups.sort_by_cached_key(|(_, group)| {
        (
            Reverse(frees(group)),
            group.first().map(|file| file.path.to_lowercase()),
        )
    });
    held.sort();
    let found: usize = groups.iter().map(|(_, group)| group.len()).sum();
    let mut items = Vec::new();
    for (content, mut group) in groups {
        // A group is listed whole, except for one that is too long by itself.
        if !items.is_empty() && items.len() + group.len() > options.limit {
            break;
        }
        group.truncate(options.limit);
        let kind = content.to_hex();
        items.extend(group.into_iter().map(|file| Found {
            path: file.path,
            size: file.size,
            date: file.date,
            kind: kind.to_string(),
            made: file.made,
            stamp: file.stamp,
        }));
    }
    let report = Report {
        total: items.iter().map(|file| file.size).sum(),
        engine: engines.name(),
        elapsed: ms_since(started),
        more: found - items.len(),
        held: held.len(),
        held_paths: held,
        unsized_paths: Vec::new(),
        items,
    };
    progress.phase(Phase::Done, report.items.len(), 0, report.total);
    Ok(report)
}

/// The groups of the same content among the files at `paths`, by that content, and the paths that couldn't be read.
///
/// # Errors
///
/// When the run is stopped.
#[expect(clippy::type_complexity, reason = "the two lists that one caller takes apart")]
pub(super) fn compare(
    paths: Vec<String>,
    options: &ScanOptions,
    run: &Run,
    progress: &Reporter,
) -> Result<(Vec<(blake3::Hash, Vec<Candidate>)>, Vec<String>), Error> {
    let compared = Compared::default();
    let newest = options
        .untouched_for
        .map(|untouched| now_ms().saturating_sub(i64::try_from(untouched).unwrap_or(i64::MAX)));
    let files: Vec<Candidate> = paths
        .into_par_iter()
        .map(|path| run.stopped().map(|()| Candidate::at(path)))
        .filter_map(Result::transpose)
        .filter(|file| {
            let old = |file: &Candidate| newest.is_none_or(|newest| file.date > 0 && file.date < newest);
            file.as_ref().map_or(true, old)
        })
        .collect::<Result<_, Error>>()?;
    // Their size on the disk counts, which the index may not have yet.
    let alike: Vec<Candidate> = shared(files, |file| file.size).into_iter().flatten().collect();
    let looks: Vec<(Candidate, Read)> = alike
        .into_par_iter()
        .map(|file| {
            let read = first_look(&file, run)?;
            compared.add(file.size.min(SHORT), progress);
            Ok((file, read))
        })
        .collect::<Result<_, Error>>()?;
    let mut held = Vec::new();
    let mut read = Vec::new();
    // One file by two ways, such as a drive letter for a folder, is one file.
    let mut known = HashSet::new();
    for (mut file, look) in looks {
        match look {
            Read::Unreadable => held.push(file.path),
            Read::Content(content, stamp)
                if known.insert((stamp.identity.volume_serial, stamp.identity.file_index)) =>
            {
                file.stamp = Some(stamp);
                read.push((file, content));
            }
            Read::Content(..) | Read::Linked => {}
        }
    }
    let alike: Vec<(Candidate, Content)> = shared(read, |(file, content)| (file.size, *content))
        .into_iter()
        .flatten()
        .collect();
    let wholes: Vec<(Candidate, Option<Content>)> = alike
        .into_par_iter()
        .map(|(file, content)| match content {
            Content::Whole(_) => Ok((file, Some(content))),
            Content::Edges(_) => {
                let content = whole(&file, run)?;
                compared.add(file.size, progress);
                Ok((file, content))
            }
        })
        .collect::<Result<_, Error>>()?;
    let mut read = Vec::new();
    for (file, content) in wholes {
        match content {
            Some(Content::Whole(hash)) => read.push((file, hash)),
            Some(Content::Edges(_)) | None => held.push(file.path),
        }
    }
    let groups = shared(read, |(file, hash)| (file.size, *hash))
        .into_iter()
        .filter_map(|group| {
            let hash = group.first()?.1;
            Some((hash, group.into_iter().map(|(file, _)| file).collect()))
        })
        .collect();
    Ok((groups, held))
}

/// Files with the same content, of which some are to go.
#[derive(Debug, Clone, Default)]
pub struct Spare {
    /// Those to go.
    pub going: Vec<Found>,
    /// Those to stay.
    pub staying: Vec<Found>,
}

/// Whether the path still has the file that was found there, as it was: not another one, as when its folder became a
/// link, and not changed since, whatever its date says.
fn unchanged(file: &Found) -> bool {
    Candidate::at(file.path.clone()).is_some_and(|now| now.size == file.size && now.date == file.date)
        && file.stamp.is_some()
        && File::open(&file.path).and_then(|open| stamp(&open)).ok() == file.stamp
}

/// The paths of what may go now: only files that are as they were found, and only of groups where one that stays is
/// so too.
///
/// # Errors
///
/// When the task that looks panicked.
pub async fn still_spare(groups: Vec<Spare>) -> Result<Vec<String>, JoinError> {
    spawn_blocking(move || {
        // None of Windows' windows for a drive that went away.
        let _no_dialogs = NoDiskDialogs::on_this_thread();
        groups
            .into_iter()
            .filter(|group| group.staying.iter().any(unchanged))
            .flat_map(|group| group.going)
            .filter(unchanged)
            .map(|file| file.path)
            .collect()
    })
    .await
}
