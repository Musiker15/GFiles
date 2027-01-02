#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::fd::{fd_args, matching, openable, search_fd};
use super::index::{Answered, Ask, add_hits, any_service_reads, index_request, reads_all_of, search_index};
use super::*;
use glint_index::client::{self, PathEvent};
use glint_index::proto::{HitOf, SearchRequest};
use glint_model::marks::{Line, Marks};
use glint_model::paths::{into_text, path_key};
use glint_win::volumes::DriveLetters;
use std::path::{Path, PathBuf};
use std::thread;

fn options() -> FindOptions {
    FindOptions {
        away: false,
        hidden: false,
        respect_ignore: false,
        exclude: vec!["node_modules".into(), " ".into()],
        max_results: Some(100),
        index: IndexOptions::default(),
    }
}

/// The regular expression for the letters `word` with any accent.
fn any_accent(word: &str) -> String {
    word.chars().filter_map(glint_query::letter_pattern).collect()
}

#[test]
fn builds_a_regular_expression_for_each_term() {
    let roots = vec![r"C:\Users".to_string()];
    let args = fd_args("budget 2026", &roots, &options()).unwrap().unwrap();
    assert!(args.contains(&"--no-ignore".into()));
    assert!(args.contains(&"--exclude=node_modules".into()));
    assert!(args.contains(&"--max-results=100".into()));
    assert!(args.ends_with(&[
        "--and=2026".into(),
        "--".into(),
        any_accent("budget"),
        r"C:\Users".into()
    ]));

    let args = fd_args("*.pdf -draft", &roots, &options()).unwrap().unwrap();
    let whole = format!(r"^.*\.{}$", any_accent("pdf"));
    assert!(args.ends_with(&[
        format!(r"--and=\-{}", any_accent("draft")),
        "--".into(),
        whole,
        r"C:\Users".into()
    ]));
    assert!(matches!(fd_args("  ", &roots, &options()), Err(Error::NoQuery)));

    let args = fd_args("ext:pdf size:>1kb dm:7d", &roots, &options()).unwrap().unwrap();
    for flag in [
        "--extension=pdf",
        "--size=+1025b",
        "--changed-within=604800s",
        "--type=file",
    ] {
        assert!(args.contains(&flag.into()), "{flag}");
    }
    assert!(args.ends_with(&["--".into(), ".".into(), r"C:\Users".into()]));
    assert!(
        fd_args("report folder: dm:>1y", &roots, &options())
            .unwrap()
            .unwrap()
            .contains(&"--type=directory".into())
    );
    assert!(matches!(
        fd_args("size:huge", &roots, &options()),
        Err(Error::Query(QueryError::Size(_)))
    ));
    // fd would find files for these, as its --size keeps files.
    for nothing in ["folder: size:>1kb", "report folder: size:<1mb"] {
        assert!(matches!(fd_args(nothing, &roots, &options()), Ok(None)), "{nothing}");
    }

    // A path term matches the full path, and the names in its last part, by regular expressions.
    let args = fd_args("src/lib util *.ts", &roots, &options()).unwrap().unwrap();
    assert!(
        args.contains(&"--full-path".into())
            && !args.contains(&"--glob".into())
            && !args.contains(&"--fixed-strings".into())
    );
    assert!(args.ends_with(&[
        format!(r"--and={}[^\\/]*$", any_accent("util")),
        format!(r"--and=(?:^|[\\/])[^\\/]*\.{}$", any_accent("ts")),
        "--".into(),
        format!(r"{}\\{}", any_accent("src"), any_accent("lib")),
        r"C:\Users".into()
    ]));
    assert!(
        fd_args(r"path:docs\*.md", &roots, &options())
            .unwrap()
            .unwrap()
            .ends_with(&[
                "--".into(),
                format!(r"{}\\.*\.{}", any_accent("docs"), any_accent("md")),
                r"C:\Users".into()
            ])
    );
}

/// A folder that a server shares, as the server's list gives it to a search.
fn share(name: &str) -> Entry {
    Entry {
        name: name.into(),
        path: Some(Path::new(r"\\nas").join(name)),
        dir: true,
        ..Entry::default()
    }
}

#[test]
fn a_servers_shares_are_found_by_name_as_the_folders_they_are() {
    let found = |query: &str| -> Vec<String> {
        let shares = ["films", "Music", "Photos 2026", "Übungen"].map(share).into();
        let found = matching(shares, query).unwrap();
        found.into_iter().map(|share| into_text(share.name)).collect()
    };
    assert_eq!(found("film"), ["films"]);
    assert_eq!(found("*s"), ["films"]);
    assert_eq!(found("photos 26"), ["Photos 2026"]);
    assert_eq!(found("übung"), ["Übungen"]);
    assert_eq!(found(r"nas\mus"), ["Music"], "by its path");
    assert_eq!(found("folder: u"), ["Music", "Übungen"]);
    // A share is no file, and its server tells neither how big it is nor when it changed.
    for query in [
        "file: films",
        "ext:mkv films",
        "size:>1kb",
        "dm:7d films",
        "dm:>1y films",
    ] {
        assert!(found(query).is_empty(), "{query}: {:?}", found(query));
    }
}

