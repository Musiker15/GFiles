//! A drive read and followed with nothing but the rights of the account that asks, for an app without the service:
//! its folders are walked by their ids, and the change journal then names the files that changed, though not how they
//! are called. Record numbers and references are NTFS's own, so the rest of the index works as with the $MFT.
//!
//! What it can't have: marks (they'd have to be read from every file), the history of names (the journal keeps those
//! from an ordinary account) and folders the account may not open.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

use crate::refs::{self, Found};
use crate::tree::{Builder, FIRST_USER_RECORD, ROOT, ROOT_SEQ, Rec, RecordState, Tree, make_ref, split_ref};
use crate::usn::{NAME_CHANGES, REASON_FILE_CREATE, REASON_SECURITY_CHANGE};
use crate::win::{self, Handle, os_error};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::os::windows::fs::MetadataExt;
use std::sync::{Mutex, PoisonError};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, SYNCHRONIZE};

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// How many threads list folders. Few, as this runs beside whatever the person does, on a PC that may not be theirs.
const THREADS: usize = 4;

/// How many folders are remembered as open to the account or not, before it starts over.
const REMEMBERED: usize = 1 << 16;

/// What the journal said of a file since its state was read last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Changed {
    /// Its whole file reference: without the sequence number in it, a file can't be opened by its number.
    reference: u64,
    /// The folder the journal had it in.
    parent: u64,
    reasons: u32,
}

/// What following a drive without its volume needs to remember.
#[derive(Default)]
pub(crate) struct Own {
    /// By record number.
    changed: Mutex<HashMap<u32, Changed>>,
    /// Whether the account may list a folder, by its reference.
    open: Mutex<HashMap<u64, bool>>,
}

/// The record number in a file reference, when the index keeps such a record.
fn number(reference: u64) -> Option<u32> {
    u32::try_from(split_ref(reference).0)
        .ok()
        .filter(|&n| n != u32::MAX && (n >= FIRST_USER_RECORD || n == ROOT))
}

/// The 64-bit file reference in an id. NTFS's ids are no longer than that.
fn reference_of(id: u128) -> Option<u64> {
    u64::try_from(id).ok()
}

