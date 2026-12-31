//! The search inside files. ripgrep reads the text files, with arguments built from what the window asks, and the
//! documents' reader (doctext.rs) reads the documents beside it; the lines of both are the window's in batches. One search
//! runs at a time; starting one stops the one before.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{self, State, Window};
use crate::proc::Slot;
use crate::{AppState, doctext, fsx, proc, said, spawn_named};
use glint_model::cut::Cut;
use glint_model::english;
use glint_model::entries::attr;
use glint_model::merged;
use glint_model::paths::{into_text, server_alone};
use glint_model::store::MatchOptions;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// One line a search inside files found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextMatch {
    /// The file; empty when ripgrep gave its name as bytes.
    pub path: String,
    /// The line's text with its line end, or None when ripgrep gave it as bytes.
    pub text: Option<String>,
    /// The line's number, from 1.
    pub line_number: Option<u64>,
    /// The hits in the line: UTF-8 byte ranges of `text`.
    pub hits: Vec<(usize, usize)>,
    /// Where a document's line is in it ("p. 3", "slide 2", "Sales, row 7"). None shows the line by its number.
    pub label: Option<String>,
}

/// What a search inside files says as it goes, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextSaid {
    /// Lines found.
    Matches(Vec<TextMatch>),
    /// How long the search took, said once it found all it will.
    Took(Duration),
    /// The text files couldn't be searched, in ripgrep's words.
    Error(String),
    /// The search is over.
    Finished,
}

/// A search inside files' news: the search it belongs to, and what it said.
#[derive(Clone, Debug)]
pub struct SearchEvent {
    /// The id the window gave the search when it started it.
    pub id: String,
    /// What the search reported.
    pub said: TextSaid,
}

/// The searches inside files in the order they were asked for: one that took longer to start (its folder on a share slow
/// to answer) mustn't replace a newer one, or start after Stop. Process-wide, as the app runs one at a time.
static TEXT_SEARCH: AtomicU64 = AtomicU64::new(0);

/// Tests that search hold this, since a newer ticket ends the search before it wherever that runs.
#[cfg(test)]
pub(crate) static SEARCH_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A ticket for a search that is asked for now, which makes every older ticket stale. Stop takes one that no search
/// holds.
pub(crate) fn next_ticket() -> u64 {
    TEXT_SEARCH.fetch_add(1, Ordering::SeqCst) + 1
}

/// Whether the search that holds `ticket` is still the one wanted: no newer search, and no Stop, since.
pub(crate) fn text_current(ticket: u64) -> bool {
    TEXT_SEARCH.load(Ordering::SeqCst) == ticket
}

/// Stops ripgrep where it runs in `slot` for a search older than `ticket`. It is left alone once there is a newer ticket,
/// as it may be that search's. The documents' readers look at the ticket of their search themselves.
fn end_older(slot: &Slot, ticket: u64) {
    slot.kill_while(|| text_current(ticket));
}

/// Stops the search that holds `ticket`, unless a newer one, or Stop, did.
fn end(slot: &Slot, ticket: u64) {
    let stop = ticket + 1;
    let ended = TEXT_SEARCH.compare_exchange(ticket, stop, Ordering::SeqCst, Ordering::SeqCst);
    if ended.is_ok() {
        end_older(slot, stop);
    }
}

/// Stops the search inside files, also one that is still starting, and what runs of it in `slot`.
pub(crate) fn end_search(slot: &Slot) {
    end_older(slot, next_ticket());
}

/// Stops the search inside files, also one that is still starting. One asked for after this goes on, however long the end
/// of this one takes.
pub fn cancel_search(state: &State<'_, AppState>) {
    let (slot, ticket) = (state.search.clone(), next_ticket());
    // Ending a process isn't for the UI thread, which asks for this.
    spawn_blocking(move || end_older(&slot, ticket));
}