#[test]
fn a_search_in_a_server_goes_through_what_it_shares() {
    let mut options = options();
    let folder = r"C:\Work".to_string();
    let (roots, found) = openable(vec![folder.clone()], "c$", &options).unwrap();
    assert_eq!((roots, found.len()), (vec![folder.clone()], 0));
    let missing = openable(vec![r"\\no such server.invalid".into()], "c$", &options);
    assert!(matches!(missing, Err(Error::Shares(_))), "{missing:?}");
    // This PC's own shares (where its Server service runs): the administrative ones, which are hidden.
    let local = || vec![r"\\localhost".to_string(), folder.clone()];
    options.hidden = true;
    let Ok((roots, found)) = openable(local(), "c$", &options) else {
        return;
    };
    let drive = r"\\localhost\C$";
    assert!(roots.iter().any(|root| root == drive), "{roots:?}");
    assert_eq!(roots.last(), Some(&folder));
    assert!(
        found
            .iter()
            .any(|share| share.path.as_deref() == Some(Path::new(drive))),
        "{found:?}"
    );
    options.exclude = vec!["c$".into()];
    let (roots, found) = openable(local(), "c$", &options).unwrap();
    assert!(!roots.iter().any(|root| root == drive), "excluded: {roots:?}");
    assert!(found.is_empty(), "{found:?}");
    (options.hidden, options.exclude) = (false, Vec::new());
    let (roots, _) = openable(local(), "c$", &options).unwrap();
    assert!(!roots.iter().any(|root| root == drive), "hidden: {roots:?}");
}

#[test]
fn an_age_becomes_fds_bounds_which_leave_their_edge_out() {
    let roots = vec![r"C:\Users".to_string()];
    let has = |query: &str, flag: &str| {
        fd_args(query, &roots, &options())
            .unwrap()
            .unwrap()
            .contains(&flag.into())
    };
    assert!(has("dm:7d", "--changed-within=604800s") && has("dm:<=7d", "--changed-within=604801s"));
    assert!(has("dm:>7d", "--changed-before=604800s") && has("dm:>=7d", "--changed-before=604799s"));
    assert!(has("dm:>=0h", "--changed-before=0s"));
}

#[test]
fn an_older_service_is_asked_only_for_names() {
    let reads = |query: &str| {
        let Query { names: terms, filters } = parse(query).unwrap();
        any_service_reads(&terms, &filters)
    };
    assert!(reads("budget 2026") && reads("*.pdf -draft"));
    for query in [
        "ext:pdf",
        "report folder:",
        r"src\lib main",
        "src/lib",
        "path:docs",
        r"D:\photos",
    ] {
        assert!(!reads(query), "{query}");
    }
}

#[test]
fn a_service_of_this_version_or_a_newer_one_is_asked_for_everything() {
    assert!(reads_all_of("0.27.0", "0.27.0") && reads_all_of("0.30.0", "0.27.0"));
    // A build from the repository beside a service of its own version.
    assert!(reads_all_of("0.27.0-dev", "0.27.0-dev"));
    assert!(!reads_all_of("0.26.0", "0.27.0") && !reads_all_of("", "0.27.0"));
}

#[test]
fn a_new_search_stops_only_the_last_one_in_its_tab() {
    let finds = Finds::default();
    let stopped = |run: &Run| run.stop.load(Ordering::SeqCst);
    let first = finds.start("left");
    let other = finds.start("right");
    let second = finds.start("left");
    assert!(stopped(&first) && !stopped(&second) && !stopped(&other));

    // A search that ended by itself is forgotten, but never one that replaced it.
    finds.finished("left", &first);
    finds.stop("left");
    assert!(stopped(&second) && !stopped(&other));
    finds.finished("right", &other);
    assert!(finds.lock().is_empty());
    finds.stop("right");
    assert!(!stopped(&other));
}

fn line(path: &str, label: &str) -> Line {
    Line {
        name: path.into(),
        marks: Marks {
            label: Some(label.into()),
            ..Marks::default()
        },
        ..Line::default()
    }
}

#[test]
fn a_querys_marks_terms_are_taken_out_of_what_fd_is_asked_and_kept_as_the_filter() {
    let (fd, wanted) = fd_side("report label:red !tag:old");
    assert_eq!(fd, "report");
    let (expected, _) = Wanted::parse(&glint_model::entries::terms("label:red !tag:old"));
    assert_eq!(wanted, expected);
    assert!(!wanted.is_empty());
    // Marks terms alone leave fd every name; a query without any is as typed.
    assert_eq!(fd_side("has:comment").0, "*");
    let (plain, none) = fd_side("report 2026");
    assert_eq!((plain.as_str(), none.is_empty()), ("report 2026", true));
    assert!(fd_args(&fd, &["C:\\".to_string()], &options()).is_ok());
}

#[test]
fn a_marks_term_folds_as_the_index_folds_it() {
    // Folded with the rest of the query, the Σ before the quote would become a final sigma (ς).
    let (_, wanted) = fd_side("label:ΑΣ\"Β\"");
    let labeled = |label: &str| Marks {
        label: Some(label.into()),
        ..Marks::default()
    };
    assert!(wanted.accepts(&labeled("ΑΣΒ")) && wanted.accepts(&labeled("ασβ")));
}