/// Reads the drive whose root folder is open as `volume`, by walking its folders. `records` is how many records the
/// drive has room for now.
///
/// # Errors
///
/// When the root can't be listed, and `Interrupted` when `progress` said to stop.
pub(crate) fn scan(volume: &Handle, records: usize, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<Tree> {
    let root = refs::id_of(volume)?;
    let mut builder = Builder::new(records);
    let mut add = |found: &[Found]| {
        for f in found {
            add_found(&mut builder, f);
        }
    };
    let (mut all, mut first) = (Vec::new(), Vec::new());
    refs::list_open(volume, root, &mut all, &mut first)?;
    let mut done = all.len() as u64;
    add(&all);
    let threads = std::thread::available_parallelism().map_or(THREADS, |n| n.get().clamp(1, THREADS));
    let walked = refs::each_folder(
        volume,
        root,
        first,
        threads,
        &win::in_background,
        &refs::list,
        &mut |batch| {
            done += batch.len() as u64;
            add(&batch);
            progress(done, 0)
        },
    );
    let Some(unlisted) = walked else {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
    };
    let mut tree = builder.finish();
    tree.left_out = unlisted;
    Ok(tree)
}

/// Adds what a folder's listing said of one item to the index being built.
fn add_found(builder: &mut Builder, f: &Found) {
    let (Some(reference), Some(parent)) = (reference_of(f.id), reference_of(f.parent)) else {
        return;
    };
    let Some(n) = number(reference) else { return };
    let dir = f.attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
    builder.make_room(n);
    builder.record(n, split_ref(reference).1, dir, f.attrs, f.modified);
    if !dir {
        builder.size(n, f.size);
    }
    builder.name(n, parent, &f.name);
}

/// Whether Windows refused to open a file, which says nothing about whether it is still there.
fn is_refused(e: &windows::core::Error) -> bool {
    e.code() == ERROR_ACCESS_DENIED.to_hresult() || e.code() == ERROR_SHARING_VIOLATION.to_hresult()
}

impl Own {
    /// Keeps which files the `page` of the journal is about, for [`state`](Self::state): the index asks by record
    /// number, and a file is opened by its whole reference.
    pub(crate) fn remember(&self, page: &[u8]) {
        let mut changed = self.changed.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((_, records)) = crate::usn::parse_page(page) else {
            return;
        };
        for r in records {
            let mut keep = |reference: u64, parent: u64, reasons: u32| {
                let Some(n) = number(reference) else { return };
                let before = changed.get(&n).filter(|c| c.reference == reference);
                let now = Changed {
                    reference,
                    // A folder that is only named as the one a file is in keeps where it is itself.
                    parent: if parent == 0 {
                        before.map_or(0, |c| c.parent)
                    } else {
                        parent
                    },
                    reasons: reasons | before.map_or(0, |c| c.reasons),
                };
                changed.insert(n, now);
            };
            if r.reason & NAME_CHANGES != 0 {
                keep(r.parent, 0, 0);
            }
            keep(r.file, r.parent, r.reason);
        }
    }

    /// The current state of record `n`, which the journal named. `None` when the file is gone, or in a folder the
    /// account may not list.
    ///
    /// # Errors
    ///
    /// Any error from asking for the file, other than that it is gone.
    pub(crate) fn state(&self, volume: &Handle, n: u32) -> io::Result<Option<RecordState>> {
        let changed = self
            .changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&n)
            .copied();
        match changed {
            Some(changed) => state_of(volume, changed),
            None if n == ROOT => {
                let reference = make_ref(ROOT, ROOT_SEQ);
                let root = Changed {
                    reference,
                    parent: reference,
                    reasons: 0,
                };
                state_of(volume, root)
            }
            None => Err(io::Error::other("the journal didn't say which file it is")),
        }
    }

    /// Whether the account may list the folder `reference`. Only a refusal says no.
    fn is_open(&self, volume: &Handle, reference: u64) -> bool {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(&known) = open.get(&reference) {
            return known;
        }
        let listed = win::open_by_id(volume, u128::from(reference), (FILE_LIST_DIRECTORY | SYNCHRONIZE).0);
        let is = !listed.is_err_and(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult());
        if open.len() >= REMEMBERED {
            open.clear();
        }
        open.insert(reference, is);
        is
    }

    /// What goes into `tree` for `states`, a batch of changes with parents first. A name in a folder that isn't in
    /// the index or that the account may not list is left out, and with its last name the file. A folder that came
    /// into sight with things in it (out of one the account may not list, or by new permissions) is listed, as the
    /// journal has nothing to say about what is in it.
    pub(crate) fn settle(
        &self,
        volume: &Handle,
        states: Vec<(u32, Option<RecordState>)>,
        tree: &Tree,
    ) -> Vec<(u32, Option<RecordState>)> {
        let changed = std::mem::take(&mut *self.changed.lock().unwrap_or_else(PoisonError::into_inner));
        {
            let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
            for c in changed.values().filter(|c| c.reasons & REASON_SECURITY_CHANGE != 0) {
                open.remove(&c.reference);
            }
        }
        let mut batch = Batch {
            own: self,
            volume,
            tree,
            now: HashMap::new(),
            unlisted: VecDeque::new(),
            out: Vec::with_capacity(states.len()),
        };
        for (n, state) in states {
            let reasons = changed.get(&n).map_or(0, |c| c.reasons);
            batch.take(n, state, reasons);
        }
        batch.list_the_new();
        batch.out
    }
}

/// A batch of changes on its way into the index.
struct Batch<'a> {
    own: &'a Own,
    volume: &'a Handle,
    tree: &'a Tree,
    /// Whether each record of the batch is a folder of the index after it.
    now: HashMap<u32, bool>,
    /// Folders whose contents the index doesn't know.
    unlisted: VecDeque<u64>,
    out: Vec<(u32, Option<RecordState>)>,
}

