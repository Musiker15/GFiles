//! Finding by name with Everything. It is asked for the words and the folder alone; what comes is held against the whole
//! query here, by the rules that Glint's own index has.

use super::pipe::{Door, Line};
use super::wire::{Hit, Property};
use super::{Failure, is_loaded, real_path, wanted_door};
use crate::fsx::{Entry, stat};
use crate::host::async_runtime::{block_on, spawn_blocking};
use glint_index::query::{Excludes, NameMatcher, is_hidden};
use glint_model::paths::into_text;
use glint_query::{Filters, Item, Kind, Query, TimeUnit, age_secs, fold, is_path_term, parse, plain_text};
use glint_win::time;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::timeout;

/// How often a search looks whether anybody still waits for it.
const TICK: Duration = Duration::from_millis(30);

/// What Everything answered: the folders that it doesn't know, which others search, and whether it found more than were
/// wanted.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(crate) skipped: Vec<String>,
    pub(crate) limited: bool,
}

/// What is wanted of a search besides the query.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted<'a> {
    /// Hidden items too.
    pub(crate) hidden: bool,
    /// Names or paths to leave out, with all that is in them.
    pub(crate) exclude: &'a [String],
    /// The most results. `None` for all.
    pub(crate) most: Option<usize>,
    /// The best ones, best first, instead of the first ones.
    pub(crate) best: bool,
}

/// How a search asks Everything: [`search`], or what a test puts in its place.
pub(crate) type Search = fn(
    &[String],
    &str,
    Wanted<'_>,
    &AtomicBool,
    &mut dyn FnMut(&[String]),
    &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure>;

/// Searches those of `roots` that Everything knows, while Settings wants it asked. `begin` is told which it doesn't know
/// before the first `push`. `None` when it knows none of them, can't be asked, or can't answer such a query: then nothing
/// was begun.
///
/// # Errors
///
/// When it stops in the middle: what was found until then isn't all there is.
pub(crate) fn search(
    roots: &[String],
    query: &str,
    wanted: Wanted<'_>,
    stop: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure> {
    let Some(door) = wanted_door() else {
        return Ok(None);
    };
    search_behind(&door, roots, query, wanted, stop, begin, push)
}

/// [`search`], with the Everything behind `door`.
///
/// # Errors
///
/// As [`search`].
pub(super) fn search_behind(
    door: &Door,
    roots: &[String],
    query: &str,
    wanted: Wanted<'_>,
    stop: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<Answered>, Failure> {
    // Tags and comments are Glint's own.
    let Some(query) = parse(query).ok().filter(|query| query.filters.marks().is_empty()) else {
        return Ok(None);
    };
    let running = async {
        // Whatever fails before it begins leaves all of it to others.
        let Ok(Some((line, mut known, skipped))) = plan(door, roots).await else {
            return Ok(None);
        };
        begin(&skipped);
        let matcher = NameMatcher::from_terms(query.names.clone());
        // Nothing is on the drives that a path in the query doesn't name.
        known.retain(|root| root.drive().is_none_or(|letter| matcher.wants_drive(letter)));
        if known.is_empty() {
            return Ok(Some(Answered {
                skipped,
                limited: false,
            }));
        }
        let mut sieve = Sieve::new(&known, &query, matcher, wanted, stop);
        let text = asked(&known, &query);
        let limited = sieve.fill(line, &text, push).await?;
        Ok(Some(Answered { skipped, limited }))
    };
    // Whoever stopped it doesn't wait for how it ends.
    block_on(unless(stop, running)).unwrap_or(Ok(None))
}

/// What comes of `work`, or `None` once `stop` is set, which drops it with its line.
async fn unless<A>(stop: &AtomicBool, work: impl Future<Output = A>) -> Option<A> {
    let mut work = pin!(work);
    while !stop.load(Ordering::SeqCst) {
        if let Ok(done) = timeout(TICK, work.as_mut()).await {
            return Some(done);
        }
    }
    None
}

/// A folder to search.
#[derive(Debug)]
struct Root {
    /// As it was given, without a separator behind it.
    given: String,
    /// The path that it really has, which the results begin with, without a separator too.
    real: String,
}

impl Root {
    /// The letter of the drive that it was given on.
    fn drive(&self) -> Option<char> {
        let mut chars = self.given.chars();
        chars
            .next()
            .filter(|letter| letter.is_ascii_alphabetic() && chars.next() == Some(':'))
    }

    /// Whether it leads to somewhere else, so that Everything has other names above what is in it.
    fn is_link(&self) -> bool {
        fold(&self.given) != fold(&self.real)
    }
}

/// A line to Everything, the folders it knows and the ones it doesn't. `None` when it knows none, or still reads its index.
///
/// # Errors
///
/// When it can't be asked.
async fn plan(door: &Door, roots: &[String]) -> Result<Option<(Line, Vec<Root>, Vec<String>)>, Failure> {
    let mut line = door.open().await?;
    if !is_loaded(&mut line).await? {
        return Ok(None);
    }
    let (mut known, mut skipped) = (Vec::new(), Vec::new());
    for root in roots {
        let bare = |path: &str| path.trim_end_matches(['\\', '/']).to_owned();
        // A folder on a server that is off holds this up, and whoever stopped the search doesn't wait for it.
        let asked = root.clone();
        match spawn_blocking(move || real_path(&asked)).await.ok().flatten() {
            Some(real) if line.attributes_of(&real).await?.is_some() => known.push(Root {
                given: bare(root),
                real: bare(&real),
            }),
            _ => skipped.push(root.clone()),
        }
    }
    Ok((!known.is_empty()).then_some((line, known, skipped)))
}

/// The search as Everything reads one: below one of `roots`, and with the letters of each word in it. It finds more than
/// the query wants, never less.
fn asked(roots: &[Root], query: &Query) -> String {
    let quoted = |text: &str| format!("\"{text}\"");
    let below: Vec<String> = roots
        .iter()
        .map(|root| format!("path:{}", quoted(&format!("{}\\", root.real))))
        .collect();
    let mut asked = vec![match below.as_slice() {
        [one] => one.clone(),
        several => format!("<{}>", several.join("|")),
    }];
    match (query.filters.keeps(Kind::File), query.filters.keeps(Kind::Folder)) {
        (true, false) => asked.push("file:".into()),
        (false, true) => asked.push("folder:".into()),
        _ => {}
    }
    let exts = query.filters.exts();
    if !exts.is_empty() && exts.iter().all(|ext| ext.chars().all(|c| c.is_ascii_alphanumeric())) {
        asked.push(format!("ext:{}", exts.join(";")));
    }
    for term in &query.names {
        let is_path = is_path_term(term);
        if is_path && roots.iter().any(Root::is_link) {
            // It may name what Everything has under another name.
            continue;
        }
        let key = if is_path { "path:" } else { "" };
        // `path:` itself and a drive's letter aren't pieces of a path.
        let words = term.rsplit(':').next().unwrap_or(term);
        // Whatever could mean something else to Everything only parts the letters around it.
        for piece in words.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))) {
            if piece.chars().any(char::is_alphanumeric) && !has_odd_i(piece) {
                asked.push(format!("{key}{}", quoted(piece)));
            }
        }
    }
    asked.join(" ")
}