/// Why a search inside files couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// A newer search, or Stop, came first.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The folder to search isn't there. Holds its path as resolved.
    #[error(
        "{}",
        said(english!("Can't find “{path}”. Check the folder path and try again."), &[("path", .0.as_str())])
    )]
    NotFound(String),
    /// `rg.exe` was found but Windows couldn't start it.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", "ripgrep"), ("error", &.0.to_string())]))]
    StartRipgrep(io::Error),
    /// ripgrep started without a stdout pipe to read.
    #[error("{}", said(english!("Couldn't read what {name} printed."), &[("name", "ripgrep")]))]
    NoStdout,
    /// ripgrep started without a stderr pipe to read. Said as [`SearchError::NoStdout`] is: either way, ripgrep's
    /// output can't be read.
    #[error("{}", said(english!("Couldn't read what {name} printed."), &[("name", "ripgrep")]))]
    NoStderr,
    /// The thread that reads ripgrep's output couldn't be started.
    #[error("{}", said(english!("Windows couldn't start the search's thread: {error}"), &[("error", &.0.to_string())]))]
    Thread(io::Error),
    /// The folder path couldn't be resolved.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// `rg.exe` isn't next to the app.
    #[error(transparent)]
    NoRipgrep(#[from] proc::Missing),
    /// The query isn't a pattern that documents can be searched with.
    #[error(transparent)]
    Pattern(#[from] regex::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The folder a search runs in (absolute, with %VARS% and ~ expanded), once it's known to be
/// there. Looking can take seconds on a sleeping share, so it's never done on the UI thread.
///
/// # Errors
///
/// When `path` can't be resolved or no folder is there ([`SearchError::NotFound`]).
fn text_folder(path: &str) -> Result<String, SearchError> {
    let folder = fsx::normalize_exact(path)?;
    // A server on its own is no folder on a disk: whether it's there shows once it says what it shares (`text_roots`).
    if server_alone(&folder).is_none() && std::fs::metadata(glint_win::text::exact_path(folder.as_ref())).is_err() {
        return Err(SearchError::NotFound(folder));
    }
    Ok(folder)
}

/// `roots` without those that lie in another one, which would be read twice. One that the other would pass over stays, by
/// `skipped`.
fn without_inner(roots: Vec<String>, skipped: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let lower: Vec<PathBuf> = roots.iter().map(|root| PathBuf::from(root.to_lowercase())).collect();
    let is_inner = |at: usize| {
        lower.iter().enumerate().any(|(other, outer)| {
            let same = lower[at] == *outer;
            other != at && lower[at].starts_with(outer) && (!same || other < at) && !skipped(&roots[other], &roots[at])
        })
    };
    let kept: Vec<bool> = (0..roots.len()).map(|at| !is_inner(at)).collect();
    roots
        .into_iter()
        .zip(kept)
        .filter_map(|(root, kept)| kept.then_some(root))
        .collect()
}

/// Whether a search of `outer` passes over `inner` in it: a name between them is excluded, or hidden.
fn skips_below(outer: &Path, inner: &Path, exclusions: &[String]) -> bool {
    let below = |folder: &&Path| folder.components().count() > outer.components().count();
    inner.ancestors().take_while(below).any(|folder| {
        // The roots are text, and so is every part of them.
        let name = folder
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_lowercase();
        name.starts_with('.')
            || exclusions.iter().any(|one| one.to_lowercase() == name)
            || glint_win::files::attributes(folder).is_ok_and(|attributes| attributes & attr::HIDDEN != 0)
    })
}

/// The folders that a search of `path` reads: for a library's file all of the library's that are there.
///
/// # Errors
///
/// When none of the folders is there, or as [`text_roots`].
fn text_scope(path: &str, exclusions: &[String], everything: bool) -> Result<Vec<String>, SearchError> {
    let Some(library) = merged::known(Path::new(path)) else {
        return text_roots(&text_folder(path)?, exclusions, everything);
    };
    let (mut roots, mut away) = (Vec::new(), None);
    for folder in &library.folders {
        match text_folder(&into_text(folder)) {
            Ok(folder) => roots.extend(text_roots(&folder, exclusions, everything)?),
            Err(why) => away = Some(why),
        }
    }
    let roots = without_inner(roots, |outer, inner| {
        !everything && skips_below(Path::new(outer), Path::new(inner), exclusions)
    });
    match away {
        // One on a drive that is away doesn't keep the others from being searched.
        Some(why) if roots.is_empty() => Err(why),
        _ => Ok(roots),
    }
}

/// The folders that a search of `folder` (from [`text_folder`]) reads: itself, or what a server on its own shares, less
/// the hidden shares and the `exclusions` unless `everything` is searched.
///
/// # Errors
///
/// When Windows doesn't sign in to the server or can't list what it shares.
fn text_roots(folder: &str, exclusions: &[String], everything: bool) -> Result<Vec<String>, SearchError> {
    let exclusions = if everything { &[] } else { exclusions };
    let mut roots = Vec::new();
    if let Some(shared) = fsx::shares_at(folder, everything, exclusions) {
        roots.extend(shared?.iter().filter_map(|share| share.path.as_ref()).map(into_text));
    }
    // With no folder, ripgrep would read the one the app runs in. In a server that shares nothing it finds nothing.
    if roots.is_empty() {
        roots.push(folder.to_string());
    }
    Ok(roots)
}

/// A search inside files as the window asks for it. ripgrep's arguments are built here from these, never passed
/// through (a flag like `--pre` would run a program).
#[derive(Debug, Default)]
pub struct TextSearch {
    /// The text to find. It is a regular expression only when `matching.regex` is set, and may span lines.
    pub query: String,
    /// The folder to search, as typed. The search resolves it (`text_folder`).
    pub path: String,
    /// Case, whole-word and regular-expression switches.
    pub matching: MatchOptions,
    /// Whether text files are read.
    pub text: bool,
    /// The documents and pictures that are read, by extension: those of [`doctext::kinds`] that are wanted.
    pub documents: Vec<&'static str>,
    /// Globs of files and folders to leave out. Ignored when `everything` is set.
    pub exclusions: Vec<String>,
    /// Searching again, skipping nothing: hidden files, what .gitignore files list and the exclusions too.
    pub everything: bool,
}

/// The arguments to ripgrep for `search` in `folders` (the search's, already resolved by [`text_folder`]), without the
/// program name. The query follows `--`, so it is never read as a flag.
fn rg_args(search: &TextSearch, folders: &[String]) -> Vec<String> {
    // --no-messages hides per-file errors (e.g. Access Denied); pattern errors still reach stderr.
    // The total result limit is enforced while reading (--max-count is per file).
    // --crlf: $ also ends a line before CRLF, as most files on Windows have them.
    let mut args: Vec<String> = ["--json", "--no-messages", "--crlf"].map(String::from).into();
    args.push(
        if search.matching.case_sensitive {
            "--case-sensitive"
        } else {
            "--smart-case"
        }
        .into(),
    );
    if search.matching.whole_word {
        args.push("--word-regexp".into());
    }
    let mut query = search.query.clone();
    if query.contains('\n') {
        args.extend(["--multiline".into(), "--multiline-dotall".into()]);
        // Textareas normalize to \n but files may use \r\n, so literal searches match both.
        if !search.matching.regex {
            let escaped: String = query
                .chars()
                .flat_map(|c| ".*+?^${}()|[]\\".contains(c).then_some('\\').into_iter().chain([c]))
                .collect();
            query = escaped.replace('\n', "\\r?\\n");
        }
    } else if !search.matching.regex {
        args.push("--fixed-strings".into());
    }
    if search.everything {
        args.extend(["--hidden".into(), "--no-ignore".into()]);
    } else {
        for exclusion in &search.exclusions {
            args.extend(["--glob".into(), format!("!{exclusion}")]);
        }
    }
    // Their own reader says what documents hold, where ripgrep finds words in their bytes. They are a type of files, as a
    // glob to leave out leaves out a folder named like one too.
    if !search.documents.is_empty() {
        let kinds: Vec<String> = search.documents.iter().map(|kind| glob_in_any_case(kind)).collect();
        let kinds = format!("documents:*.{{{}}}", kinds.join(","));
        args.extend(["--type-add".into(), kinds, "--type-not".into(), "documents".into()]);
    }
    // "--" so queries starting with "-" aren't parsed as flags.
    args.extend(["--".into(), query]);
    args.extend(folders.iter().cloned());
    args
}

/// A glob for `word`, which is ASCII, in any case: `[pP][dD][fF]`. ripgrep matches the globs of its types case-sensitively.
fn glob_in_any_case(word: &str) -> String {
    let either = |c: char| format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase());
    word.chars().map(either).collect()
}

/// Starts a search inside files: ripgrep reads the text files and [`doctext`] the documents, at the same time. What they
/// find arrives as [`host::Event::Search`]es: the lines of both, `max_results` of them at most, then how long it took, why
/// ripgrep failed if it did, and the end.
///
/// From this call on, and not only from when its answer is awaited, the search before it isn't wanted, and a newer one or
/// Stop ends this one.
///
/// # Errors
///
/// When the folder isn't there, the query isn't a pattern to search documents with, ripgrep can't be found or started, a
/// newer search (or Stop) came while this one started ([`SearchError::Cancelled`]), or the task fails.
pub fn run_text_search(
    window: Window,
    request: TextSearch,
    search_id: String,
    max_results: Option<usize>,
    state: &State<'_, AppState>,
) -> impl Future<Output = Result<(), SearchError>> + use<> {
    let (slot, ticket) = (state.search.clone(), next_ticket());
    let limit = max_results.filter(|&max| max > 0).unwrap_or(usize::MAX);
    let emit = move |said: TextSaid| {
        window.emit(host::Event::Search(SearchEvent {
            id: search_id.clone(),
            said,
        }));
    };
    let starting = spawn_blocking(move || {
        end_older(&slot, ticket);
        let started = start(request, &slot, ticket, limit, emit);
        if started.is_err() {
            end(&slot, ticket);
        }
        started
    });
    async move { starting.await? }
}

/// Starts what reads the files of `request`, and what says through `emit` which lines they found, `limit` of them at most,
/// and how it ended. The search holds `ticket`, and ripgrep runs in `slot`.
///
/// # Errors
///
/// As [`run_text_search`]. What was started by then still runs.
fn start(
    request: TextSearch,
    slot: &Slot,
    ticket: u64,
    limit: usize,
    emit: impl Fn(TextSaid) + Send + 'static,
) -> Result<(), SearchError> {
    let started = Instant::now();
    let roots = text_scope(&request.path, &request.exclusions, request.everything)?;
    let pattern = (!request.documents.is_empty())
        .then(|| doctext::pattern(&request))
        .transpose()?;
    if !text_current(ticket) {
        return Err(SearchError::Cancelled);
    }
    let (found, lines) = mpsc::sync_channel(READ_AHEAD);
    let (reading, documents) = mpsc::channel();
    let share = pattern.is_some().then(|| Share {
        lines: limit - limit.div_ceil(FOR_DOCUMENTS),
        documents,
    });
    let ripgrep = request
        .text
        .then(|| start_ripgrep(&request, &roots, slot, ticket, found.clone(), share))
        .transpose()?;
    if let Some(pattern) = pattern {
        spawn_named("glint-documents", move || {
            doctext::search(ticket, &roots, &request, &pattern, &found);
            drop(reading);
        })
        .map_err(SearchError::Thread)?;
    }
    let slot = slot.clone();
    spawn_named("glint-search", move || {
        let enough = in_batches(&lines, limit, |lines| emit(TextSaid::Matches(lines)));
        let failure = if enough {
            end(&slot, ticket);
            None
        } else {
            ripgrep.and_then(|ripgrep| ripgrep.join().ok().flatten())
        };
        emit(TextSaid::Took(started.elapsed()));
        if let Some(failure) = failure {
            emit(TextSaid::Error(failure));
        }
        emit(TextSaid::Finished);
    })
    .map_err(SearchError::Thread)?;
    Ok(())
}

/// One line in so many is kept for the documents until all of them are read.
const FOR_DOCUMENTS: usize = 10;

/// What the text files may have of a search's lines while documents are read. ripgrep is faster by far: with a word that
/// is in many lines it had them all before the first document was open.
struct Share {
    /// So many.
    lines: usize,
    /// Closed once the documents are read. Nothing is ever sent.
    documents: mpsc::Receiver<()>,
}

/// How many times lines can be sent before some are taken.
const READ_AHEAD: usize = 64;
/// How many lines are enough to give the window, however soon after the last ones.
const ENOUGH_AT_ONCE: usize = 1000;
/// How long the window is given none after it was given some: each time costs it more, the more there are.
const BETWEEN_BATCHES: Duration = Duration::from_millis(50);

/// Gives the lines that come through `found` to `take`, `limit` of them at most: the first at once, and those that come
/// soon after others together. Whether there were as many as `limit`.
fn in_batches(found: &mpsc::Receiver<Vec<TextMatch>>, limit: usize, take: impl Fn(Vec<TextMatch>)) -> bool {
    let mut left = limit;
    let mut next = Instant::now();
    while let Ok(mut batch) = found.recv() {
        while batch.len() < left.min(ENOUGH_AT_ONCE)
            && let Ok(more) = found.recv_timeout(next.saturating_duration_since(Instant::now()))
        {
            batch.extend(more);
        }
        batch.truncate(left);
        left -= batch.len();
        take(batch);
        if left == 0 {
            return true;
        }
        next = Instant::now() + BETWEEN_BATCHES;
    }
    false
}

/// Starts ripgrep in `slot` for `search`, which holds `ticket`, in the folders `roots`. The lines that match are sent to
/// `found` by a thread that ends with ripgrep, and says why it failed if it did. No more than its `share` are, if it has one,
/// until the documents are read.
///
/// # Errors
///
/// When ripgrep can't be found or started, its output can't be read, or a newer search (or Stop) came
/// ([`SearchError::Cancelled`]).
fn start_ripgrep(
    search: &TextSearch,
    roots: &[String],
    slot: &Slot,
    ticket: u64,
    found: mpsc::SyncSender<Vec<TextMatch>>,
    share: Option<Share>,
) -> Result<JoinHandle<Option<String>>, SearchError> {
    let mut command = proc::tool("rg")?;
    command
        .args(rg_args(search, roots))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_tool(&mut command).map_err(SearchError::StartRipgrep)?;
    let stdout = child.stdout.take().ok_or(SearchError::NoStdout)?;
    let mut stderr = child.stderr.take().ok_or(SearchError::NoStderr)?;
    let pid = slot
        .replace_if(child, || text_current(ticket))
        .ok_or(SearchError::Cancelled)?;

    // Drain stderr on its own thread so a chatty search can never block stdout.
    let errors = spawn_named("glint-search-errors", move || {
        let mut text = String::new();
        fsx::unreported(stderr.read_to_string(&mut text), fsx::Unreported::ChildMessages);
        text
    })
    .map_err(SearchError::Thread)?;
    let slot = slot.clone();
    spawn_named("glint-ripgrep", move || {
        let any = send_matches(BufReader::new(stdout), &found, share);
        let errors = errors.join().unwrap_or_default();
        let _ = slot.finish(pid);
        // Surface real failures (e.g. an invalid regex); per-file errors are silenced by --no-messages.
        let errors = errors.trim();
        (!any && !errors.is_empty()).then(|| errors.to_string())
    })
    .map_err(SearchError::Thread)
}

/// Sends the lines that match to `found` as ripgrep `says` them, those that it says at once together, until it has no more
/// or nobody listens. Those after its `share` wait for the documents. Whether there were any.
fn send_matches(
    mut says: BufReader<impl Read>,
    found: &mpsc::SyncSender<Vec<TextMatch>>,
    mut share: Option<Share>,
) -> bool {
    let mut any = false;
    let mut sent = 0;
    let mut line = Vec::new();
    let mut lines = Vec::new();
    while says.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        lines.extend(rg_match(&line));
        line.clear();
        // The next line isn't there yet, and can be long in coming.
        if !lines.is_empty() && !says.buffer().contains(&b'\n') {
            any = true;
            if let Some(share) = share.take_if(|share| sent + lines.len() > share.lines) {
                let now: Vec<_> = lines.drain(..share.lines - sent).collect();
                if !now.is_empty() && found.send(now).is_err() {
                    break;
                }
                // ripgrep waits too, as nothing is read from it. A stop ends the documents' reader, and so this.
                let _ = share.documents.recv();
            }
            sent += lines.len();
            if found.send(std::mem::take(&mut lines)).is_err() {
                break;
            }
        }
    }
    any
}

