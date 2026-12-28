//! Changing what is in a zip, a 7z or a tar: files and folders put into any folder of it, deleted, renamed, and new
//! folders. This makes the plan, which says of each entry whether it stays, goes or gets another name, and what is
//! new. `add.rs` (zip), `add/sevenz.rs` and `change/tar.rs` write the new archive by it.

mod tar;

use super::add::sevenz::write_7z_by;
use super::add::{
    Error, MARKS_READ, MarksEntries, Stamp, Top, WriteError, format_of, read_top_marks, refuse, write_zip_by,
};
use super::compress::Error as CompressError;
use super::extract::read_failure;
use super::pack::{Item, items_of, left_out, marks_entry, marks_lines};
use super::read::{Claim, Format, Source};
use super::stream::Scan;
use super::tree::{self, ENCRYPTED, clean_name, clean_path};
use super::{Failure, Skipped, guarded, state};
use crate::fsx;
use glint_model::marks::BESIDE_NAME;
use glint_model::marks::lines::{Beside, Line};
use glint_model::paths::into_text;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// What happens to a file whose name is taken in the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// It takes the place of the one there.
    Replace,
    /// It does when it is newer, and else it is left out.
    ReplaceOlder,
    /// It is left out.
    Skip,
    /// It gets a number, like "report (2).pdf". So does a folder, with all that is in it.
    KeepBoth,
}

/// One change to an archive. Paths in it are written as the window shows them, with "\" between folders, and "" is its
/// top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Files and folders on disk go into a folder of the archive. The originals stay.
    Put {
        /// What goes in, with all that is in the folders.
        paths: Vec<PathBuf>,
        /// Where to.
        folder: String,
        /// What happens to a file whose name is taken there.
        taken: Taken,
    },
    /// Files and folders go, for good.
    Delete(Vec<String>),
    /// A file or a folder gets another name.
    Rename {
        /// What is renamed.
        path: String,
        /// Its new name.
        name: String,
    },
    /// A folder with nothing in it, numbered when its name is taken.
    NewFolder {
        /// Where it goes.
        folder: String,
        /// Its name.
        name: String,
    },
}

/// What came of a change.
#[derive(Debug, Default)]
pub(super) struct Changed {
    /// The bytes of the files put in.
    pub(super) bytes: u64,
    /// What was left out, and why.
    pub(super) skipped: Vec<Skipped>,
    /// Where in the archive what was put in, renamed or made is, as the window shows it.
    pub(super) made: Vec<String>,
}

/// What becomes of an entry that is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Edit {
    Keep,
    Drop,
    /// It gets this path, with "/" between folders and none at the end.
    Rename(String),
}

/// What a new archive is written by.
pub(super) struct Plan {
    /// For each entry of the archive, in its order.
    pub(super) edits: Vec<Edit>,
    /// Folders with no other entry, with "/" between them and none at the end.
    pub(super) folders: Vec<String>,
    /// What comes from the disk.
    pub(super) items: Vec<Item>,
    /// The `.glint-marks` that are new or written again.
    pub(super) marks: MarksEntries,
    /// What of `items` takes the place of an entry. Without it, that entry would be lost.
    replacing: HashSet<PathBuf>,
}

impl Plan {
    /// The edit of entry `i`.
    pub(super) fn edit(&self, i: usize) -> &Edit {
        self.edits.get(i).unwrap_or(&Edit::Keep)
    }

    /// Fails when a file that was to take an entry's place couldn't be read after all, as then neither would be there.
    ///
    /// # Errors
    ///
    /// [`CompressError::NoneRead`] with that file.
    pub(super) fn check_replaced(&self, skipped: &[Skipped]) -> Result<(), CompressError> {
        let lost = skipped
            .iter()
            .find(|left| self.replacing.contains(Path::new(&left.path)));
        lost.map_or(Ok(()), |left| Err(CompressError::NoneRead(left.clone())))
    }

    /// Whether nothing would be other than it is.
    fn changes_nothing(&self) -> bool {
        self.edits.iter().all(|edit| *edit == Edit::Keep)
            && self.folders.is_empty()
            && self.items.is_empty()
            && self.marks.is_empty()
    }
}

/// A path in the archive with what keeps names apart: the folders and the name, in lowercase as Windows compares them.
type Key = Vec<String>;