/// Whether `piece` has an i that is the same letter to Glint as another one, which Everything may tell apart: i and ı,
/// I and İ.
fn has_odd_i(piece: &str) -> bool {
    piece.contains(['ı', 'İ', '\u{307}'])
}

/// Holds what comes against the query.
struct Sieve<'a> {
    roots: &'a [Root],
    filters: &'a Filters,
    matcher: NameMatcher,
    /// The word that names are ranked by ([`rank`]).
    word: String,
    excludes: Excludes,
    wanted: Wanted<'a>,
    /// Now, in milliseconds since 1970.
    now: i64,
    /// Whether a folder is hidden or in one that is: the ones asked about so far, by their real paths.
    hidden: HashMap<String, bool>,
    /// Set once nobody waits for it any more.
    stop: &'a AtomicBool,
}

/// A result whose name passed, with its place among the others when the best are wanted.
struct Passed {
    rank: (u32, usize),
    entry: Entry,
    /// What is left to look up on the disk. None once that was done.
    open: Option<Open>,
}

/// What Everything didn't say of a result.
struct Open {
    /// The path of the folder that is searched, and of the one in it that the result is in, without separators at the end.
    real: String,
    above: String,
    /// The size that Everything has, which a folder has only there.
    size: Option<u64>,
    /// Whether it said how big the file is, and when it was changed.
    is_told: bool,
    /// Whether it has the attributes.
    has_attrs: bool,
}

impl<'a> Sieve<'a> {
    fn new(
        roots: &'a [Root],
        query: &'a Query,
        matcher: NameMatcher,
        wanted: Wanted<'a>,
        stop: &'a AtomicBool,
    ) -> Self {
        let word = query.names.first().map(|word| {
            let last = word.rsplit(['\\', '/', ':']).find(|part| !part.is_empty());
            fold(last.unwrap_or(word)).replace(['*', '?', '"'], "")
        });
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Self {
            roots,
            filters: &query.filters,
            matcher,
            word: word.unwrap_or_default(),
            excludes: Excludes::new(wanted.exclude),
            wanted,
            now: i64::try_from(now.as_millis()).unwrap_or(i64::MAX),
            hidden: HashMap::new(),
            stop,
        }
    }