impl Batch<'_> {
    /// Whether the index has the folder `reference` once this batch is in it.
    fn has_folder(&self, reference: u64) -> bool {
        let Some(n) = number(reference) else { return false };
        n == ROOT
            || self
                .now
                .get(&n)
                .copied()
                .unwrap_or_else(|| self.tree.rec(n).is_some_and(|r| r.used() && r.dir()))
    }

    fn take(&mut self, n: u32, state: Option<RecordState>, reasons: u32) {
        let state = state.and_then(|mut state| {
            if n != ROOT {
                state
                    .names
                    .retain(|&(folder, _)| self.has_folder(folder) && self.own.is_open(self.volume, folder));
            }
            (n == ROOT || !state.names.is_empty()).then_some(state)
        });
        self.now.insert(n, state.as_ref().is_some_and(|s| s.dir));
        if let Some(state) = &state
            && state.dir
            && n != ROOT
            // What is put into a folder made since is in the journal itself.
            && reasons & REASON_FILE_CREATE == 0
            && (reasons & REASON_SECURITY_CHANGE != 0
                || !self.tree.rec(n).is_some_and(|r| r.used() && r.seq() == state.seq))
        {
            self.unlisted.push_back(make_ref(n, state.seq));
        }
        self.out.push((n, state));
    }

    /// Lists the folders whose contents the index doesn't know, and those in them.
    fn list_the_new(&mut self) {
        let mut listed = HashSet::new();
        while let Some(folder) = self.unlisted.pop_front() {
            if !listed.insert(folder) || !self.own.is_open(self.volume, folder) {
                continue;
            }
            let mut found = Vec::new();
            // One that can't be listed now is as empty as it is to anyone who opens it.
            let _ = refs::list(self.volume, u128::from(folder), &mut found, &mut Vec::new());
            for reference in found.iter().filter_map(|f| reference_of(f.id)) {
                let Some(n) = number(reference) else { continue };
                if self.now.contains_key(&n) || self.tree.rec(n).is_some_and(Rec::used) {
                    continue;
                }
                let changed = Changed {
                    reference,
                    parent: folder,
                    reasons: 0,
                };
                if let Ok(Some(state)) = state_of(self.volume, changed) {
                    self.take(n, Some(state), 0);
                }
            }
        }
    }
}

/// What the file system says of the file `changed` names now. `None` when it is gone.
///
/// # Errors
///
/// Any error from opening or reading the file, other than that it is gone.
fn state_of(volume: &Handle, changed: Changed) -> io::Result<Option<RecordState>> {
    let (n, seq) = split_ref(changed.reference);
    let file = match win::open_by_id(volume, u128::from(changed.reference), FILE_READ_ATTRIBUTES.0) {
        Ok(file) => file,
        Err(e) if refs::is_gone(&e) => return Ok(None),
        // Its folder says as much of it to whoever may list that.
        Err(e) if is_refused(&e) => return from_its_folder(volume, changed, &e),
        Err(e) => return Err(os_error(e)),
    };
    let metadata = file.metadata()?;
    let attrs = metadata.file_attributes();
    let dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
    let names = if n == u64::from(ROOT) {
        // The root is in no folder.
        Vec::new()
    } else {
        win::names_of(&file)?
    };
    Ok(Some(RecordState {
        seq,
        dir,
        attrs,
        modified: i64::try_from(metadata.last_write_time()).unwrap_or(i64::MAX),
        size: if dir { 0 } else { metadata.file_size() },
        names,
        ..Default::default()
    }))
}

/// The state of a file that `refused` to be opened, from the listing of the folder the journal had it in. A name in
/// another folder isn't seen there.
///
/// # Errors
///
/// `refused` when that folder isn't known or can't be listed either.
fn from_its_folder(
    volume: &Handle,
    changed: Changed,
    refused: &windows::core::Error,
) -> io::Result<Option<RecordState>> {
    let mut found = Vec::new();
    if changed.parent == 0 || refs::list(volume, u128::from(changed.parent), &mut found, &mut Vec::new()).is_err() {
        return Err(os_error(refused.clone()));
    }
    found.retain(|f| f.id == u128::from(changed.reference));
    let Some(one) = found.first() else {
        return Ok(None);
    };
    Ok(Some(RecordState {
        seq: split_ref(changed.reference).1,
        dir: one.attrs & FILE_ATTRIBUTE_DIRECTORY != 0,
        attrs: one.attrs,
        modified: one.modified,
        size: one.size,
        names: found.into_iter().map(|f| (changed.parent, f.name)).collect(),
        ..Default::default()
    }))
}
