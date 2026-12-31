//! The documents' part of a search inside files, from start to finish. They are read by workers or from memory and
//! matched line by line, until all are read, no more lines are wanted, or a newer search or Stop ends it.

use super::Lines;
use super::cache::{cached, key_of, remember};
use super::walk::walk;
use super::worker::{Reader, WorkerError};
use crate::text_search::text_current;
use crate::{TextMatch, TextSearch};
use glint_model::paths::into_text;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The pattern as ripgrep would take it: smart case unless case-sensitive, a literal unless a regular
/// expression, whole words when asked.
///
/// # Errors
///
/// When the query isn't a valid regular expression, or is too large to compile.
pub(crate) fn pattern(search: &TextSearch) -> Result<Regex, regex::Error> {
    let body = if search.matching.regex {
        search.query.clone()
    } else {
        regex::escape(&search.query)
    };
    let body = if search.matching.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    let insensitive = !search.matching.case_sensitive && !search.query.chars().any(char::is_uppercase);
    regex::RegexBuilder::new(&body)
        .case_insensitive(insensitive)
        .size_limit(16 << 20)
        .build()
}

/// A document read, and its lines.
struct Document {
    path: PathBuf,
    lines: Arc<Lines>,
}

/// Documents read ahead of the matcher: each holds up to `MAX_TEXT` (32 MiB), so only a few may wait at once.
const READ_AHEAD: usize = 2;

/// The documents read to the matcher, and the matcher's end: a full channel makes the readers wait instead of
/// reading more documents into memory.
fn documents_channel() -> (mpsc::SyncSender<Document>, mpsc::Receiver<Document>) {
    mpsc::sync_channel(READ_AHEAD)
}

/// How many workers read documents at once.
fn readers() -> usize {
    std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4))
}

/// Reads the documents coming from `queue` (from memory, or with up to four workers), sending each to
/// `found` as it's read, until there are no more or the search that holds `ticket` stops. One that can't be read is
/// passed over.
fn read_all(queue: mpsc::Receiver<PathBuf>, ticket: u64, found: &mpsc::SyncSender<Document>) {
    let queue = Mutex::new(queue);
    let workers = readers();
    let next = || loop {
        let received = queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(Duration::from_millis(100));
        match received {
            Ok(path) => return Some(path),
            Err(RecvTimeoutError::Timeout) if text_current(ticket) => {}
            Err(_) => return None,
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (found, next) = (found.clone(), &next);
            scope.spawn(move || {
                let mut reader: Option<Reader> = None;
                while let Some(path) = next() {
                    if !text_current(ticket) {
                        break;
                    }
                    let key = key_of(&path);
                    if let Some(lines) = key.as_ref().and_then(cached) {
                        let _ = found.send(Document { path, lines });
                        continue;
                    }
                    if reader.is_none() {
                        reader = Reader::start().ok();
                    }
                    let Some(r) = reader.as_mut() else {
                        break;
                    };
                    match r.read(&path, ticket) {
                        Ok(lines) => {
                            let lines = Arc::new(lines);
                            if let Some(key) = key {
                                remember(key, lines.clone());
                            }
                            let _ = found.send(Document { path, lines });
                        }
                        // The worker is gone, or stuck on it: a new one for the next file.
                        Err(WorkerError::Ended) => reader = None,
                        Err(WorkerError::Start(_) | WorkerError::Unread(_)) => {}
                    }
                }
            });
        }
    });
}

/// A line of a document that matched: its number, the place in the document as its label ("p. 3"; none for a
/// plain text file's line, which the window then shows by its number), and the hits, byte ranges of `text`.
pub(super) fn text_match(path: &Path, line: usize, label: &str, text: &str, spans: &[(usize, usize)]) -> TextMatch {
    TextMatch {
        // A match is the window's, which holds its path as text.
        path: into_text(path),
        text: Some(format!("{text}\n")),
        line_number: Some(line as u64),
        hits: spans.to_vec(),
        label: (!label.is_empty()).then(|| label.to_string()),
    }
}