    /// Searches for `text` and pushes what passes. Whether there was more than is wanted.
    ///
    /// # Errors
    ///
    /// When Everything stops in the middle.
    async fn fill(&mut self, mut line: Line, text: &str, push: &mut dyn FnMut(Entry)) -> Result<bool, Failure> {
        let mut properties = vec![Property::Path];
        // What it hasn't in its index it would read from the disk, one file after another, before it answers.
        for property in [Property::Size, Property::Modified, Property::Attributes] {
            if line.has(property).await? {
                properties.push(property);
            }
        }
        let most = self.wanted.most.filter(|&most| most > 0);
        let mut results = line.search(text, properties).await?;
        // Without a limit all of them are shown, so the best needn't be looked for.
        if let Some(most) = most.filter(|_| self.wanted.best) {
            // One more says whether there are more.
            let keep = most.saturating_add(1);
            let mut best = Vec::new();
            while let Some(hits) = results.next().await? {
                best.extend(hits.iter().filter_map(|hit| self.pass(hit)));
                if best.len() / 2 >= keep {
                    self.keep_best(&mut best, keep);
                }
            }
            self.keep_best(&mut best, keep);
            let is_more = best.len() > most;
            best.into_iter().take(most).for_each(|passed| push(passed.entry));
            return Ok(is_more);
        }
        let most = most.unwrap_or(usize::MAX);
        let mut count = 0;
        while let Some(hits) = results.next().await? {
            for hit in hits {
                if self.stop.load(Ordering::SeqCst) {
                    return Ok(false);
                }
                let Some(passed) = self.pass(&hit).and_then(|passed| self.settle(passed)) else {
                    continue;
                };
                if count == most {
                    return Ok(true);
                }
                count += 1;
                push(passed.entry);
            }
        }
        Ok(false)
    }

    /// Keeps the best `keep` of `best`, in order. Only these are looked up on the disk, which takes longer than all the
    /// rest: what turns out to be hidden makes room for the next.
    fn keep_best(&mut self, best: &mut Vec<Passed>, keep: usize) {
        best.sort_by_key(|passed| passed.rank);
        let all = std::mem::take(best);
        for passed in all {
            if best.len() == keep || self.stop.load(Ordering::SeqCst) {
                break;
            }
            best.extend(self.settle(passed));
        }
    }

    /// `hit` as an entry, if it is one: a path below one of the folders, with a name and in a place that the query wants.
    fn pass(&mut self, hit: &Hit) -> Option<Passed> {
        let path = hit.path.to_str().map_or_else(|| into_text(&hit.path), str::to_owned);
        let (root, below) = self
            .roots
            .iter()
            .find_map(|root| Some((root, below(&root.real, &path)?)))?;
        let name = below.rsplit('\\').next()?;
        let folded = (!name.is_ascii()).then(|| fold(name));
        let folded = folded.as_deref().map(str::as_bytes);
        let given = format!("{}\\{below}", root.given);
        let whole = (self.matcher.has_paths() && !given.is_ascii()).then(|| fold(&given));
        let modified = hit.modified.and_then(time::unix_ms);
        let entry = Entry {
            name: Path::new(&hit.path).file_name()?.to_owned(),
            path: Some(match hit.path.to_str() {
                Some(_) => PathBuf::from(&given),
                // It can't be written as text, so its bytes stay as they are.
                None => PathBuf::from(hit.path.clone()),
            }),
            dir: hit.dir,
            size: hit.size.filter(|_| !hit.dir).unwrap_or_default(),
            modified: modified.unwrap_or_default(),
            attrs: hit.attrs.unwrap_or_default(),
            ..Entry::default()
        };
        if !self
            .matcher
            .matches_in(name.as_bytes(), folded, whole.as_deref().unwrap_or(&given).as_bytes())
        {
            return None;
        }
        let above = below.get(..below.len() - name.len())?.trim_end_matches('\\');
        let is_out = self.excludes.name(name.as_bytes(), folded)
            || (self.excludes.has_paths() && self.excludes.path(below))
            || self.is_excluded(above)
            // By its name alone. The rest is looked up later.
            || (!self.wanted.hidden && is_hidden(entry.attrs, name.as_bytes()));
        if is_out {
            return None;
        }
        let rank = (rank(name, &self.word), given.len());
        let open = Open {
            real: root.real.clone(),
            above: above.to_owned(),
            size: hit.size,
            is_told: (hit.size.is_some() || hit.dir) && modified.is_some(),
            has_attrs: hit.attrs.is_some(),
        };
        // What the filters can tell already, they do.
        if open.is_told && !self.fits(&entry, hit.size) {
            return None;
        }
        Some(Passed {
            rank,
            entry,
            open: Some(open),
        })
    }