#[test]
fn the_request_says_marks_only_when_asked_to() {
    let roots = vec![r"C:\".to_string()];
    let plain = index_request(&roots, "lacp", &options(), false);
    assert!(!plain.answer.marks);
    assert_eq!(
        (
            plain.query.as_str(),
            plain.matching.fuzzy,
            plain.matching.rank,
            plain.max_results
        ),
        ("lacp", false, false, Some(100))
    );
    assert!(index_request(&roots, "lacp", &options(), true).answer.marks);
}

/// A channel, and what it was sent since the last time it was asked.
fn listener() -> (Channel<FindEvent>, impl Fn() -> Vec<FindEvent>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = events.clone();
    let channel = Channel::new(move |event| {
        seen.lock().unwrap_or_else(PoisonError::into_inner).push(event);
        Ok(())
    });
    (channel, move || {
        std::mem::take(&mut *events.lock().unwrap_or_else(PoisonError::into_inner))
    })
}

fn sent(hits: Vec<HitOf<PathBuf>>) -> Vec<FindEvent> {
    let (channel, events) = listener();
    let mut out = Out::new(&channel, None);
    add_hits(hits, &mut out);
    out.flush();
    events()
}

#[test]
fn a_search_that_panics_is_stopped_and_says_it_failed() {
    let (channel, events) = listener();
    let run = Run::default();
    run_search(&run, &channel, || panic!("on purpose"));
    let events = events();
    assert!(
        matches!(events.as_slice(), [FindEvent::Error(Error::Panicked)]),
        "{events:?}"
    );
    assert!(run.stop.load(Ordering::SeqCst));

    // One that ends by itself is left alone.
    let (channel, events) = listener();
    let run = Run::default();
    run_search(&run, &channel, || {});
    assert!(events().is_empty() && !run.stop.load(Ordering::SeqCst));
}

/// What a search sent, once it has sent `Finished` (it runs on a thread of its own).
fn when_finished(events: &impl Fn() -> Vec<FindEvent>) -> Vec<FindEvent> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut sent = Vec::new();
    loop {
        sent.extend(events());
        if matches!(sent.last(), Some(FindEvent::Finished { .. })) {
            return sent;
        }
        assert!(Instant::now() < deadline, "the search didn't finish: {sent:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_search_in_an_archive_sends_what_matches_and_how_it_ended() {
    use crate::host::Manager;
    use std::io::Write;
    let dir = std::env::temp_dir().join(format!("glint-find-archive-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let archive = dir.join("files.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    for name in ["docs/report.txt", "docs/notes.md", "old/report-2019.txt"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"x").unwrap();
    }
    zip.finish().unwrap();
    let app = crate::host::AppHandle::new(|_| {}, |task| task(), |_| {});
    app.manage(AppState::default());
    let root = archive.to_string_lossy().into_owned();
    let search = |query: &str, max_results| {
        let (channel, events) = listener();
        let options = FindOptions {
            away: false,
            max_results,
            ..options()
        };
        find_files(
            &app.state(),
            vec![root.clone()],
            query.into(),
            options,
            channel,
            "archive".into(),
        )
        .map(|()| when_finished(&events))
    };

    let events = search("report", Some(100)).unwrap();
    let mut found: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            FindEvent::Found(batch) => Some(batch),
            _ => None,
        })
        .flatten()
        .filter_map(|entry| Some(entry.path.as_ref()?.to_string_lossy().into_owned()))
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            format!("{root}\\docs\\report.txt"),
            format!("{root}\\old\\report-2019.txt")
        ]
    );
    assert!(
        events.iter().any(|event| matches!(
            event,
            FindEvent::Started {
                engine: Engine::Archive("zip")
            }
        )),
        "{events:?}"
    );
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 2,
                limited: false,
                fuzzy: false,
                ..
            })
        ),
        "{events:?}"
    );
    // The limit stops the search, which says so.
    let events = search("report", Some(1)).unwrap();
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 1,
                limited: true,
                ..
            })
        ),
        "{events:?}"
    );
    // A query with nothing to look for is refused before a search starts.
    assert!(matches!(search("  ", Some(100)), Err(Error::NoQuery)));
    // Photo filters read files on disk, so the search fails, and nothing follows.
    let (channel, events) = listener();
    let mut photos = Search::new(vec![root.clone()], "report width:>100".into(), options()).unwrap();
    photos.reads = |_, _| true;
    photos.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(events.as_slice(), [FindEvent::Error(Error::PropsInArchive)]),
        "{events:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn four_checkers_that_panic_stop_the_search_and_leave_nothing_waiting() {
    let (to_check, checks) = mpsc::sync_channel::<(Entry, bool)>(1024);
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        let checks = Mutex::new(checks);
        let (held, seen, marked) = (AtomicUsize::new(0), Mutex::new(HashSet::new()), None);
        let no_filters = PropFilters::new(Vec::new());
        let run = Run::default();
        // Whatever a checker sends panics, so each of the four is gone with its first batch: after 10,000 entries
        // at the latest, and more than four times that are found.
        let channel = Channel::new(|_| panic!("on purpose"));
        let searched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            thread::scope(|scope| {
                for _ in 0..4 {
                    let checker = Checker {
                        checks: &checks,
                        held: &held,
                        props: &no_filters,
                        marked: &marked,
                        seen: &seen,
                        stop: &run.stop,
                        slot: &run.fd,
                        index_cancel: &run.index,
                        wanted: None,
                        marks_only: false,
                    };
                    let channel = channel.clone();
                    scope.spawn(move || checker.run(&channel));
                }
                let mut out = Out::new(&channel, Some(to_check));
                for _ in 0..50_000 {
                    out.push(Entry {
                        name: "b.txt".into(),
                        path: Some(r"C:\a\b.txt".into()),
                        size: 1,
                        ..Entry::default()
                    });
                }
            });
        }));
        let _ = done.send((searched.is_err(), run.stop.load(Ordering::SeqCst)));
    });
    let (panicked, stopped) = ended
        .recv_timeout(Duration::from_secs(30))
        .expect("what finds isn't left waiting for the checkers");
    assert!(panicked, "the panic reaches the search's thread");
    assert!(stopped, "and the search is stopped");
}

