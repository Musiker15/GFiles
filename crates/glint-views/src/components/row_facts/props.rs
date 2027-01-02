//! What the rows' files say for properties of Windows (`System.Author`), read a few files at a time.
//!
//! Such a value comes out of the file itself, by some program's code, so it can take long. The rows on screen are read
//! first, the newest asked first. A sort or a group by a property needs every row's: that is read behind them, and
//! stops as soon as no tab on screen wants it ([`RowFacts::keep_props`]).

use super::{KEPT_ASKS, RowFacts, Runner, Store};
use crate::components::row_facts::MediaSource;
use crate::kit::prelude::*;
use glint_core::props::Said;
use glint_model::entries::{FileEntry, is_archived, is_closed, is_locked, is_online_only};
use glint_model::props::{PropId, PropValue};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How many files one read is given.
pub(super) const PROPS_BATCH: usize = 100;

/// Whether the file behind `entry` can be asked: one in an archive isn't there, and one that is only online would be
/// fetched for it. One in the Recycle Bin can.
fn can_say(entry: &FileEntry) -> bool {
    !is_archived(entry) && !is_online_only(entry) && !is_closed(entry) && !is_locked(entry)
}

/// What a file said, for one version of it.
struct Read {
    modified: i64,
    /// Every property read, with nothing for one the file lacks.
    said: Vec<(PropId, Option<PropValue>)>,
    /// Those that may say something else by now: they are read again, and shown as they are until then.
    stale: Vec<PropId>,
}

/// What was read in one folder.
#[derive(Default)]
pub(super) struct Kept {
    /// By the path as text, as the rest of what is read for the rows.
    read: HashMap<String, Read>,
    /// Paths in line or being read for the rows on screen.
    asked: HashSet<String>,
    /// The properties read for every entry, or on their way to that.
    whole: Vec<Whole>,
}

/// Properties read for every entry of a folder.
struct Whole {
    props: Vec<PropId>,
    /// How many entries it was asked with: a list that has more since isn't whole.
    count: usize,
    done: bool,
}

impl Kept {
    /// How many files' values are kept.
    pub(super) fn len(&self) -> usize {
        self.read.len()
    }

    /// Every entry's is needed, so nothing is let go.
    pub(super) fn is_whole(&self) -> bool {
        !self.whole.is_empty()
    }

    /// Lets everything go. The rows on screen are asked for again.
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Which of `props` aren't read yet for this version of the file.
    fn missing(&self, path: &str, modified: i64, props: &[PropId]) -> Vec<PropId> {
        let read = self.read.get(path).filter(|read| read.modified == modified);
        let has = |id: &PropId| {
            read.is_some_and(|read| read.said.iter().any(|(known, _)| known == id) && !read.stale.contains(id))
        };
        props.iter().copied().filter(|id| !has(id)).collect()
    }

    fn keep(&mut self, path: String, modified: i64, props: &[PropId], said: Said) {
        let read = self.read.entry(path).or_insert_with(|| Read {
            modified,
            said: Vec::new(),
            stale: Vec::new(),
        });
        if read.modified != modified {
            read.modified = modified;
            read.said.clear();
        }
        read.stale.retain(|id| !props.contains(id));
        for (id, value) in props.iter().zip(said) {
            read.said.retain(|(known, _)| known != id);
            read.said.push((*id, value));
        }
    }
}

/// A file to read.
struct Ask {
    folder: String,
    path: String,
    modified: i64,
    props: Vec<PropId>,
}

/// The rest of a folder to read for every entry.
struct Rest {
    folder: String,
    props: Vec<PropId>,
    /// The paths and versions left, the first last.
    left: Vec<(String, i64)>,
}

impl Rest {
    fn is(&self, folder: &str, props: &[PropId]) -> bool {
        self.folder == folder && self.props == props
    }
}

/// The files in line.
#[derive(Default)]
pub(super) struct Line {
    /// Those of the rows on screen, the newest asked last.
    now: Vec<Ask>,
    whole: Vec<Rest>,
    /// A task is reading.
    reading: bool,
    /// What is being read now, when that is a folder's rest, and what stops it.
    under_way: Option<(String, Vec<PropId>, Arc<AtomicBool>)>,
    /// How often the app's own properties changed, as far as the rows have to ask again.
    own_changed: u64,
    /// How often all of them did at once.
    all_changed: u64,
    /// The paths for which one of them changed since the read under way began.
    meanwhile: HashSet<String>,
}