/// The key of a path's `parts`.
fn key_of(parts: &[String]) -> Key {
    parts.iter().map(|part| part.to_lowercase()).collect()
}

/// An archive as the plan sees it.
struct Listing<'a> {
    entries: &'a [tree::Item],
    /// Each entry's folders and name as Windows can have them, which is how the window shows them. Empty for one that
    /// names nothing and isn't shown.
    parts: Vec<Vec<String>>,
    keys: Vec<Key>,
}

impl<'a> Listing<'a> {
    fn new(entries: &'a [tree::Item]) -> Listing<'a> {
        let parts: Vec<Vec<String>> = entries.iter().map(|entry| clean_path(&entry.path)).collect();
        Listing {
            keys: parts.iter().map(|parts| key_of(parts)).collect(),
            entries,
            parts,
        }
    }

    /// The entries at `target` or in it.
    fn under<'b>(&'b self, target: &'b [String]) -> impl Iterator<Item = usize> + 'b {
        self.keys
            .iter()
            .enumerate()
            .filter(move |(_, key)| key.starts_with(target))
            .map(|(i, _)| i)
    }
}

/// What has a name in the archive once the edits so far are made.
#[derive(Clone, Copy, PartialEq, Eq)]
enum There {
    Folder,
    /// A file, with its date in Unix milliseconds.
    File(i64),
}

/// Everything there after `edits`, folders without an entry of their own too.
fn there(listing: &Listing, edits: &[Edit]) -> HashMap<Key, There> {
    let mut there = HashMap::new();
    for ((key, entry), edit) in listing.keys.iter().zip(listing.entries).zip(edits) {
        let renamed;
        let key = match edit {
            Edit::Drop => continue,
            Edit::Keep => key,
            Edit::Rename(name) => {
                renamed = key_of(&clean_path(name));
                &renamed
            }
        };
        let Some((_, folders)) = key.split_last() else { continue };
        for n in 1..=folders.len() {
            there.insert(folders.iter().take(n).cloned().collect(), There::Folder);
        }
        let own = if entry.dir {
            There::Folder
        } else {
            There::File(entry.modified)
        };
        // A folder wins over a file of its name, as it does in the window.
        let place = there.entry(key.clone()).or_insert(own);
        if *place != There::Folder {
            *place = own;
        }
    }
    there
}

/// The archive's path of `parts` with "/" between them.
fn joined(parts: &[String]) -> String {
    parts.join("/")
}

/// The `.glint-marks` lines that go or change with the names in each folder.
#[derive(Default)]
struct MarksChanges {
    /// By the folder, as it is after the change with "/" between: the names whose lines go (in lowercase).
    gone: BTreeMap<String, HashSet<String>>,
    /// The one name that changed: its folder, what it was (in lowercase) and what it is.
    renamed: Option<(String, String, String)>,
}

impl MarksChanges {
    /// The line for `parts` goes.
    fn goes(&mut self, parts: &[String]) {
        if let Some((name, folder)) = parts.split_last() {
            self.gone.entry(joined(folder)).or_default().insert(name.to_lowercase());
        }
    }
}

/// A plan being made.
struct Draft<'a> {
    listing: Listing<'a>,
    edits: Vec<Edit>,
    folders: Vec<String>,
    items: Vec<Item>,
    marks: MarksChanges,
    replacing: HashSet<PathBuf>,
    skipped: Vec<Skipped>,
    made: Vec<String>,
}