fn hit(path: &str, by: u8) -> HitOf<PathBuf> {
    HitOf {
        path: path.into(),
        dir: false,
        size: 1,
        modified: 0,
        attrs: 0,
        by,
    }
}

/// Stands in for a service whose pipe breaks after its plan and a first batch: it takes on the first root and leaves
/// the rest to fd.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_after_its_plan(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    let (indexed, skipped) = request.roots.split_at(1);
    on(PathEvent::Plan {
        indexed: indexed.to_vec(),
        skipped: skipped.to_vec(),
        away: Vec::new(),
    });
    on(PathEvent::Hits(vec![hit(&format!(r"{}\report.txt", indexed[0]), 0)]));
    Err(client::Error::Io(io::ErrorKind::BrokenPipe.into()))
}

/// Stands in for a service whose pipe breaks before it answers, as an older one's does at a request it doesn't know.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_before_its_plan(
    _: &SearchRequest,
    _: &IndexCancel,
    _: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    Err(client::Error::Io(io::ErrorKind::BrokenPipe.into()))
}

/// What stops the search that [`breaks_once_stopped`] answers.
static STOPPED_AFTER_THE_PLAN: AtomicBool = AtomicBool::new(false);

/// Stands in for a service whose pipe breaks after its plan, once the search was stopped.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_once_stopped(
    request: &SearchRequest,
    cancel: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    on(PathEvent::Plan {
        indexed: request.roots.clone(),
        skipped: Vec::new(),
        away: Vec::new(),
    });
    STOPPED_AFTER_THE_PLAN.store(true, Ordering::SeqCst);
    breaks_before_its_plan(request, cancel, on)
}

#[test]
fn an_index_that_fails_after_its_plan_fails_the_search_and_one_that_fails_before_leaves_it_to_fd() {
    let (channel, _) = listener();
    let mut out = Out::new(&channel, None);
    let roots = [r"C:\indexed".to_string(), r"D:\not-indexed".to_string()];
    let mut ask = |ask: Ask, stop: &AtomicBool| {
        search_index(
            &roots,
            "report",
            &options(),
            stop,
            ask,
            &IndexCancel::default(),
            &mut out,
        )
    };
    let going = AtomicBool::new(false);
    assert!(matches!(ask(breaks_before_its_plan, &going), Ok(None)));
    assert!(matches!(
        ask(breaks_after_its_plan, &going),
        Err(Error::IndexStopped(_))
    ));
    // A search that was stopped ends quietly, with what came.
    assert!(matches!(
        ask(breaks_once_stopped, &STOPPED_AFTER_THE_PLAN),
        Ok(Some(Answered { skipped, .. })) if skipped.is_empty()
    ));
}

#[test]
fn a_search_whose_index_breaks_after_its_plan_says_so_after_what_came_and_nothing_follows() {
    // fd would find the file here, were it asked for the root the index left to it.
    let dir = std::env::temp_dir().join(format!("glint-find-broken-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("report.txt"), b"x").unwrap();
    let roots = vec![r"C:\indexed".to_string(), dir.to_string_lossy().into_owned()];
    let (channel, events) = listener();
    let mut search = Search::new(roots, "report".into(), options()).unwrap();
    search.ask = breaks_after_its_plan;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::IndexAndFd,
        },
        FindEvent::Found(found),
        FindEvent::Error(Error::IndexStopped(client::Error::Io(broken))),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found[0].path.as_deref(), Some(Path::new(r"C:\indexed\report.txt")));
    assert_eq!(broken.kind(), io::ErrorKind::BrokenPipe);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Stands in for a service that takes on the first root, finds a file there, and leaves the rest to fd.
///
/// # Errors
///
/// Never.
#[expect(clippy::unnecessary_wraps, reason = "it answers as the service does, through `Ask`")]
fn leaves_the_rest(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    let (indexed, skipped) = request.roots.split_at(1);
    on(PathEvent::Plan {
        indexed: indexed.to_vec(),
        skipped: skipped.to_vec(),
        away: Vec::new(),
    });
    on(PathEvent::Hits(vec![hit(&format!(r"{}\report.txt", indexed[0]), 0)]));
    on(PathEvent::Done {
        count: 1,
        limited: false,
        elapsed: 1.0,
        fuzzy: false,
    });
    Ok(())
}

/// Stands in for an Everything that knows the first folder alone, and has a file there.
///
/// # Errors
///
/// Never.
#[expect(
    clippy::unnecessary_wraps,
    reason = "it answers as Everything does, through `everything::Search`"
)]
fn knows_the_first(
    roots: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    let (known, skipped) = roots.split_at(1);
    begin(skipped);
    push(entry(&format!(r"{}\report.txt", known[0])));
    Ok(Some(everything::Answered {
        skipped: skipped.to_vec(),
        limited: false,
    }))
}

