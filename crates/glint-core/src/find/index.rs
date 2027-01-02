//! The index service's part of a search, and whether the running service reads all of a query.

use super::{Engine, Error, FindEvent, FindOptions, IndexCancel, Out, tell};
use crate::fsx::Entry;
use glint_index::client::{self, PathEvent};
use glint_index::proto::{AwayDrive, HitOf, SearchRequest};
use glint_query::Filters;
use glint_win::volumes::DriveLetters;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};

/// What the index answered: the folders it couldn't (searched with fd instead), whether it stopped at
/// the result limit, and whether these are close matches.
pub(super) struct Answered {
    pub(super) skipped: Vec<String>,
    pub(super) limited: bool,
    pub(super) fuzzy: bool,
}

/// How a search asks the index service: it passes each event of the search for the request to `on` until `on`
/// returns false. [`ask_service`] asks the running service; a test answers in its place.
pub(super) type Ask = fn(&SearchRequest, &IndexCancel, &mut dyn FnMut(PathEvent) -> bool) -> Result<(), client::Error>;

/// Asks the running service.
///
/// # Errors
///
/// As [`client::search_paths_until`].
pub(super) fn ask_service(
    request: &SearchRequest,
    cancel: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    client::search_paths_until(request, cancel, on)
}

/// Asks the index service through `ask`. None when it isn't running, isn't allowed, covers none of `roots` and no drive
/// that isn't connected, or
/// fails before it says which it covers: fd then searches them all.
///
/// # Errors
///
/// [`Error::IndexStopped`] when the service fails once it has taken on some of `roots` (its pipe breaks, it stops
/// answering, or it answers with an error). They are off fd's list by then, so what came is not all there is.
pub(super) fn search_index(
    roots: &[String],
    query: &str,
    options: &FindOptions,
    stop: &AtomicBool,
    ask: Ask,
    cancel: &IndexCancel,
    out: &mut Out<'_>,
) -> Result<Option<Answered>, Error> {
    let request = index_request(roots, query, options, options.index.marks && service_is_current());
    let mut answered = None;
    // Letters of drives that aren't connected and that have another drive here: the service doesn't see the network drives
    // of an account.
    let mut taken: Vec<char> = Vec::new();
    let asked = ask(&request, cancel, &mut |event| {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match event {
            PathEvent::Plan { indexed, skipped, away } => {
                if indexed.is_empty() && away.is_empty() {
                    return false;
                }
                out.started(if skipped.is_empty() {
                    Engine::Index
                } else {
                    Engine::IndexAndFd
                });
                let letters = DriveLetters::now();
                let (theirs, gone): (Vec<_>, Vec<_>) = away
                    .into_iter()
                    .partition(|drive| letter_of(drive).is_none_or(|letter| letters.contains(letter)));
                taken = theirs.iter().filter_map(letter_of).collect();
                out.away = gone;
                answered = Some(Answered {
                    skipped,
                    limited: false,
                    fuzzy: false,
                });
            }
            PathEvent::Hits(mut hits) => {
                if !taken.is_empty() {
                    hits.retain(|hit| !drive_letter(&hit.path).is_some_and(|letter| taken.contains(&letter)));
                }
                add_hits(hits, out);
            }
            PathEvent::Done { limited, fuzzy, .. } => {
                if let Some(answered) = answered.as_mut() {
                    (answered.limited, answered.fuzzy) = (limited, fuzzy);
                }
            }
        }
        true
    });
    match asked {
        // A search that was stopped ends quietly.
        Err(e) if answered.is_some() && !stop.load(Ordering::SeqCst) => Err(Error::IndexStopped(e)),
        // A failure before the plan leaves everything to fd.
        _ => Ok(answered),
    }
}

/// The request for the index. `marks` is whether the service is known to read it.
pub(super) fn index_request(roots: &[String], query: &str, options: &FindOptions, marks: bool) -> SearchRequest {
    SearchRequest {
        query: query.to_string(),
        roots: roots.to_vec(),
        hidden: options.hidden,
        exclude: options.exclude.clone(),
        max_results: options.max_results,
        matching: glint_index::proto::SearchMatching {
            fuzzy: options.index.fuzzy,
            rank: options.index.rank,
        },
        answer: glint_index::proto::SearchAnswer {
            marks,
            count_only: false,
            away: options.away,
        },
    }
}

/// The letter that a drive which isn't connected had.
fn letter_of(drive: &AwayDrive) -> Option<char> {
    drive.volume.chars().next()
}

/// The letter of the drive that `path` is on, as a capital.
fn drive_letter(path: &Path) -> Option<char> {
    match path.components().next()? {
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(char::from(letter).to_ascii_uppercase()),
            _ => None,
        },
        _ => None,
    }
}

/// A batch of the index's hits becomes entries; the ones found by a comment or a tag are told as `Marked`, and the drives
/// that aren't connected as `Away` before the first of each.
pub(super) fn add_hits(hits: Vec<HitOf<PathBuf>>, out: &mut Out<'_>) {
    for hit in hits {
        if !out.away.is_empty()
            && let Some(letter) = drive_letter(&hit.path)
            && let Some(at) = out.away.iter().position(|drive| letter_of(drive) == Some(letter))
        {
            let drive = out.away.remove(at);
            tell(out.channel, FindEvent::Away(vec![drive]));
        }
        let by = hit.by;
        out.push_hit(Entry::from(hit), by);
    }
}

/// Whether the running service is this app's version or a newer one, so that it reads every filter this app knows:
/// what the service is asked for is only ever added to (`proto`), and the installed Glint beside a portable one is
/// often newer. Asked before every search with a filter or a path (as each key is typed), and the service counts
/// every record to answer, so the answer is kept a minute; a service that didn't answer is asked again next time.
pub(crate) fn service_is_current() -> bool {
    // Process-wide because one service answers for every search, and the answer is kept for `KNOWN_FOR`.
    static KNOWN: std::sync::Mutex<Option<(bool, std::time::Instant)>> = std::sync::Mutex::new(None);
    const KNOWN_FOR: std::time::Duration = std::time::Duration::from_secs(60);
    if let Some((current, at)) = *KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
        && at.elapsed() < KNOWN_FOR
    {
        return current;
    }
    let Ok(status) = client::status() else {
        return false;
    };
    let current = reads_all_of(&status.version, glint_index::VERSION);
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some((current, std::time::Instant::now()));
    current
}

/// Whether a service of the version `service` reads everything an app of the version `app` asks.
pub(super) fn reads_all_of(service: &str, app: &str) -> bool {
    service == app || crate::index::newer(service, app)
}

/// Whether the running service reads all of a query: an older one reads ext: and the like, and paths
/// (src\lib, path:docs), as part of a name and finds nothing, so fd answers those until it's updated.
/// Asking it can wait on its pipe.
pub(crate) fn service_reads(terms: &[String], filters: &Filters) -> bool {
    any_service_reads(terms, filters) || service_is_current()
}

/// A query of names alone, which every version of the service reads.
pub(super) fn any_service_reads(terms: &[String], filters: &Filters) -> bool {
    filters.is_empty() && !terms.iter().any(|t| glint_query::is_path_term(t))
}