/// A match in ripgrep's JSON, as far as it's read.
#[derive(serde::Deserialize)]
struct RgMatch {
    data: RgData,
}

#[derive(serde::Deserialize)]
struct RgData {
    path: Option<RgText>,
    lines: Option<RgText>,
    line_number: Option<u64>,
    #[serde(default)]
    submatches: Vec<RgHit>,
}

/// Text ripgrep gives as `{"text": …}`, or as `{"bytes": …}` when it isn't UTF-8 (then None).
#[derive(serde::Deserialize)]
struct RgText {
    text: Option<String>,
}

#[derive(serde::Deserialize)]
struct RgHit {
    start: u64,
    end: u64,
}

/// The match that one line of ripgrep's JSON says, its text cut around its first hit when it's long. None for the begin,
/// end, context and summary lines, and for anything that isn't ripgrep's JSON.
fn rg_match(line: &[u8]) -> Option<TextMatch> {
    // Told from the others without parsing them: a match starts with its type.
    if !line.starts_with(br#"{"type":"match""#) {
        return None;
    }
    let data = serde_json::from_slice::<RgMatch>(line).ok()?.data;
    let mut found = TextMatch {
        path: data.path.and_then(|p| p.text).unwrap_or_default(),
        text: data.lines.and_then(|l| l.text),
        line_number: data.line_number,
        // Offsets that don't fit are dropped, not guessed.
        hits: data
            .submatches
            .iter()
            .filter_map(|h| Some((usize::try_from(h.start).ok()?, usize::try_from(h.end).ok()?)))
            .collect(),
        label: None,
    };
    cut_long(&mut found);
    Some(found)
}