/// Stands in for an Everything that is closed once it has begun.
///
/// # Errors
///
/// Always: it is gone.
fn stops_after_it_began(
    _: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    begin(&[]);
    push(entry(r"C:\known\report.txt"));
    Err(everything::Failure::Silent)
}

/// A file as Everything gives one.
fn entry(path: &str) -> Entry {
    Entry {
        name: Path::new(path).file_name().unwrap().to_owned(),
        path: Some(path.into()),
        ..Entry::default()
    }
}

#[test]
fn everything_is_asked_only_for_what_the_index_does_not_know() {
    let roots = vec![r"D:\indexed".to_string(), r"C:\known".to_string()];
    let (channel, events) = listener();
    let mut search = Search::new(roots, "report".into(), options()).unwrap();
    search.everything = knows_the_first;
    search.ask = leaves_the_rest;
    search.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(
            events.first(),
            Some(FindEvent::Started {
                engine: Engine::IndexAndFd
            })
        ),
        "{events:?}"
    );
    let found = events.iter().filter_map(|event| match event {
        FindEvent::Found(found) => Some(found),
        _ => None,
    });
    let paths: Vec<_> = found.flatten().filter_map(|entry| entry.path.as_deref()).collect();
    assert_eq!(
        paths,
        [Path::new(r"D:\indexed\report.txt"), Path::new(r"C:\known\report.txt")]
    );
    assert!(matches!(events.last(), Some(FindEvent::Finished { .. })), "{events:?}");
}

#[test]
fn a_search_whose_everything_is_closed_says_so_and_nobody_else_is_asked() {
    let (channel, events) = listener();
    let mut search = Search::new(vec![r"C:\known".into()], "report".into(), options()).unwrap();
    search.everything = stops_after_it_began;
    search.ask = breaks_before_its_plan;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::Everything,
        },
        FindEvent::Found(found),
        FindEvent::Error(Error::EverythingStopped(everything::Failure::Silent)),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found.len(), 1);
}

/// The threads that check what the index found hold it until they are done. fd's failure comes after it, and nothing
/// follows.
#[test]
fn a_search_whose_fd_fails_says_so_after_every_batch_and_nothing_follows() {
    let missing = std::env::temp_dir().join(format!("glint-find-no-such-folder-{}", std::process::id()));
    let roots = vec![r"C:\indexed".to_string(), missing.to_string_lossy().into_owned()];
    let (channel, events) = listener();
    // A marks term has what is found checked by the threads.
    let mut search = Search::new(roots, "report tag:work".into(), options()).unwrap();
    search.ask = leaves_the_rest;
    search.reads = |_, _| true;
    search.run(&Run::default(), &channel);
    let events = events();
    let [
        FindEvent::Started {
            engine: Engine::IndexAndFd,
        },
        FindEvent::Found(found),
        FindEvent::Error(_),
    ] = events.as_slice()
    else {
        panic!("{events:?}")
    };
    assert_eq!(found[0].path.as_deref(), Some(Path::new(r"C:\indexed\report.txt")));
}