/// The lines of `document` that `pattern` is found in.
fn matching(document: &Document, pattern: &Regex) -> impl Iterator<Item = TextMatch> {
    document.lines.iter().enumerate().filter_map(|(at, (label, text))| {
        let spans: Vec<_> = pattern.find_iter(text).map(|m| (m.start(), m.end())).collect();
        (!spans.is_empty()).then(|| text_match(&document.path, at + 1, label, text, &spans))
    })
}

/// Reads the documents under `roots` that `request` asks for, and sends each line that `pattern` is found in to `found`,
/// until all are read, nobody listens anymore, or the search, which holds `ticket`, stops.
pub(crate) fn search(
    ticket: u64,
    roots: &[String],
    request: &TextSearch,
    pattern: &Regex,
    found: &mpsc::SyncSender<Vec<TextMatch>>,
) {
    let (paths, queue) = mpsc::sync_channel(256);
    let (read, documents) = documents_channel();
    std::thread::scope(|scope| {
        scope.spawn(move || walk(roots, request, ticket, &paths));
        scope.spawn(move || read_all(queue, ticket, &read));
        for document in documents {
            let unheard = |line| found.send(vec![line]).is_err();
            if !text_current(ticket) || matching(&document, pattern).any(unheard) {
                break;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_search::{SEARCH_TEST, next_ticket};

    /// A document whose text is in the cache, so reading it starts no worker.
    fn cached_document(dir: &Path, number: usize) -> PathBuf {
        let path = dir.join(format!("doc{number}.txt"));
        std::fs::write(&path, format!("text {number}")).unwrap();
        remember(
            key_of(&path).unwrap(),
            Arc::new(vec![("line 1".to_string(), format!("text {number}"))]),
        );
        path
    }

    /// A matcher slower than the readers has only `READ_AHEAD` documents waiting: the readers wait on the
    /// channel instead of reading every document into memory (each holds up to 32 MiB).
    #[test]
    fn a_slow_matcher_does_not_let_every_document_wait_in_memory() {
        let _alone = SEARCH_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("glint-doctext-ahead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (paths, queue) = mpsc::sync_channel(64);
        for number in 0..readers() * 4 + 4 {
            paths.send(cached_document(&dir, number)).unwrap();
        }
        drop(paths);
        let (found, documents) = documents_channel();
        let (done, finished) = mpsc::channel();
        let ten = Duration::from_secs(10);
        std::thread::scope(|scope| {
            scope.spawn(move || {
                read_all(queue, next_ticket(), &found);
                let _ = done.send(());
            });
            // A document at a time, as the matcher takes them: the readers keep the channel full.
            for _ in 0..readers() {
                documents.recv_timeout(ten).expect("a document");
            }
            assert!(
                finished.recv_timeout(Duration::from_millis(300)).is_err(),
                "the readers finished with documents still queued: the channel is unbounded"
            );
            drop(documents);
            finished.recv_timeout(ten).expect("the readers end once nothing reads");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Stop, and a newer search, end the documents' part too, however many are left.
    #[test]
    fn a_newer_ticket_ends_the_search_in_documents() {
        const DOCUMENTS: usize = 400;
        let _alone = SEARCH_TEST.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("glint-doctext-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for number in 0..DOCUMENTS {
            cached_document(&dir, number);
        }
        let request = TextSearch {
            documents: vec!["txt"],
            ..TextSearch::default()
        };
        let any = Regex::new("(?s).").unwrap();
        // The first lines are taken, and then nobody waits for the others.
        let (found, lines) = mpsc::sync_channel(0);
        std::thread::scope(|scope| {
            // Should the test fail, nobody waits for a line that isn't taken.
            let lines = lines;
            let (roots, ticket) = ([into_text(&dir)], next_ticket());
            let (request, any) = (&request, &any);
            scope.spawn(move || search(ticket, &roots, request, any, &found));
            let ten = Duration::from_secs(10);
            lines.recv_timeout(ten).expect("a line");
            next_ticket();
            let late = std::iter::from_fn(|| match lines.recv_timeout(ten) {
                Err(RecvTimeoutError::Timeout) => panic!("it goes on without a word"),
                said => said.ok(),
            });
            assert!(late.count() < DOCUMENTS / 4, "it went on");
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