/// The longest match line sent as ripgrep wrote it. Its JSON printer ignores --max-columns, so a hit in a
/// minified file or a one-line log would carry the whole line, megabytes of it, to the window.
const LONGEST_MATCH_LINE: usize = 4096;
/// A cut line keeps this much before its first hit, and this much after where the hit starts.
const CUT_BEFORE: usize = 200;
const CUT_AFTER: usize = 1000;

/// A match whose line is longer than `LONGEST_MATCH_LINE`, cut to a window around its first hit ("…" marks each
/// cut end), with the hits' offsets moved to match and those outside dropped.
fn cut_long(found: &mut TextMatch) {
    let Some(text) = found.text.as_deref().filter(|text| text.len() > LONGEST_MATCH_LINE) else {
        return;
    };
    let first = found.hits.first().map_or(0, |&(start, _)| start).min(text.len());
    let from = text.floor_char_boundary(first.saturating_sub(CUT_BEFORE));
    let to = text.floor_char_boundary(first.saturating_add(CUT_AFTER));
    let head = if from > 0 { "…" } else { "" };
    let tail = if to < text.len() { "…" } else { "" };
    let shown = format!("{head}{}{tail}", text.cut(from..to));
    found.hits.retain_mut(|(start, end)| {
        if *start < from || *end > to {
            return false;
        }
        (*start, *end) = (*start - from + head.len(), *end - from + head.len());
        true
    });
    found.text = Some(shown);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::block_on;
    use crate::host::{AppHandle, Event, Manager as _};
    use crate::testing::Scratch;
    use std::sync::{MutexGuard, PoisonError};

    /// Holds up the other tests that search until it is dropped.
    fn alone() -> MutexGuard<'static, ()> {
        SEARCH_TEST.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn match_line(text: &str, hits: &[(usize, usize)]) -> String {
        let submatches: Vec<serde_json::Value> = hits
            .iter()
            .map(|(s, e)| serde_json::json!({"match": {"text": text.cut(*s..*e)}, "start": s, "end": e}))
            .collect();
        format!(
            r#"{{"type":"match","data":{}}}"#,
            serde_json::json!({"path": {"text": "C:\\a.min.js"}, "lines": {"text": text}, "line_number": 1, "submatches": submatches})
        )
    }

    #[test]
    fn a_search_ends_only_those_asked_for_before_it() {
        let _alone = alone();
        let slot = Slot::default();
        let (stop, ticket) = (next_ticket(), next_ticket());
        assert!(!text_current(stop) && text_current(ticket));
        // ripgrep waits for what it reads on its standard input until that closes.
        let mut command = proc::tool("rg").unwrap();
        command.arg("never-there").stdin(Stdio::piped()).stdout(Stdio::null());
        let child = proc::spawn_tool(&mut command).unwrap();
        assert!(slot.replace_if(child, || text_current(ticket)).is_some());
        // A stop from before the search, which comes to its process only now.
        end_older(&slot, stop);
        end(&slot, stop);
        let running = || {
            let mut runs = false;
            slot.kill_while(|| {
                runs = true;
                false
            });
            runs
        };
        assert!(running() && text_current(ticket));
        end(&slot, ticket);
        assert!(!running() && !text_current(ticket));
    }

    const FOLDER: &str = r"C:\Work";

    /// A request with nothing but its query set: the text files of the folder it searches, the default switches, no
    /// exclusions.
    fn asked(query: &str) -> TextSearch {
        TextSearch {
            query: query.into(),
            path: FOLDER.into(),
            text: true,
            ..TextSearch::default()
        }
    }

    fn args(search: &TextSearch) -> Vec<String> {
        rg_args(search, &[FOLDER.into()])
    }

    /// The arguments `rg_args` makes: the fixed head, `middle`, then `--`, the pattern and the folder.
    fn expected(middle: &[&str], pattern: &str, folder: &str) -> Vec<String> {
        ["--json", "--no-messages", "--crlf"]
            .into_iter()
            .chain(middle.iter().copied())
            .chain(["--", pattern, folder])
            .map(String::from)
            .collect()
    }

    /// Every argument is the whole vector: the flags the switches choose, the query escaped where it
    /// must be, the exclusions as globs, and the query and folder last, after `--`.
    #[test]
    fn ripgreps_arguments_follow_the_switches_and_the_query_goes_after_a_dash_dash() {
        // A query that starts with a dash would be a flag without the `--`.
        assert_eq!(
            args(&asked("--pre=cmd")),
            expected(&["--smart-case", "--fixed-strings"], "--pre=cmd", FOLDER)
        );
        // Case is smart unless asked for, and a literal is fixed.
        let mut literal = asked("Q3 report");
        literal.matching.case_sensitive = true;
        assert_eq!(
            args(&literal),
            expected(&["--case-sensitive", "--fixed-strings"], "Q3 report", FOLDER)
        );
        // A regex is passed as written, and a whole word asks ripgrep for it.
        let mut regex = asked(r"^fn \w+");
        regex.matching.regex = true;
        assert_eq!(args(&regex), expected(&["--smart-case"], r"^fn \w+", FOLDER));
        let mut whole = asked("cat");
        whole.matching.whole_word = true;
        assert_eq!(
            args(&whole),
            expected(&["--smart-case", "--word-regexp", "--fixed-strings"], "cat", FOLDER)
        );
        // A query over lines is multiline, and a literal one has its regex characters escaped,
        // its newline matching either line end.
        assert_eq!(
            args(&asked("a.b*\nc")),
            expected(
                &["--smart-case", "--multiline", "--multiline-dotall"],
                r"a\.b\*\r?\nc",
                FOLDER
            )
        );
        let mut over_lines = asked("a.*\nb");
        over_lines.matching.regex = true;
        assert_eq!(
            args(&over_lines),
            expected(&["--smart-case", "--multiline", "--multiline-dotall"], "a.*\nb", FOLDER)
        );
        // Exclusions are globs to leave out, unless everything is searched.
        let mut excluded = asked("needle");
        excluded.exclusions = vec!["*.log".into(), "build".into()];
        assert_eq!(
            args(&excluded),
            expected(
                &[
                    "--smart-case",
                    "--fixed-strings",
                    "--glob",
                    "!*.log",
                    "--glob",
                    "!build"
                ],
                "needle",
                FOLDER
            )
        );
        let mut all = asked("needle");
        all.exclusions = vec!["*.log".into()];
        all.everything = true;
        assert_eq!(
            args(&all),
            expected(
                &["--smart-case", "--fixed-strings", "--hidden", "--no-ignore"],
                "needle",
                FOLDER
            )
        );
        // Documents that their own reader reads are left out of what ripgrep does, whatever else is searched.
        all.documents = vec!["pdf", "xls"];
        let documents = "documents:*.{[pP][dD][fF],[xX][lL][sS]}";
        assert_eq!(
            args(&all),
            expected(
                &[
                    "--smart-case",
                    "--fixed-strings",
                    "--hidden",
                    "--no-ignore",
                    "--type-add",
                    documents,
                    "--type-not",
                    "documents"
                ],
                "needle",
                FOLDER
            )
        );
    }

    /// What the search `request` says until it ends, with `limit` lines at most.
    fn heard(request: TextSearch, limit: Option<usize>) -> Vec<TextSaid> {
        heard_until(request, limit, |_| false)
    }

    /// What the search `request` says until it ends. It is stopped once `stops` is true of something it said.
    fn heard_until(request: TextSearch, limit: Option<usize>, stops: impl Fn(&TextSaid) -> bool) -> Vec<TextSaid> {
        let (tell, told) = mpsc::channel();
        let hear = move |event| {
            if let Event::Search(event) = event {
                assert_eq!(event.id, "one");
                let _ = tell.send(event.said);
            }
        };
        let app = AppHandle::new(hear, |task| task(), |_| {});
        app.manage(AppState::default());
        let window = Window::new(app.clone(), "test", 0, || 1.);
        block_on(run_text_search(window, request, "one".into(), limit, &app.state())).unwrap();
        let mut said = Vec::new();
        while said.last() != Some(&TextSaid::Finished) {
            said.push(told.recv_timeout(Duration::from_secs(60)).expect("the search goes on"));
            if said.last().is_some_and(&stops) {
                end_search(&app.state::<AppState>().search);
            }
        }
        said
    }

    /// The lines among what a search `said`, each as its file in `folder` and where it is in that, by name.
    fn lines(said: &[TextSaid], folder: &Scratch) -> Vec<String> {
        let mut lines: Vec<String> = said
            .iter()
            .filter_map(|said| match said {
                TextSaid::Matches(found) => Some(found),
                _ => None,
            })
            .flatten()
            .map(|found| {
                let file = found.path.strip_prefix(&into_text(folder.path())).unwrap();
                let line = found.line_number.unwrap();
                match &found.label {
                    Some(label) => format!("{file}: {label}"),
                    None => format!("{file}: {line}"),
                }
            })
            .collect();
        lines.sort();
        lines
    }

    /// Text files, documents, and a folder that is named like a document. "needle" is in each of them once.
    fn both_kinds(name: &str) -> Scratch {
        let folder = Scratch::new(name);
        let at = |name: &str| folder.path().join(name);
        std::fs::create_dir(at("book.epub")).unwrap();
        std::fs::write(at("book.epub/inside.txt"), "needle").unwrap();
        std::fs::write(at("notes.txt"), "hay\r\nthe needle\r\n").unwrap();
        let letter = "<w:document><w:body><w:p><w:r><w:t>Dear needle</w:t></w:r></w:p></w:body></w:document>";
        doctext::tests::zip(&at("letter.docx"), &[("word/document.xml", letter)]);
        // Its text is in its bytes as well, where ripgrep would find it.
        let paper = doctext::pdf::tests::written(&["hay", "a needle"]);
        std::fs::write(at("paper.PDF"), paper).unwrap();
        folder
    }

    /// Bug (issue #149): with Documents on, only the documents were searched, and nothing said that the text files weren't.
    #[test]
    fn text_files_and_documents_are_searched_together() {
        let _alone = alone();
        let folder = both_kinds("inside-both");
        let search = |text, documents: &[&'static str]| TextSearch {
            path: into_text(folder.path()),
            text,
            documents: documents.to_vec(),
            ..asked("needle")
        };
        let documents = doctext::kinds(false);
        let said = heard(search(true, &documents), None);
        let (in_text, in_documents) = (
            [r"\book.epub\inside.txt: 1", r"\notes.txt: 2"],
            [r"\letter.docx: ¶ 1", r"\paper.PDF: p. 2"],
        );
        assert_eq!(
            lines(&said, &folder),
            [in_text[0], in_documents[0], in_text[1], in_documents[1]]
        );
        assert!(
            matches!(said.as_slice(), [.., TextSaid::Took(_), TextSaid::Finished]),
            "{said:?}"
        );
        // Each of them alone.
        assert_eq!(lines(&heard(search(false, &documents), None), &folder), in_documents);
        assert_eq!(
            lines(&heard(search(false, &["docx"]), None), &folder),
            in_documents[..1]
        );
        let text = lines(&heard(search(true, &[]), None), &folder);
        assert!(
            in_text.iter().all(|line| text.iter().any(|found| found == line)),
            "{text:?}"
        );
    }

    /// A library's file is no folder: both have to be given the folders that it shows.
    #[test]
    fn text_files_and_documents_are_searched_in_all_folders_of_a_library() {
        let _alone = alone();
        let folders = ["inside-library-1", "inside-library-2"].map(both_kinds);
        let file = folders[0].path().join("Both.library-ms");
        // What it shows is remembered below.
        merged::read_with(|_| None);
        merged::remember(
            &file,
            std::sync::Arc::new(merged::Merged {
                name: "Both".into(),
                into: folders[0].path().to_owned(),
                folders: folders.iter().map(|folder| folder.path().to_owned()).collect(),
            }),
        );
        let said = heard(
            TextSearch {
                path: into_text(&file),
                documents: doctext::kinds(false),
                ..asked("needle")
            },
            None,
        );
        let found = said.iter().filter_map(|said| match said {
            TextSaid::Matches(found) => Some(found),
            _ => None,
        });
        let found: Vec<_> = found.flatten().collect();
        for folder in &folders {
            let here = found
                .iter()
                .filter(|line| Path::new(&line.path).starts_with(folder.path()));
            assert_eq!(here.count(), 4, "{found:?}");
        }
        assert_eq!(found.len(), 8);
    }

    /// The limit is on the lines of both together.
    #[test]
    fn a_search_of_both_ends_at_its_limit() {
        let _alone = alone();
        let folder = both_kinds("inside-limit");
        let search = || TextSearch {
            path: into_text(folder.path()),
            documents: doctext::kinds(false),
            ..asked("needle")
        };
        for limit in [1, 3] {
            let said = heard(search(), Some(limit));
            assert_eq!(lines(&said, &folder).len(), limit, "{said:?}");
        }
        assert_eq!(lines(&heard(search(), Some(0)), &folder).len(), 4, "0 is no limit");
    }

    /// ripgrep had found as many lines as were asked for before a document was open.
    #[test]
    fn what_is_in_documents_is_found_beside_a_word_that_is_in_many_lines() {
        let _alone = alone();
        let folder = both_kinds("inside-share");
        std::fs::write(folder.path().join("many.log"), "needle\n".repeat(5000)).unwrap();
        let search = |documents| TextSearch {
            path: into_text(folder.path()),
            documents,
            ..asked("needle")
        };
        for limit in [20, 4000] {
            let said = heard(search(doctext::kinds(false)), Some(limit));
            let lines = lines(&said, &folder);
            assert_eq!(lines.len(), limit, "none of the lines is lost");
            for document in [r"\letter.docx: ¶ 1", r"\paper.PDF: p. 2"] {
                assert!(lines.iter().any(|line| line == document), "{document} with {limit}");
            }
        }
        // All of them, in the end.
        assert_eq!(lines(&heard(search(vec!["docx"]), None), &folder).len(), 5003);
    }

    /// With its share used up, the thread that reads what ripgrep says waits for the documents.
    #[test]
    fn a_search_that_waits_for_the_documents_can_be_stopped() {
        let _alone = alone();
        let folder = both_kinds("inside-stopped");
        std::fs::write(folder.path().join("many.log"), "needle\n".repeat(5000)).unwrap();
        let request = TextSearch {
            path: into_text(folder.path()),
            documents: doctext::kinds(false),
            ..asked("needle")
        };
        let said = heard_until(request, Some(20), |said| matches!(said, TextSaid::Matches(_)));
        assert_eq!(said.last(), Some(&TextSaid::Finished));
        assert!(lines(&said, &folder).len() <= 20);
    }

    /// ripgrep takes no `\n` in an expression. What was found in the documents is still said.
    #[test]
    fn why_the_text_files_couldnt_be_searched_is_said_after_what_the_documents_hold() {
        let _alone = alone();
        let folder = both_kinds("inside-refused");
        let mut search = asked(r"needle|x\n");
        search.matching.regex = true;
        search.path = into_text(folder.path());
        search.documents = vec!["docx"];
        let said = heard(search, None);
        assert_eq!(lines(&said, &folder), [r"\letter.docx: ¶ 1"]);
        let [.., TextSaid::Took(_), TextSaid::Error(why), TextSaid::Finished] = said.as_slice() else {
            panic!("{said:?}");
        };
        assert!(why.contains("not allowed"), "{why}");
    }

    /// Bug: a line found shortly after others was shown once there was another one, or none at all, however long that took.
    #[test]
    fn lines_are_given_in_batches_and_none_waits_for_the_next() {
        let numbered = |lines: std::ops::Range<u64>| {
            let line = |number| TextMatch {
                line_number: Some(number),
                ..TextMatch::default()
            };
            lines.map(line).collect::<Vec<_>>()
        };
        let (found, lines) = mpsc::sync_channel(READ_AHEAD);
        let (take, taken) = mpsc::channel();
        let batches = spawn_named("batches", move || {
            in_batches(&lines, 3, |batch| take.send(batch).unwrap())
        });
        let next = || taken.recv_timeout(Duration::from_secs(10)).expect("they don't wait");
        found.send(numbered(0..1)).unwrap();
        assert_eq!(next(), numbered(0..1));
        found.send(numbered(1..2)).unwrap();
        assert_eq!(next(), numbered(1..2), "nothing came after it");
        // No more than were asked for, and then nobody listens.
        found.send(numbered(2..9)).unwrap();
        assert_eq!(next(), numbered(2..3));
        assert!(batches.unwrap().join().unwrap());
        assert!(found.send(numbered(9..10)).is_err());

        // Those that are there already are given together, but not too many at once.
        let (found, lines) = mpsc::sync_channel(READ_AHEAD);
        for part in 0..4 {
            found.send(numbered(part * 400..(part + 1) * 400)).unwrap();
        }
        drop(found);
        let sizes = std::cell::RefCell::new(Vec::new());
        assert!(!in_batches(&lines, usize::MAX, |batch| sizes
            .borrow_mut()
            .push(batch.len())));
        assert_eq!(sizes.into_inner(), [1200, 400]);
    }

    #[test]
    fn a_server_on_its_own_is_searched_through_what_it_shares() {
        assert_eq!(text_roots(FOLDER, &[], false).unwrap(), [FOLDER]);
        let several = [r"\\nas\films", r"\\nas\music"].map(String::from);
        assert!(rg_args(&asked("needle"), &several).ends_with(&[
            "needle".into(),
            several[0].clone(),
            several[1].clone()
        ]));
        // One that isn't there says so when it's asked what it shares.
        let missing = r"\\no such server.invalid";
        assert_eq!(text_folder(missing).unwrap(), missing);
        assert!(matches!(text_roots(missing, &[], false), Err(SearchError::Fsx(_))));
        // This PC's own shares (where its Server service runs): the administrative ones, which are hidden.
        let local = r"\\localhost";
        let Ok(roots) = text_roots(local, &["C$".into()], true) else {
            return;
        };
        assert!(
            roots.iter().any(|root| root == r"\\localhost\C$"),
            "nothing is left out: {roots:?}"
        );
        let roots = text_roots(local, &[], false).unwrap();
        assert!(
            !roots.iter().any(|root| root.ends_with('$')) && !roots.is_empty(),
            "{roots:?}"
        );
    }

    #[test]
    fn ripgreps_matches_are_read_and_the_rest_is_skipped() {
        for other in [
            r#"{"type":"begin","data":{}}"#,
            r#"{"type":"end","data":{}}"#,
            r#"{"data":{"elapsed_total":{"secs":2,"nanos":0}},"type":"summary"}"#,
            "",
            "not json",
        ] {
            assert_eq!(rg_match(other.as_bytes()), None, "{other}");
        }
        let line = match_line("    the needle is here\n", &[(8, 14)]);
        let found = TextMatch {
            path: "C:\\a.min.js".into(),
            text: Some("    the needle is here\n".into()),
            line_number: Some(1),
            hits: vec![(8, 14)],
            label: None,
        };
        assert_eq!(rg_match(line.as_bytes()), Some(found));
        // A line that isn't text has none, and still counts.
        let bytes = r#"{"type":"match","data":{"path":{"text":"C:\\b.bin"},"lines":{"bytes":"/wA="},"line_number":3,"submatches":[]}}"#;
        let bytes = rg_match(bytes.as_bytes()).unwrap();
        assert_eq!((bytes.text, bytes.line_number), (None, Some(3)));
    }

    #[test]
    fn a_long_match_line_is_cut_around_its_first_hit() {
        let text = format!("{}needle{}é{}", "x".repeat(5000), "y".repeat(500), "z".repeat(5000));
        let at = 5000;
        let far = text.len() - 10;
        let line = match_line(&text, &[(at, at + 6), (far, far + 4)]);
        let found = rg_match(line.as_bytes()).unwrap();
        let shown = found.text.as_deref().unwrap();
        assert!(shown.len() < LONGEST_MATCH_LINE);
        assert!(shown.starts_with('…') && shown.ends_with('…'));
        assert_eq!(found.hits.len(), 1, "a hit outside what's kept is dropped");
        let (start, end) = found.hits[0];
        assert_eq!(shown.cut(start..end), "needle");
        assert_eq!(found.line_number, Some(1));
    }

    #[test]
    fn a_library_is_searched_in_all_its_folders_that_are_there() {
        let dir = std::env::temp_dir().join(format!("glint-text-library-{}", std::process::id()));
        let (one, two) = (dir.join("one"), dir.join("two"));
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        let file = dir.join("Both.library-ms");
        // What it shows is remembered below.
        merged::read_with(|_| None);
        let library = |folders: Vec<PathBuf>| {
            merged::remember(
                &file,
                std::sync::Arc::new(merged::Merged {
                    name: "Both".into(),
                    into: two.clone(),
                    folders,
                }),
            );
        };
        library(vec![one.clone(), dir.join("away"), two.clone()]);
        let roots = text_scope(&into_text(&file), &[], false).unwrap();
        assert_eq!(roots, [into_text(&one), into_text(&two)]);
        library(vec![dir.join("away")]);
        assert!(matches!(
            text_scope(&into_text(&file), &[], false),
            Err(SearchError::NotFound(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_in_another_is_read_once() {
        let of = |roots: &[&str], skipped: bool| {
            without_inner(roots.iter().map(|root| (*root).to_owned()).collect(), |_, _| skipped)
        };
        assert_eq!(
            of(&["D:\\Work", "d:\\work\\2026", "D:\\Workshop"], false),
            ["D:\\Work", "D:\\Workshop"]
        );
        assert_eq!(of(&["D:\\Work\\2026", "D:\\Work"], false), ["D:\\Work"]);
        assert_eq!(of(&["D:\\Work", "D:\\WORK"], false), ["D:\\Work"], "the same one twice");
        assert_eq!(
            of(&["D:\\Work", "D:\\Work\\.notes"], true).len(),
            2,
            "the outer one passes it over"
        );
        let skips = |inner: &str| skips_below(Path::new("D:\\Work"), Path::new(inner), &["Node_Modules".into()]);
        assert!(skips("D:\\Work\\.git\\x") && skips("D:\\Work\\a\\node_modules"));
        assert!(!skips("D:\\Work\\a"));
    }

    /// Why a search inside files failed is said in the interface's language; the path and Windows' words go in as
    /// they are, and a stop keeps its plain word, which the window says in its own.
    #[test]
    fn why_a_search_in_files_failed_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                SearchError::NotFound(r"C:\Gone".into()),
                SearchError::StartRipgrep(io::Error::other("Access is denied.")),
                SearchError::NoStdout,
                SearchError::NoStderr,
                SearchError::Thread(io::Error::other("Not enough memory resources are available.")),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[0].contains(r"“C:\Gone”"), "{}", said[0]);
        assert_eq!(
            speaking(Language::Pseudo, || SearchError::Cancelled.to_string()),
            "cancelled"
        );
    }
}