#[test]
fn a_batch_with_a_hit_by_comment_says_so_before_it_is_found_and_one_without_only_found() {
    use glint_index::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
    let events = sent(vec![
        hit(r"C:\a\notes.txt", 0),
        hit(r"C:\a\bond0.conf", HIT_BY_COMMENT),
        hit(r"C:\a\x.md", HIT_BY_COMMENT | HIT_BY_TAG),
    ]);
    let [FindEvent::Marked(marked), FindEvent::Found(found)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(
        marked,
        &[
            (r"C:\a\bond0.conf".to_string(), HIT_BY_COMMENT),
            (r"C:\a\x.md".to_string(), HIT_BY_COMMENT | HIT_BY_TAG)
        ]
    );
    assert_eq!(found.len(), 3);

    let events = sent(vec![hit(r"C:\a\notes.txt", 0)]);
    assert!(
        matches!(events.as_slice(), [FindEvent::Found(found)] if found.len() == 1),
        "{events:?}"
    );
}

#[test]
fn a_hit_whose_name_is_not_unicode_is_found_with_every_unit() {
    let path = crate::index::odd_path();
    let events = sent(crate::index::answered(&[(path.clone(), false)]));
    let [FindEvent::Found(found)] = events.as_slice() else {
        panic!("{events:?}")
    };
    let found: Vec<_> = found.iter().map(|e| (e.name.as_os_str(), e.path.as_deref())).collect();
    assert_eq!(found, [(path.file_name().unwrap(), Some(path.as_path()))]);
}

#[test]
fn two_hundred_items_of_one_folder_read_its_sidecar_once() {
    let dir = std::env::temp_dir().join(format!("glint-find-marks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    crate::marks::beside::change(
        &dir,
        &[(
            "f7.txt".to_string(),
            Marks {
                label: Some("Red".into()),
                ..Marks::default()
            },
        )],
        1,
    )
    .unwrap_or_default();
    let marked = MarkedBy::with(wanted, Vec::new());
    let paths: Vec<String> = (0..200)
        .map(|i| dir.join(format!("f{i}.txt")).to_string_lossy().into_owned())
        .collect();
    thread::scope(|scope| {
        for chunk in paths.chunks(50) {
            let marked = &marked;
            scope.spawn(move || {
                for p in chunk {
                    let _ = marked.accepts(p);
                }
            });
        }
    });
    assert_eq!(marked.sidecar_reads.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_ledgers_lines_under_a_searched_folder_that_pass_are_added_once_and_one_outside_is_not() {
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    let lines = vec![
        line(r"Z:\gone\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\inside.zip\other.txt", "Red"),
        line(r"Z:\gone\inside.zip\blue.txt", "Blue"),
        line(r"Z:\gone\seen.txt", "Red"),
        line(r"Z:\elsewhere\report.txt", "Red"),
        line(r"Z:\gone-too\report.txt", "Red"),
    ];
    let marked = MarkedBy::with(wanted, lines);
    let reach = || LedgerReach::new(&[r"Z:\gone".to_string()], true, &[]);
    let seen: HashSet<String> = [path_key(r"Z:\gone\seen.txt")].into();
    let paths = |found: Vec<Entry>| {
        found
            .into_iter()
            .filter_map(|e| e.path?.into_os_string().into_string().ok())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paths(marked.ledger_adds(&mut reach(), &[], &seen)),
        [r"Z:\gone\inside.zip\other.txt", r"Z:\gone\inside.zip\report.txt"]
    );
    // With name terms the name must hold them.
    assert_eq!(
        paths(marked.ledger_adds(&mut reach(), &["report".to_string()], &seen)),
        [r"Z:\gone\inside.zip\report.txt"]
    );
    let mut nowhere = LedgerReach::new(&[r"Z:\nowhere".to_string()], true, &[]);
    assert!(marked.ledger_adds(&mut nowhere, &[], &seen).is_empty());
}

/// A search adds the ledger's items as fd and the index find theirs: one in a hidden or excluded folder stays out
/// unless the search shows it.
#[test]
fn the_ledgers_items_in_hidden_or_excluded_folders_are_added_only_when_the_search_shows_them() {
    let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
    let lines = vec![
        line(r"Z:\gone\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\.cache\inside.zip\report.txt", "Red"),
        line(r"Z:\gone\build\inside.zip\report.txt", "Red"),
    ];
    let marked = MarkedBy::with(wanted, lines);
    let roots = [r"Z:\gone".to_string()];
    let seen = HashSet::new();
    let found = |hidden: bool, exclude: &[String]| {
        let mut reach = LedgerReach::new(&roots, hidden, exclude);
        marked.ledger_adds(&mut reach, &[], &seen).len()
    };
    assert_eq!(found(true, &[]), 3);
    assert_eq!(found(false, &[]), 2);
    assert_eq!(found(false, &["build".to_string()]), 1);
    assert_eq!(found(true, &["inside.zip".to_string()]), 0);
}

/// Why fd didn't start, or why the index stopped, is the failed search's source, so the error chain goes on past
/// Glint's sentence to Windows' error. The chain stopped at the sentence.
#[test]
fn a_failed_search_keeps_what_it_failed_on() {
    use std::error::Error as _;
    let start = Error::StartFd(io::Error::from_raw_os_error(2));
    let cause = start.source().and_then(|e| e.downcast_ref::<io::Error>());
    assert_eq!(cause.and_then(io::Error::raw_os_error), Some(2), "{start:?}");
    let stopped = Error::IndexStopped(client::Error::Service("the volume went away".into()));
    let cause = stopped.source().and_then(|e| e.downcast_ref::<client::Error>());
    assert!(matches!(cause, Some(client::Error::Service(_))), "{stopped:?}");
}

/// Glint's words for a search that failed are in the interface's language when they are shown, a malformed filter's
/// with its term. What fd and Windows said goes in as they said it.
#[test]
fn what_a_failed_search_says_is_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let broken = || client::Error::Io(io::ErrorKind::BrokenPipe.into());
    let said = speaking(Language::Pseudo, || {
        [
            Error::NoQuery,
            Error::NoSuchFiles,
            Error::Query(QueryError::NoLabel),
            Error::StartFd(io::Error::other("The file is gone.")),
            Error::NoOutput,
            Error::NoErrors,
            Error::PropsInArchive,
            Error::IndexStopped(broken()),
            Error::Panicked,
        ]
        .map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
    let size = speaking(Language::Pseudo, || {
        Error::Query(QueryError::Size("size:big".into())).to_string()
    });
    assert!(size.starts_with("[“size:big”: ") && size.ends_with(']'), "{size}");
    let start = speaking(Language::Pseudo, || {
        Error::StartFd(io::Error::other("The file is gone.")).to_string()
    });
    assert!(start.contains(": The file is gone. "), "{start}");
    assert_eq!(
        speaking(Language::Pseudo, || Error::Fd("[fd error]: bad glob".into())
            .to_string()),
        "[fd error]: bad glob"
    );
}

/// fd comes with the app; a checkout that hasn't been built (or a CI runner without it) skips.
fn have_fd() -> bool {
    let found = proc::locate("fd").is_some();
    if !found {
        eprintln!("fd isn't here: skipped");
    }
    found
}

/// `names` in order, as [`names_by_fd`] gives them.
fn sorted(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().copied().map(String::from).collect();
    names.sort();
    names
}

/// The names that fd finds for `query` in `folder`, in order.
fn names_by_fd(folder: &Path, query: &str) -> Vec<String> {
    let (channel, events) = listener();
    let mut out = Out::new(&channel, None);
    let (slot, stop) = (Slot::default(), AtomicBool::new(false));
    search_fd(&slot, &[into_text(folder)], query, &options(), &stop, &mut out).unwrap();
    out.flush();
    let mut names: Vec<String> = events()
        .into_iter()
        .filter_map(|event| match event {
            FindEvent::Found(found) => Some(found),
            _ => None,
        })
        .flatten()
        .map(|entry| into_text(&entry.name))
        .collect();
    names.sort();
    names
}

#[test]
fn fd_finds_a_name_without_its_accents_and_reads_every_sign_as_it_is() {
    if !have_fd() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("glint-find-accents-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mac = "re\u{301}sume\u{301} mac.txt";
    for name in ["Résumé.pdf", "resume.txt", mac, "a+b (1).txt", "aab 1.txt"] {
        std::fs::write(dir.join(name), "").unwrap();
    }
    let find = |query: &str| names_by_fd(&dir, query);
    assert_eq!(find("resume"), sorted(&["Résumé.pdf", "resume.txt", mac]));
    assert_eq!(find("résumé"), sorted(&["Résumé.pdf", mac]));
    assert_eq!(find("resume*.txt"), sorted(&["resume.txt", mac]));
    assert_eq!(find("path:accents path:resume pdf"), ["Résumé.pdf"]);
    assert_eq!(find("a+b"), ["a+b (1).txt"]);
    assert_eq!(find("(1)"), ["a+b (1).txt"]);
    // A long name that was pasted is still looked for, and not too much for fd.
    assert_eq!(find(&"resume ".repeat(3)).len(), 3);
    for length in [200, 201, 2000] {
        assert_eq!(find(&"o".repeat(length)), [""; 0], "{length}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Stands in for a service that has the last index of two drives: one whose letter nothing has here, and one whose letter
/// is another drive's now, which it can't know unless it is told. It takes on all the roots that aren't on Q:, and has a
/// file on each drive, two on the first.
///
/// # Errors
///
/// Never.
#[expect(clippy::unnecessary_wraps, reason = "it answers as the service does, through `Ask`")]
fn has_drives_away(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    let drive = |letter: char| AwayDrive {
        volume: format!("{letter}:"),
        saved_at: 5,
    };
    let taken = DriveLetters::from_bits(request.answer.taken);
    let mut away = vec![drive(free_letter()), drive('C')];
    away.retain(|_| request.answer.away);
    away.retain(|drive| !drive.volume.starts_with(|letter| taken.contains(letter)));
    let has_other = away.iter().any(|drive| drive.volume == "C:");
    let is_away = !away.is_empty();
    let (skipped, indexed): (Vec<_>, Vec<_>) = request.roots.iter().cloned().partition(|root| root.starts_with("Q:"));
    let on_plan = on(PathEvent::Plan {
        indexed: indexed.clone(),
        skipped,
        away,
    });
    if !on_plan {
        return Ok(());
    }
    let mut hits: Vec<_> = indexed
        .iter()
        .map(|root| hit(&format!(r"{root}\here.txt"), 0))
        .collect();
    if is_away {
        let letter = free_letter().to_ascii_lowercase();
        hits.extend([
            hit(&format!(r"{letter}:\one.txt"), 0),
            hit(&format!(r"{letter}:\two.txt"), 0),
        ]);
    }
    hits.extend(has_other.then(|| hit(r"C:\other.txt", 0)));
    let count = hits.len() as u64;
    for hit in hits {
        on(PathEvent::Hits(vec![hit]));
    }
    on(PathEvent::Done {
        count,
        limited: false,
        elapsed: 1.0,
        fuzzy: false,
    });
    Ok(())
}

/// A letter that no drive of this PC has.
fn free_letter() -> char {
    let taken = DriveLetters::now();
    ('D'..='Z').rev().find(|&letter| !taken.contains(letter)).unwrap()
}

/// What a search of `root` says, one word each: the drives that aren't connected, the names and how it ended.
fn told(root: &str, query: &str, away: bool, everything: everything::Search) -> Vec<String> {
    let (channel, events) = listener();
    let options = FindOptions { away, ..options() };
    let mut search = Search::new(vec![root.into()], query.into(), options).unwrap();
    search.everything = everything;
    search.ask = has_drives_away;
    search.reads = |_, _| true;
    search.run(&Run::default(), &channel);
    events()
        .into_iter()
        .flat_map(|event| match event {
            FindEvent::Started { engine } => vec![engine.to_string()],
            FindEvent::Away(drives) => drives.into_iter().map(|drive| drive.volume).collect(),
            FindEvent::Found(found) => found.iter().map(|entry| into_text(&entry.name)).collect(),
            FindEvent::Error(error) => vec![format!("{error:?}")],
            _ => Vec::new(),
        })
        .collect()
}

/// Stands in for an Everything that nobody asked for.
///
/// # Errors
///
/// Never.
#[expect(
    clippy::unnecessary_wraps,
    reason = "it answers as Everything does, through `everything::Search`"
)]
fn is_not_asked(
    _: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    _: &mut dyn FnMut(&[String]),
    _: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    Ok(None)
}

#[test]
fn a_drive_that_is_away_is_said_once_and_one_whose_letter_is_taken_gives_nothing() {
    let gone = format!("{}:", free_letter());
    let root = r"P:\root";
    assert_eq!(
        told(root, "txt", true, is_not_asked),
        ["index", &gone, "here.txt", "one.txt", "two.txt"]
    );
    assert_eq!(told(root, "txt", false, is_not_asked), ["index", "here.txt"]);
}

#[test]
fn files_that_are_to_be_read_are_not_looked_for_on_a_drive_that_is_away() {
    let said = told(r"P:\root", "txt width:>10", true, is_not_asked);
    assert!(!said.contains(&format!("{}:", free_letter())), "{said:?}");
}

/// The service knows no folder that is searched, and Everything all of them.
#[test]
fn drives_that_are_away_are_searched_beside_an_everything_that_knows_all_others() {
    let gone = format!("{}:", free_letter());
    let root = r"Q:\root";
    assert_eq!(
        told(root, "txt", true, knows_the_first),
        ["index + fd", &gone, "one.txt", "two.txt", "report.txt"]
    );
    assert_eq!(told(root, "txt", false, knows_the_first), ["Everything", "report.txt"]);
}

/// Stands in for a service that knows only a drive that is away, and whose pipe breaks there.
///
/// # Errors
///
/// Always: the broken pipe.
fn breaks_on_a_drive_away(
    request: &SearchRequest,
    _: &IndexCancel,
    on: &mut dyn FnMut(PathEvent) -> bool,
) -> Result<(), client::Error> {
    on(PathEvent::Plan {
        indexed: Vec::new(),
        skipped: request.roots.clone(),
        away: vec![AwayDrive {
            volume: format!("{}:", free_letter()),
            saved_at: 5,
        }],
    });
    Err(io::Error::from(io::ErrorKind::BrokenPipe).into())
}

#[test]
fn a_service_that_breaks_on_a_drive_that_is_away_leaves_the_folders_to_others() {
    let (channel, events) = listener();
    let options = FindOptions {
        away: true,
        ..options()
    };
    let mut search = Search::new(vec![r"C:\known".into()], "report".into(), options).unwrap();
    search.everything = knows_the_first;
    search.ask = breaks_on_a_drive_away;
    search.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 1,
                limited: true,
                ..
            })
        ),
        "{events:?}"
    );
}

/// Stands in for an Everything that is asked as the search was, and has found as much as it may.
///
/// # Errors
///
/// Never.
#[expect(
    clippy::unnecessary_wraps,
    reason = "it answers as Everything does, through `everything::Search`"
)]
fn hears_what_is_wanted(
    roots: &[String],
    _: &str,
    wanted: everything::Wanted<'_>,
    _: &AtomicBool,
    begin: &mut dyn FnMut(&[String]),
    push: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    assert!(wanted.hidden && wanted.best);
    assert_eq!((wanted.exclude, wanted.most), (&["old".to_owned()][..], Some(4)));
    assert_eq!(roots, [r"C:\known"]);
    begin(&[]);
    push(entry(r"C:\known\report.txt"));
    Ok(Some(everything::Answered {
        skipped: Vec::new(),
        limited: true,
    }))
}

#[test]
fn everything_and_the_index_share_the_limit_and_what_is_left_out() {
    let (channel, events) = listener();
    let options = FindOptions {
        hidden: true,
        exclude: vec!["old".into()],
        max_results: Some(5),
        index: IndexOptions {
            fuzzy: true,
            rank: true,
            marks: false,
        },
        ..options()
    };
    let roots = vec![r"D:\indexed".to_string(), r"C:\known".to_string()];
    let mut search = Search::new(roots, "report".into(), options).unwrap();
    search.everything = hears_what_is_wanted;
    search.ask = leaves_the_rest;
    search.run(&Run::default(), &channel);
    let events = events();
    assert!(
        matches!(
            events.last(),
            Some(FindEvent::Finished {
                count: 2,
                limited: true,
                fuzzy: false,
                ..
            })
        ),
        "{events:?}"
    );
}

/// Stands in for an Everything that mustn't be asked.
///
/// # Errors
///
/// Never: it panics.
fn must_not_be_asked(
    _: &[String],
    _: &str,
    _: everything::Wanted<'_>,
    _: &AtomicBool,
    _: &mut dyn FnMut(&[String]),
    _: &mut dyn FnMut(Entry),
) -> Result<Option<everything::Answered>, everything::Failure> {
    panic!("Everything was asked");
}

/// Only fd reads .gitignore.
#[test]
fn a_search_that_reads_gitignore_asks_no_index() {
    let (channel, events) = listener();
    let options = FindOptions {
        respect_ignore: true,
        ..options()
    };
    let mut search = Search::new(Vec::new(), "report".into(), options).unwrap();
    search.everything = must_not_be_asked;
    search.ask = |_, _, _| panic!("the index was asked");
    search.run(&Run::default(), &channel);
    let events = events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, FindEvent::Error(Error::Panicked))),
        "{events:?}"
    );
}