impl<'a> Draft<'a> {
    fn new(entries: &'a [tree::Item]) -> Draft<'a> {
        Draft {
            listing: Listing::new(entries),
            edits: vec![Edit::Keep; entries.len()],
            folders: Vec::new(),
            items: Vec::new(),
            marks: MarksChanges::default(),
            replacing: HashSet::new(),
            skipped: Vec::new(),
            made: Vec::new(),
        }
    }

    fn set(&mut self, i: usize, edit: Edit) {
        if let Some(place) = self.edits.get_mut(i) {
            *place = edit;
        }
    }

    /// Notes that something at `parts` is new, for the window to select.
    fn made(&mut self, parts: &[String]) {
        self.made.push(parts.join("\\"));
    }

    /// Leaves `paths` and all that is in them out. A folder that was there only through them stays, empty.
    ///
    /// # Errors
    ///
    /// [`Failure::NotFound`] when one isn't there.
    fn delete(&mut self, paths: &[String]) -> Result<(), super::Error> {
        let mut targets: HashMap<Key, usize> = HashMap::new();
        for path in paths {
            let parts = clean_path(path);
            if parts.is_empty() {
                return Err(Failure::NotFound.into());
            }
            targets.insert(key_of(&parts), 0);
            self.marks.goes(&parts);
        }
        let mut parents = BTreeSet::new();
        for i in 0..self.edits.len() {
            let Some(key) = self.listing.keys.get(i) else { continue };
            let mut gone = None;
            for n in 1..=key.len() {
                if let Some(found) = key.get(..n).and_then(|start| targets.get_mut(start)) {
                    *found += 1;
                    gone = gone.or(Some(n));
                }
            }
            let Some(n) = gone else { continue };
            // As the archive writes it, which another program may care about.
            if let Some(parts) = self.listing.parts.get(i) {
                parents.insert(parts.iter().take(n - 1).cloned().collect::<Vec<_>>());
            }
            self.set(i, Edit::Drop);
        }
        if targets.values().any(|&found| found == 0) {
            return Err(Failure::NotFound.into());
        }
        let left = there(&self.listing, &self.edits);
        let mut kept = HashSet::new();
        for parent in parents {
            let key = key_of(&parent);
            if !parent.is_empty() && !left.contains_key(&key) && kept.insert(key) {
                self.folders.push(joined(&parent));
            }
        }
        Ok(())
    }

    /// Gives what is at `path` the name `name`.
    ///
    /// # Errors
    ///
    /// When it isn't there, Windows doesn't take the name, or it is taken.
    fn rename(&mut self, path: &str, name: &str) -> Result<(), super::Error> {
        let parts = clean_path(path);
        let key = key_of(&parts);
        let Some((own, folder)) = parts.split_last() else {
            return Err(Failure::NotFound.into());
        };
        if clean_name(name).as_deref() != Some(name) || name.contains(['/', '\\']) {
            return Err(Error::BadName.into());
        }
        let found: Vec<usize> = self.listing.under(&key).collect();
        if found.is_empty() {
            return Err(Failure::NotFound.into());
        }
        let mut new = folder.to_vec();
        new.push(name.to_owned());
        let taken = key_of(&new);
        if taken != key && self.listing.under(&taken).next().is_some() {
            return Err(Error::NameTaken(name.to_owned()).into());
        }
        for i in found {
            let Some(old) = self.listing.parts.get(i) else { continue };
            let renamed: Vec<String> = old
                .iter()
                .enumerate()
                .map(|(at, part)| {
                    if at == folder.len() {
                        name.to_owned()
                    } else {
                        part.clone()
                    }
                })
                .collect();
            self.set(i, Edit::Rename(joined(&renamed)));
        }
        self.marks.renamed = Some((joined(folder), own.to_lowercase(), name.to_owned()));
        self.made(&new);
        Ok(())
    }

    /// Makes the folder `name` in `folder`.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take the name, or every number is taken.
    fn new_folder(&mut self, folder: &str, name: &str) -> Result<(), super::Error> {
        if clean_name(name).as_deref() != Some(name) || name.contains(['/', '\\']) {
            return Err(Error::BadName.into());
        }
        let folder = clean_path(folder);
        let there = there(&self.listing, &self.edits);
        let mut parts = folder.clone();
        parts.push(free_name(name, fsx::NewItem::Folder, |free| {
            there.contains_key(&child(&folder, free))
        })?);
        self.folders.push(joined(&parts));
        self.made(&parts);
        Ok(())
    }

    /// Puts each of `paths` with everything under it into `folder`.
    ///
    /// # Errors
    ///
    /// When nothing could be read, or every number of a name is taken.
    fn put(&mut self, paths: &[PathBuf], folder: &str, taken: Taken) -> Result<(), super::Error> {
        let folder = clean_path(folder);
        let there = there(&self.listing, &self.edits);
        // The names put in so far, for two items of one name from different folders.
        let mut new = HashSet::new();
        let mut any = false;
        for path in paths {
            let (items, left) = items_of(std::slice::from_ref(path));
            self.skipped.extend(left);
            let Some(first) = items.first() else { continue };
            any = true;
            let (own, dir) = (first.name.trim_end_matches('/').to_owned(), first.dir);
            let kind = if dir { fsx::NewItem::Folder } else { fsx::NewItem::File };
            let number = taken == Taken::KeepBoth || new.contains(&own.to_lowercase());
            let name = if number {
                free_name(&own, kind, |free| {
                    new.contains(&free.to_lowercase()) || there.contains_key(&child(&folder, free))
                })?
            } else {
                own.clone()
            };
            new.insert(name.to_lowercase());
            let mut top = folder.clone();
            top.push(name);
            let before = self.items.len();
            self.put_items(items, &own, &joined(&top), &there, taken);
            if self.items.len() > before {
                self.made(&top);
            }
        }
        if any {
            return Ok(());
        }
        Err(self
            .skipped
            .first()
            .cloned()
            .map_or(CompressError::NothingRead, CompressError::NoneRead)
            .into())
    }

    /// Takes in `items`, of which the first is called `own` and is to be at `top`, where files that are `there` already
    /// are treated as `taken` says and folders are merged.
    fn put_items(&mut self, items: Vec<Item>, own: &str, top: &str, there: &HashMap<Key, There>, taken: Taken) {
        // What has a file where a folder should go, or the other way round, with all that is in it.
        let mut blocked: Option<String> = None;
        for mut item in items {
            let rest = item.name.strip_prefix(own).unwrap_or_default().to_owned();
            if blocked.as_deref().is_some_and(|blocked| item.name.starts_with(blocked)) {
                continue;
            }
            let old_name = std::mem::replace(&mut item.name, format!("{top}{rest}"));
            let parts = clean_path(&item.name);
            let key = key_of(&parts);
            match there.get(&key) {
                None => self.items.push(item),
                Some(There::Folder) if item.dir => {}
                Some(There::File(old)) if !item.dir => {
                    let goes = match taken {
                        Taken::Replace | Taken::KeepBoth => true,
                        Taken::Skip => false,
                        Taken::ReplaceOlder => is_newer(&item.path, *old),
                    };
                    if !goes {
                        continue;
                    }
                    // One that can't be read leaves the entry where it is.
                    if let Err(error) = File::open(&item.path) {
                        self.skipped.push(left_out(&item.path, &error));
                        continue;
                    }
                    let old: Vec<usize> = self.listing.under(&key).collect();
                    for i in old {
                        self.set(i, Edit::Drop);
                    }
                    self.replacing.insert(item.path.clone());
                    self.items.push(item);
                }
                Some(_) => {
                    self.skipped.push(Skipped {
                        path: into_text(&item.path),
                        reason: Error::OtherKind.to_string(),
                    });
                    if item.dir {
                        blocked = Some(old_name);
                    }
                }
            }
        }
    }
}

/// The key of `name` in `folder`.
fn child(folder: &[String], name: &str) -> Key {
    let mut key = key_of(folder);
    key.push(name.to_lowercase());
    key
}

/// `name`, or the first number of it that isn't `taken`, as a new item on disk gets one.
///
/// # Errors
///
/// [`fsx::Error::NoFreeName`] when every number is taken.
fn free_name(name: &str, kind: fsx::NewItem, taken: impl Fn(&str) -> bool) -> Result<String, fsx::Error> {
    (1..10_000)
        // Numbering a name that is text keeps it text.
        .map(|n| into_text(fsx::numbered(name, kind, n)))
        .find(|free| !taken(free))
        .ok_or(fsx::Error::NoFreeName)
}

/// Whether the file at `path` is newer than `old`, a date in Unix milliseconds. A zip keeps dates to two seconds, so a
/// file is newer only by more than that.
fn is_newer(path: &Path, old: i64) -> bool {
    let modified = fs::metadata(path).and_then(|meta| meta.modified()).ok();
    let since = modified.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
    since
        .and_then(|since| i64::try_from(since.as_millis()).ok())
        .is_some_and(|new| new > old.saturating_add(2000))
}

/// An archive open to be changed.
pub(super) struct Open {
    pub(super) source: Source,
    pub(super) entries: Vec<tree::Item>,
    pub(super) format: Format,
    /// What its files are encrypted with, for the new ones to be too. None when none is.
    pub(super) password: Option<String>,
    /// A 7z whose names are encrypted too.
    pub(super) names_hidden: bool,
}

/// Opens the zip, 7z or tar at `archive`, with the password that was given for it.
///
/// # Errors
///
/// When it is none of these or a file of another kind that only is a zip inside, it can't be read, or it wants a
/// password that wasn't given.
fn open(archive: &Path, cancel: &AtomicBool) -> Result<Open, super::Error> {
    let path = into_text(archive);
    let name = into_text(archive.file_name().unwrap_or_default());
    let claimed = Format::claimed(&name).filter(|&(_, claim)| claim == Claim::Browse);
    let Some((format, _)) = claimed else {
        return Err(Error::Unsupported(format_of(archive)?).into());
    };
    let password = state().passwords.get(&path.to_lowercase()).cloned();
    let scan = Scan::new(0);
    let read = |password: Option<&str>| guarded(|| Source::open(archive, format, &scan, password));
    let (opened, names_hidden) = match read(None) {
        Err(Failure::EncryptedList(_) | Failure::Encrypted) => match &password {
            Some(password) => (read(Some(password)), true),
            None => return Err(Failure::EncryptedList(path).into()),
        },
        opened => (opened, false),
    };
    let (source, entries, format) = opened?;
    if cancel.load(Ordering::Relaxed) {
        return Err(CompressError::Cancelled.into());
    }
    if !matches!(format, Format::Zip | Format::SevenZ | Format::Tar(_)) {
        return Err(Error::Unsupported(format).into());
    }
    let locked = names_hidden || entries.iter().any(|entry| entry.attrs & ENCRYPTED != 0);
    let (source, entries) = match &password {
        // Read again with it, for its files to be readable.
        Some(password) if locked && !names_hidden => {
            let (source, entries, _) = read(Some(password))?;
            (source, entries)
        }
        _ => (source, entries),
    };
    Ok(Open {
        source,
        entries,
        format,
        password: password.filter(|_| locked),
        names_hidden,
    })
}

/// Reads the entries `at`, each to one byte past the size limit of a `.glint-marks` ([`MARKS_READ`]).
///
/// # Errors
///
/// When one can't be read, or `cancel` is set.
fn read_texts(
    source: &Source,
    archive: &Path,
    at: &[usize],
    cancel: &AtomicBool,
) -> Result<Vec<Vec<u8>>, super::Error> {
    use std::io::Read as _;
    let mut texts = Vec::with_capacity(at.len());
    let mut failed = None;
    let unread = source.read_each(
        archive,
        at,
        &mut |_, reader| {
            let mut text = Vec::new();
            match reader.take(MARKS_READ).read_to_end(&mut text) {
                Ok(_) => texts.push(text),
                // Read errors here come from unpacking, so they are judged as extraction judges them.
                Err(e) => failed = Some(read_failure(e)),
            }
            failed.is_none()
        },
        &mut |_| !cancel.load(Ordering::Relaxed),
    );
    if cancel.load(Ordering::Relaxed) {
        return Err(CompressError::Cancelled.into());
    }
    match failed.or_else(|| unread.into_iter().next().map(|(_, failure)| failure)) {
        Some(failure) => Err(failure.into()),
        None => Ok(texts),
    }
}

/// The `.glint-marks` to write: those of folders whose names change, and those with marks of what is new. What they
/// take the place of is left out by `edits`.
///
/// # Errors
///
/// When one that has to change can't be read, is too big or isn't text, or `cancel` is set.
fn marks(
    opened: &Open,
    archive: &Path,
    listing: &Listing,
    edits: &mut [Edit],
    changes: MarksChanges,
    items: &[Item],
    cancel: &AtomicBool,
) -> Result<MarksEntries, super::Error> {
    let mut new = marks_lines(items);
    // What a file that is put in had here before isn't the new one's.
    let mut gone = changes.gone;
    for item in items {
        let name = item.name.trim_end_matches('/');
        let (folder, leaf) = name.rsplit_once('/').unwrap_or(("", name));
        gone.entry(folder.to_owned()).or_default().insert(leaf.to_lowercase());
    }
    let mut folders: BTreeSet<String> = gone.keys().cloned().collect();
    folders.extend(new.keys().map(|folder| (*folder).to_owned()));
    folders.extend(changes.renamed.iter().map(|(folder, _, _)| folder.clone()));
    // Every folder's own, by the folder.
    let own = BESIDE_NAME.to_lowercase();
    let mut here: HashMap<&[String], Vec<usize>> = HashMap::new();
    for (i, (key, entry)) in listing.keys.iter().zip(listing.entries).enumerate() {
        if let Some((name, folder)) = key.split_last()
            && *name == own
            && !entry.dir
            && edits.get(i) != Some(&Edit::Drop)
        {
            here.entry(folder).or_default().push(i);
        }
    }
    let mut written = Vec::new();
    for folder in folders {
        let added = new.remove(folder.as_str()).unwrap_or_default();
        let at = here.remove(key_of(&clean_path(&folder)).as_slice()).unwrap_or_default();
        let top = read_top_marks(read_texts(&opened.source, archive, &at, cancel)?);
        let gone = gone.remove(&folder).unwrap_or_default();
        let renamed = changes.renamed.as_ref().filter(|(at, _, _)| *at == folder);
        let Some(beside) = merged(top, added, &gone, renamed)? else {
            continue;
        };
        for i in at {
            if let Some(edit) = edits.get_mut(i) {
                *edit = Edit::Drop;
            }
        }
        if !beside.lines.is_empty() || !beside.unread.is_empty() {
            written.push(marks_entry(&folder, &beside));
        }
    }
    Ok(written)
}

/// The marks of a folder after a change: the lines it has without those `gone` and with the one `renamed`, then those
/// `added`. None when they stay as they are.
///
/// # Errors
///
/// [`Error::MarksTooBig`] when the folder's marks go past the caps of what is read, and [`Error::MarksNotText`] when
/// they would have to be written again and aren't UTF-8.
fn merged(
    top: Option<Top>,
    added: Vec<Line>,
    gone: &HashSet<String>,
    renamed: Option<&(String, String, String)>,
) -> Result<Option<Beside>, Error> {
    let (mut beside, not_text) = top.map_or_else(|| (Beside::default(), false), |top| (top.beside, top.not_text));
    if beside.past_caps {
        return Err(Error::MarksTooBig);
    }
    let before = beside.lines.len();
    beside.lines.retain(|line| !gone.contains(&line.name.to_lowercase()));
    let mut changed = !added.is_empty() || beside.lines.len() != before;
    if let Some((_, old, new)) = renamed {
        for line in beside.lines.iter_mut().filter(|line| line.name.to_lowercase() == *old) {
            line.name = new.as_str().into();
            changed = true;
        }
    }
    if !changed {
        return Ok(None);
    }
    if not_text {
        return Err(Error::MarksNotText);
    }
    beside.lines.extend(added);
    Ok(Some(beside))
}

/// Makes `change` to the zip, 7z or tar at `archive`, reporting (bytes done, bytes in all) as it goes and stopping when
/// `cancel` is set. A new archive is written beside it, read back, and takes its place only then.
///
/// # Errors
///
/// When the archive can't be changed (see [`Error`]) or read, what is to change isn't there, nothing that is to go in
/// could be read, the new archive can't be written, or `cancel` is set. The archive is then as it was.
pub(super) fn change(
    archive: &Path,
    change: &Change,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Changed, super::Error> {
    let paths: &[PathBuf] = match change {
        Change::Put { paths, .. } => paths,
        _ => &[],
    };
    refuse(paths, archive)?;
    // Taken before the archive is read, so that a write by another program meanwhile is found.
    let stamp = Stamp::of(archive).map_err(Failure::from)?;
    let opened = open(archive, cancel)?;
    let mut draft = Draft::new(&opened.entries);
    match change {
        Change::Put { paths, folder, taken } => draft.put(paths, folder, *taken)?,
        Change::Delete(paths) => draft.delete(paths)?,
        Change::Rename { path, name } => draft.rename(path, name)?,
        Change::NewFolder { folder, name } => draft.new_folder(folder, name)?,
    }
    if draft.items.iter().any(|item| !item.dir)
        && opened.password.is_none()
        && opened.entries.iter().any(|entry| entry.attrs & ENCRYPTED != 0)
    {
        // The new files are to be as safe as those that are there.
        return Err(Failure::EncryptedList(into_text(archive)).into());
    }
    let Draft {
        listing,
        mut edits,
        folders,
        items,
        marks: changes,
        replacing,
        mut skipped,
        made,
    } = draft;
    let marks = marks(&opened, archive, &listing, &mut edits, changes, &items, cancel)?;
    let plan = Plan {
        edits,
        folders,
        items,
        marks,
        replacing,
    };
    let bytes = plan.items.iter().map(|item| item.size).sum();
    if plan.changes_nothing() {
        return Ok(Changed { bytes, skipped, made });
    }
    // What is read of the original can pass its length a little, as parts of it are read twice.
    let progress = |done: u64, total: u64| progress(done.min(total), total);
    skipped.extend(match opened.format {
        Format::Zip => write_zip_by(archive, &stamp, &opened, &plan, cancel, &progress),
        Format::SevenZ => write_7z_by(archive, &stamp, &opened, &plan, cancel, &progress),
        Format::Tar(codec) => tar::write_tar_by(archive, &stamp, &opened, codec, &plan, cancel, &progress),
        format => Err(Error::Unsupported(format).into()),
    }?);
    Ok(Changed { bytes, skipped, made })
}

/// Checks that the new archive at `path` lists what `plan` makes of `opened`, and nothing else: every entry that stays
/// as it was under its name, and all that is new but what was `skipped`.
///
/// # Errors
///
/// [`Error::Mismatch`] when it doesn't.
pub(super) fn reads_back(path: &Path, opened: &Open, plan: &Plan, skipped: &[Skipped]) -> Result<(), WriteError> {
    let mismatch = || WriteError::Add(Error::Mismatch);
    let password = opened.password.as_deref();
    let (_, entries, _) =
        guarded(|| Source::open(path, opened.format, &Scan::new(0), password)).map_err(|_| mismatch())?;
    let folded = |path: &str| key_of(&clean_path(path));
    let mut wanted: HashMap<(Key, bool), Vec<Option<u64>>> = HashMap::new();
    for (i, entry) in opened.entries.iter().enumerate() {
        let key = match plan.edit(i) {
            Edit::Drop => continue,
            Edit::Keep => folded(&entry.path),
            Edit::Rename(name) => folded(name),
        };
        wanted.entry((key, entry.dir)).or_default().push(Some(entry.size));
    }
    let left: HashSet<&str> = skipped.iter().map(|left| left.path.as_str()).collect();
    for item in plan
        .items
        .iter()
        .filter(|item| !left.contains(into_text(&item.path).as_str()))
    {
        // How big it was when it was read isn't known here.
        wanted.entry((folded(&item.name), item.dir)).or_default().push(None);
    }
    for folder in &plan.folders {
        wanted.entry((folded(folder), true)).or_default().push(None);
    }
    for (name, bytes) in &plan.marks {
        wanted
            .entry((folded(name), false))
            .or_default()
            .push(Some(bytes.len() as u64));
    }
    for entry in &entries {
        let sizes = wanted.get_mut(&(folded(&entry.path), entry.dir)).ok_or_else(mismatch)?;
        let at = sizes
            .iter()
            .position(|size| size.is_none_or(|size| size == entry.size))
            .ok_or_else(mismatch)?;
        sizes.swap_remove(at);
    }
    if wanted.values().all(Vec::is_empty) {
        Ok(())
    } else {
        Err(mismatch())
    }
}

/// What of `paths` would meet a file of its name in `folder` of the archive at `archive`, for the person to be asked
/// what becomes of those: how many files, and the first few by their path in the archive.
///
/// # Errors
///
/// When the archive can't be changed or read.
pub(super) fn taken_names(archive: &Path, folder: &str, paths: &[PathBuf]) -> Result<Vec<String>, super::Error> {
    let opened = open(archive, &AtomicBool::new(false))?;
    let listing = Listing::new(&opened.entries);
    let there = there(&listing, &vec![Edit::Keep; opened.entries.len()]);
    let folder = clean_path(folder);
    let mut taken = Vec::new();
    for item in items_of(paths).0.iter().filter(|item| !item.dir) {
        let mut parts = folder.clone();
        parts.extend(clean_path(&item.name));
        if matches!(there.get(&key_of(&parts)), Some(There::File(_))) {
            taken.push(parts.join("\\"));
        }
    }
    Ok(taken)
}

#[cfg(test)]
mod tests;