/// One read to make.
struct Batch {
    asks: Vec<Ask>,
    /// How often all of the app's own properties had changed when it began.
    own: u64,
    /// It is a folder's rest.
    whole: bool,
    stop: Arc<AtomicBool>,
    source: Arc<dyn MediaSource>,
    runner: Runner,
}

impl RowFacts {
    /// Puts the rows on screen in line, for those of `props` that aren't read.
    pub(super) fn ask_props<'a>(
        &mut self,
        folder: &str,
        entries: impl IntoIterator<Item = &'a FileEntry>,
        props: &[PropId],
        cx: &mut Context<Self>,
    ) {
        if props.is_empty() {
            return;
        }
        let kept = &mut Self::store_for(&mut self.stores, &mut self.order, folder).props;
        for entry in entries.into_iter().filter(|entry| can_say(entry)) {
            let Some(path) = entry.path.to_str() else {
                continue;
            };
            if kept.asked.contains(path) {
                continue;
            }
            let missing = kept.missing(path, entry.modified, props);
            if !missing.is_empty() {
                kept.asked.insert(path.to_owned());
                self.props.now.push(Ask {
                    folder: folder.to_owned(),
                    path: path.to_owned(),
                    modified: entry.modified,
                    props: missing,
                });
            }
        }
        // Rows scrolled past long ago: they are asked for again when they are back.
        let over = self.props.now.len().saturating_sub(KEPT_ASKS);
        for ask in self.props.now.drain(..over) {
            if let Some(store) = self.stores.get_mut(&ask.folder) {
                store.props.asked.remove(&ask.path);
            }
        }
        self.read_props(cx);
    }

    /// Reads `props` of every entry of `folder`, for a list sorted or grouped by them. The rows are built again once
    /// all of it is in. Asking again while it is on its way, or read, does nothing.
    pub fn ask_all_props(&mut self, folder: &str, entries: &[FileEntry], props: &[PropId], cx: &mut Context<Self>) {
        let kept = &mut Self::store_for(&mut self.stores, &mut self.order, folder).props;
        let same = |whole: &Whole| whole.props == props;
        if kept
            .whole
            .iter()
            .any(|whole| same(whole) && whole.count == entries.len())
        {
            return;
        }
        kept.whole.retain(|whole| !same(whole));
        self.props.whole.retain(|rest| !rest.is(folder, props));
        let left: Vec<_> = entries
            .iter()
            .rev()
            .filter(|entry| can_say(entry))
            .filter_map(|entry| Some((entry.path.to_str()?, entry.modified)))
            .filter(|(path, modified)| !kept.missing(path, *modified, props).is_empty())
            .map(|(path, modified)| (path.to_owned(), modified))
            .collect();
        kept.whole.push(Whole {
            props: props.to_vec(),
            count: entries.len(),
            done: left.is_empty(),
        });
        if left.is_empty() {
            cx.notify();
            return;
        }
        self.props.whole.push(Rest {
            folder: folder.to_owned(),
            props: props.to_vec(),
            left,
        });
        self.read_props(cx);
    }

    /// Whether every entry of `folder` was read for `props` and that still counts.
    #[must_use]
    pub fn has_all_props(&self, folder: &str, props: &[PropId]) -> bool {
        let whole = self.stores.get(folder).map(|store| &store.props.whole);
        whole.is_some_and(|whole| whole.iter().any(|whole| whole.done && whole.props == props))
    }

    /// `wanted` are the folders on screen whose rows go by properties, and which. What is read for every row of any
    /// other stops.
    pub fn keep_props(&mut self, wanted: &[(String, Vec<PropId>)]) {
        let wants = |folder: &str, props: &[PropId]| wanted.iter().any(|(at, ids)| at == folder && ids == props);
        if let Some((folder, props, stop)) = &self.props.under_way
            && !wants(folder, props)
        {
            stop.store(true, Ordering::Relaxed);
        }
        let stores = &mut self.stores;
        self.props.whole.retain(|rest| {
            let keep = wants(&rest.folder, &rest.props);
            if !keep && let Some(store) = stores.get_mut(&rest.folder) {
                store.props.whole.retain(|whole| whole.props != rest.props);
            }
            keep
        });
    }

    /// The app's own properties (`glint_core::props::also`) say something else by now: they are read again as the rows
    /// ask for them.
    pub fn refresh_own_props(&mut self, cx: &mut Context<Self>) {
        let own = |id: &PropId| glint_core::props::own(*id).is_some();
        for store in self.stores.values_mut() {
            let kept = &mut store.props;
            for read in kept.read.values_mut() {
                read.stale = read.said.iter().map(|(id, _)| *id).filter(own).collect();
            }
            kept.whole.retain(|whole| !whole.props.iter().any(own));
        }
        self.props.whole.retain(|rest| !rest.props.iter().any(own));
        self.props.own_changed += 1;
        self.props.all_changed += 1;
        cx.notify();
    }

    /// What these `paths` say for the app's own property `id`, or all of them, is something else by now: it is read again
    /// as the rows ask for it.
    pub fn refresh_prop(&mut self, id: PropId, only: Option<&HashSet<PathBuf>>, cx: &mut Context<Self>) {
        // True for a row that said it. One may have been told before, and not been read since.
        let outdate = |read: &mut Read| {
            let says = read.said.iter().any(|(known, _)| *known == id);
            if says && !read.stale.contains(&id) {
                read.stale.push(id);
            }
            says
        };
        let paths: Option<Vec<&str>> = only.map(|only| only.iter().filter_map(|path| path.to_str()).collect());
        for store in self.stores.values_mut() {
            let kept = &mut store.props;
            let said = match &paths {
                None => kept.read.values_mut().map(&outdate).filter(|said| *said).count(),
                Some(paths) => {
                    let of = |path: &&&str| kept.read.get_mut(**path).is_some_and(&outdate);
                    paths.iter().filter(of).count()
                }
            };
            if said > 0 {
                kept.whole.retain(|whole| !whole.props.contains(&id));
            }
        }
        match paths {
            None => self.props.all_changed += 1,
            Some(paths) if self.props.reading => {
                self.props.meanwhile.extend(paths.into_iter().map(str::to_owned));
            }
            Some(_) => {}
        }
        self.props.own_changed += 1;
        cx.notify();
    }

    /// How often that happened: rows that were asked for before are asked for again.
    #[must_use]
    pub fn own_props_changed(&self) -> u64 {
        self.props.own_changed
    }

    /// The folder was listed again: it is whole once every version in it is found read.
    pub(super) fn props_listed_again(&mut self, folder: &str) {
        if let Some(store) = self.stores.get_mut(folder) {
            store.props.whole.clear();
        }
        self.props.whole.retain(|rest| rest.folder != folder);
    }

    /// What `entry` says for the property `id`, as read for its version now.
    #[must_use]
    pub fn prop_of(&self, folder: &str, entry: &FileEntry, id: PropId) -> Option<&PropValue> {
        let read = self.stores.get(folder)?.props.read.get(entry.path.to_str()?)?;
        let said = read.said.iter().filter(|_| read.modified == entry.modified);
        said.clone().find(|(known, _)| *known == id)?.1.as_ref()
    }

    /// What `entries` say for `props`, by the path the listing gave. One that says nothing is left out.
    #[must_use]
    pub fn props_among(
        &self,
        folder: &str,
        entries: &[FileEntry],
        props: &[PropId],
    ) -> HashMap<PathBuf, Vec<(PropId, PropValue)>> {
        let said = |entry: &FileEntry| -> Vec<_> {
            let of = |id: &PropId| Some((*id, self.prop_of(folder, entry, *id)?.clone()));
            props.iter().filter_map(of).collect()
        };
        let all = entries.iter().map(|entry| (entry.path.clone(), said(entry)));
        all.filter(|(_, said)| !said.is_empty()).collect()
    }

    /// Starts the task that reads what is in line, unless it runs.
    fn read_props(&mut self, cx: &mut Context<Self>) {
        if self.props.reading || (self.props.now.is_empty() && self.props.whole.is_empty()) {
            return;
        }
        self.props.reading = true;
        cx.spawn(async move |this, cx| {
            // `take_props` says when there is nothing left.
            while let Ok(Some(batch)) = this.update(cx, Self::take_props) {
                let paths = batch.asks.iter().map(|ask| PathBuf::from(&ask.path)).collect();
                let props = batch.asks.first().map(|ask| ask.props.clone()).unwrap_or_default();
                let read = batch.source.props(paths, props, batch.stop.clone());
                let read = batch.runner.run(read).await.unwrap_or_else(|error| {
                    glint_core::crash::note(format_args!(
                        "couldn't read the properties of {} files: {error}",
                        batch.asks.len()
                    ));
                    // They say nothing until they change: whatever failed would fail again.
                    vec![Said::new(); batch.asks.len()]
                });
                if this.update(cx, |this, cx| this.props_arrived(batch, read, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether files are in line or being read. Tests wait for them.
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn reading_props(&self) -> bool {
        self.props.reading
    }

    /// The next files to read: those of the rows on screen, then the rest of a folder. With none, the task is over.
    fn take_props(&mut self, cx: &mut Context<Self>) -> Option<Batch> {
        let line = &mut self.props;
        line.under_way = None;
        line.meanwhile.clear();
        let stop = Arc::new(AtomicBool::new(false));
        let props = line.now.last().map(|ask| ask.props.clone());
        let mut asks = props.map_or_else(Vec::new, |props| {
            let from = line.now.len().saturating_sub(PROPS_BATCH);
            let (same, other): (Vec<Ask>, Vec<Ask>) = line.now.drain(from..).partition(|ask| ask.props == props);
            line.now.extend(other);
            same
        });
        let whole = asks.is_empty();
        while asks.is_empty()
            && let Some(rest) = line.whole.first_mut()
        {
            let kept = self.stores.get_mut(&rest.folder).map(|store| &mut store.props);
            let Some(kept) = kept else {
                line.whole.remove(0);
                continue;
            };
            while asks.len() < PROPS_BATCH
                && let Some((path, modified)) = rest.left.pop()
            {
                // The rows on screen may have been read since.
                if !kept.missing(&path, modified, &rest.props).is_empty() {
                    asks.push(Ask {
                        folder: rest.folder.clone(),
                        path,
                        modified,
                        props: rest.props.clone(),
                    });
                }
            }
            if asks.is_empty() {
                let mine = kept.whole.iter_mut().find(|whole| whole.props == rest.props);
                if let Some(whole) = mine {
                    whole.done = true;
                }
                line.whole.remove(0);
                cx.notify();
            } else {
                line.under_way = Some((rest.folder.clone(), rest.props.clone(), stop.clone()));
            }
        }
        if asks.is_empty() {
            line.reading = false;
            return None;
        }
        Some(Batch {
            asks,
            own: line.all_changed,
            whole,
            stop,
            source: self.source.clone(),
            runner: self.runner,
        })
    }

    /// Keeps what a read brought. Files it didn't get to stay unread.
    fn props_arrived(&mut self, batch: Batch, read: Vec<Said>, cx: &mut Context<Self>) {
        let mut read = read.into_iter();
        let mut changed = false;
        // The app's own changed while they were read: this may be what they said before.
        let late = batch.own != self.props.all_changed;
        let meanwhile = std::mem::take(&mut self.props.meanwhile);
        let own: Vec<PropId> = batch.asks.first().map_or_else(Vec::new, |ask| ask.props.clone());
        let own: Vec<PropId> = own
            .into_iter()
            .filter(|id| glint_core::props::own(*id).is_some())
            .collect();
        let mut again = false;
        for ask in batch.asks {
            let said = read.next();
            let Some(store) = self.stores.get_mut(&ask.folder) else {
                continue;
            };
            if !batch.whole {
                store.props.asked.remove(&ask.path);
            }
            let Some(mut said) = said else { continue };
            said.resize(ask.props.len(), None);
            changed |= said.iter().any(Option::is_some);
            Store::trim(store);
            store.props.keep(ask.path.clone(), ask.modified, &ask.props, said);
            if (late || meanwhile.contains(&ask.path))
                && !own.is_empty()
                && let Some(read) = store.props.read.get_mut(&ask.path)
            {
                again = true;
                read.stale.clone_from(&own);
                // It isn't read for every row, then.
                store
                    .props
                    .whole
                    .retain(|whole| !whole.props.iter().any(|id| own.contains(id)));
            }
        }
        if again {
            self.props.own_changed += 1;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests;