    /// Whether the query's filters take `entry`, which is as big as `size` says if it is a folder.
    fn fits(&self, entry: &Entry, size: Option<u64>) -> bool {
        let name = into_text(&entry.name);
        let folded = (!name.is_ascii()).then(|| fold(&name));
        self.filters.accepts(Item {
            name: name.as_bytes(),
            folded: folded.as_deref().map(str::as_bytes),
            kind: Kind::of_dir(entry.dir),
            size: if entry.dir { size } else { Some(entry.size) },
            age_secs: age_secs(self.now, entry.modified, TimeUnit::Millis),
        })
    }

    /// `passed` with what Everything didn't say of it read from the disk, unless it turns out to be hidden, or to be
    /// something else than the query wants.
    fn settle(&mut self, mut passed: Passed) -> Option<Passed> {
        let Some(open) = passed.open.take() else {
            return Some(passed);
        };
        let entry = &mut passed.entry;
        if !open.is_told || !open.has_attrs {
            let there = stat(entry.path.as_deref()?)?;
            entry.attrs = there.attrs;
            if !open.is_told {
                (entry.dir, entry.size, entry.modified) = (there.dir, there.size, there.modified);
            }
        }
        let name = entry.name.as_encoded_bytes();
        if !self.wanted.hidden && (is_hidden(entry.attrs, name) || self.is_in_hidden(&open.real, &open.above)) {
            return None;
        }
        (open.is_told || self.fits(&passed.entry, open.size)).then_some(passed)
    }

    /// Whether the folder `above`, or one that it is in, is excluded. The folder that is searched isn't asked about.
    fn is_excluded(&self, above: &str) -> bool {
        folders_of(above).any(|(path, name)| {
            let folded = (!name.is_ascii()).then(|| fold(name));
            self.excludes
                .name(name.as_bytes(), folded.as_deref().map(str::as_bytes))
                || (self.excludes.has_paths() && self.excludes.path(path))
        })
    }

    /// Whether the folder `above` in the one at `real` is hidden, or one that it is in. The folder that is searched isn't
    /// asked about, whatever it is.
    fn is_in_hidden(&mut self, real: &str, above: &str) -> bool {
        let mut is_out = false;
        for (path, name) in folders_of(above) {
            let path = format!("{real}\\{path}");
            if let Some(&known) = self.hidden.get(&path) {
                is_out = known;
                continue;
            }
            is_out = is_out
                || is_hidden(0, name.as_bytes())
                || stat(Path::new(&path)).is_none_or(|there| is_hidden(there.attrs, name.as_bytes()));
            self.hidden.insert(path, is_out);
        }
        is_out
    }
}

/// The folders on the way to `path`, which is one of them, each with its path and its name, the outermost first.
fn folders_of(path: &str) -> impl Iterator<Item = (&str, &str)> {
    let ends = path.match_indices('\\').map(|(at, _)| at).chain([path.len()]);
    ends.filter_map(move |end| {
        let path = path.get(..end).filter(|path| !path.is_empty())?;
        Some((path, path.rsplit('\\').next().unwrap_or(path)))
    })
}

/// What of `path` is below the folder at `real`, if it is: names that Windows allows, one after another.
fn below<'p>(real: &str, path: &'p str) -> Option<&'p str> {
    let (start, rest) = path.split_at_checked(real.len())?;
    let below = rest.strip_prefix('\\').filter(|_| fold(start) == fold(real))?;
    let is_name = |name: &str| {
        !matches!(name, "" | "." | "..")
            && !name.contains(['/', ':', '"', '<', '>', '|', '?', '*'])
            && !name.contains('\0')
    };
    below.split('\\').all(is_name).then_some(below)
}

/// How well `name` fits the typed `word`, as Glint's index has it: 0 when it is the name, or all of it before the last dot,
/// 1 when the name begins with it, 2 when a part of the name does, else 3.
fn rank(name: &str, word: &str) -> u32 {
    let name = fold(name);
    if word.is_empty() || name == word || name.rsplit_once('.').is_some_and(|(stem, _)| stem == word) {
        return 0;
    }
    if name.starts_with(word) {
        return 1;
    }
    let is_part = |(at, _): (usize, &str)| {
        name.get(..at)
            .is_some_and(|before| before.ends_with([' ', '.', '_', '-']))
    };
    if name.match_indices(word).any(is_part) {
        return 2;
    }
    // As the name is without its accents, where it has the word only so.
    let plain = plain_text(&name);
    if name.contains(word) || plain == name {
        3
    } else {
        rank(&plain, &plain_text(word))
    }
}

#[cfg(test)]
mod tests;
