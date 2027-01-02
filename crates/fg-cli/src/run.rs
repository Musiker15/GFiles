//! Does what the arguments ask for.

use crate::args::{self, Command, Search, Topic};
use crate::help;
use crate::pipe::{Copy, Found, Unanswered};
use crate::talk::{Answer, Ask, Name, State, Whose, Window};
use fg_convert::{Options, Target};
use glint_core::actions::{Output, Report};
use glint_index::client;
use glint_index::proto::{Hit, SearchAnswer, SearchMatching, SearchRequest, VolumeState, VolumeStatus};
use glint_model::collate::compare_base_numeric;
use glint_model::paths::{into_text, server_alone};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// It did what was asked.
const DONE: i32 = 0;
/// It couldn't.
const FAILED: i32 = 1;
/// The arguments make no sense.
const MISUSED: i32 = 2;

/// Windows' sign of a hidden file.
const HIDDEN: u32 = 2;

/// How long a GFiles that was just started has to open its window and the folders it starts with.
const START: Duration = Duration::from_secs(60);
/// How often it is looked for meanwhile.
const LOOK: Duration = Duration::from_millis(50);

/// The most tabs that one command opens. They are arguments of a program, which Windows lets have 32,767 characters.
const MOST_TABS: usize = 100;
/// The most windows that one command opens. Each is a process of its own.
const MOST_WINDOWS: usize = 20;

/// The GFiles that this process belongs to.
#[derive(Clone, Debug)]
pub struct Home {
    /// The program.
    pub exe: PathBuf,
    /// The arguments that start it in the profile this process has.
    pub profile_argument: Option<String>,
    /// The id of that profile. None is the first one.
    pub profile: Option<String>,
    /// The copy's own name.
    pub copy: String,
    pub version: &'static str,
}

/// Why something wasn't done.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Failed {
    #[error("“{}” isn't there", .0.display())]
    Missing(PathBuf),
    #[error("“{}” can't be looked up: {why}", .path.display())]
    Unreadable { path: PathBuf, why: io::Error },
    #[error("“{}” is no folder", .0.display())]
    NoFolder(PathBuf),
    #[error("GFiles couldn't be started: {0}")]
    Start(io::Error),
    #[error("GFiles was started, but its window doesn't answer")]
    Silent,
    #[error(transparent)]
    Unanswered(#[from] Unanswered),
    #[error("{0}")]
    Refused(String),
    #[error("Instant search is off. It is turned on in the settings of GFiles, under Search")]
    NoIndex,
    #[error("GFiles isn't running. This portable copy knows the files on the drives only while it is open")]
    NoOwnIndex,
    #[error("Instant search is still reading {0}. Try again in a moment")]
    StillReading(String),
    #[error("Instant search has read no drive")]
    NoDrive,
    #[error("that would open {many} {what}, and {most} are the most at once")]
    TooMany {
        many: usize,
        what: &'static str,
        most: usize,
    },
    #[error("“{}” has a name that is no valid text, so it can't be opened from here. “gfiles select” can show it", .0.display())]
    NoText(PathBuf),
    #[error("Instant search was turned on by another account and doesn't answer this one")]
    ForeignIndex,
    #[error("Instant search doesn't cover {0}")]
    NotCovered(String),
    #[error(transparent)]
    Index(client::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl From<client::Error> for Failed {
    fn from(error: client::Error) -> Self {
        match error {
            client::Error::NotRunning => Self::NoIndex,
            client::Error::NoAccess => Self::ForeignIndex,
            other => Self::Index(other),
        }
    }
}

/// Runs the command line `args`, without the program's name and `--cli`. Returns the exit code.
#[must_use]
pub fn run(args: impl IntoIterator<Item = OsString>, home: &Home) -> i32 {
    // Not locked for as long as this runs: a thread that converts could want to say something too.
    let (mut out, mut errors) = (io::stdout(), io::stderr());
    let done = match args::parse(args) {
        Ok(command) => carry_out(command, home, &mut out, &mut errors),
        Err(wrong) => {
            let _ = writeln!(errors, "gfiles: {wrong}\nTry “gfiles --help”.");
            return MISUSED;
        }
    };
    match done.and_then(|code| Ok(out.flush().map(|()| code)?)) {
        Ok(code) => code,
        // Whoever read it has enough, as in `gfiles search x | head`.
        Err(Failed::Io(error)) if error.kind() == io::ErrorKind::BrokenPipe => DONE,
        Err(why) => {
            let _ = writeln!(errors, "gfiles: {why}");
            FAILED
        }
    }
}

/// Does `command`, and says what the program ends with.
///
/// # Errors
///
/// When it can't be done.
fn carry_out(command: Command, home: &Home, out: &mut dyn Write, errors: &mut dyn Write) -> Result<i32, Failed> {
    match command {
        Command::Help(topic) => out.write_all(help_of(topic).as_bytes())?,
        Command::Version => writeln!(out, "GFiles {}", home.version)?,
        Command::Open { paths, new_window } => open(&paths, new_window, home)?,
        Command::Select { paths } => select(&paths, home)?,
        Command::State { json } => return state(json, home, out, errors),
        Command::Convert {
            paths,
            to,
            options,
            json,
        } => return convert(&paths, to, options, json, out, errors),
        Command::Search(search) => find(&search, home, out, errors)?,
    }
    Ok(DONE)
}

fn help_of(topic: Option<Topic>) -> String {
    match topic {
        None => help::ALL.into(),
        Some(Topic::Open) => help::OPEN.into(),
        Some(Topic::Select) => help::SELECT.into(),
        Some(Topic::State) => help::STATE.into(),
        Some(Topic::Convert) => format!("{}  {}\n", help::CONVERT, args::kinds()),
        Some(Topic::Search) => help::SEARCH.into(),
    }
}

/// `typed` as a whole path. `gfiles open "C:\"` comes as `C:"`, since Windows reads `\"` as a quote in the name.
///
/// # Errors
///
/// When it is empty.
fn whole(typed: &Path) -> io::Result<PathBuf> {
    let unquoted = typed.to_str().and_then(|text| text.strip_suffix('"'));
    match unquoted {
        Some(text) => std::path::absolute(format!("{text}\\")),
        None => std::path::absolute(typed),
    }
}

/// `typed` as a whole path to something that is there.
///
/// # Errors
///
/// When it isn't, or Windows doesn't say.
fn existing(typed: &Path) -> Result<PathBuf, Failed> {
    let path = whole(typed)?;
    match path.symlink_metadata() {
        Ok(_) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Failed::Missing(typed.into())),
        // What Windows says of a path that can't be one.
        Err(error) if error.kind() == io::ErrorKind::InvalidFilename => Err(Failed::Missing(typed.into())),
        Err(why) => Err(Failed::Unreadable {
            path: typed.into(),
            why,
        }),
    }
}

/// The name of the file or folder at `path`.
fn name_of(path: &Path) -> String {
    into_text(path.file_name().unwrap_or_default())
}

/// Whether `name` is one that `pattern` stands for: `*` is any text, `?` one character.
fn fits(pattern: &[char], name: &[char]) -> bool {
    let (mut at, mut read) = (0, 0);
    // Where the last star was, and what of the name comes after the text it stands for. An earlier one never has to stand for
    // more than it does by then.
    let mut star = None;
    while let Some(letter) = name.get(read) {
        match pattern.get(at) {
            Some('*') => {
                star = Some((at + 1, read));
                at += 1;
            }
            Some(one) if *one == '?' || one.to_lowercase().eq(letter.to_lowercase()) => {
                (at, read) = (at + 1, read + 1);
            }
            _ => {
                let Some((after, from)) = star else { return false };
                star = Some((after, from + 1));
                (at, read) = (after, from + 1);
            }
        }
    }
    pattern[at..].iter().all(|left| *left == '*')
}

/// `typed` as whole paths to what is there. Neither PowerShell nor `cmd` fill in a `*` or `?` for a program, so that is
/// done here, for the last name in a path.
///
/// # Errors
///
/// When something isn't there, or Windows doesn't say.
fn all_existing(typed: &[PathBuf]) -> Result<Vec<PathBuf>, Failed> {
    let mut all = Vec::new();
    for path in typed {
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        if !name.contains(['*', '?']) {
            all.push(existing(path)?);
            continue;
        }
        // Windows' own way to say all, also those without a dot.
        let name = if name == "*.*" { "*" } else { name };
        let pattern: Vec<char> = name.chars().collect();
        let folder = existing(
            path.parent()
                .filter(|folder| !folder.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new(".")),
        )?;
        let unreadable = |why| Failed::Unreadable {
            path: folder.clone(),
            why,
        };
        let before = all.len();
        for entry in folder.read_dir().map_err(unreadable)? {
            let entry = entry.map_err(unreadable)?;
            let name: Vec<char> = into_text(entry.file_name()).chars().collect();
            // What Windows doesn't show isn't meant.
            let is_hidden = || {
                entry
                    .metadata()
                    .is_ok_and(|about| about.file_attributes() & HIDDEN != 0)
            };
            if fits(&pattern, &name) && !is_hidden() {
                all.push(entry.path());
            }
        }
        if all.len() == before {
            return Err(Failed::Missing(path.clone()));
        }
        // As the list shows them, which is also the order of the pages of a PDF.
        all[before..].sort_by(|a, b| compare_base_numeric(&name_of(a), &name_of(b)));
    }
    Ok(all)
}

/// Whether `typed` names a place that is no path to something on a drive, such as `shell:Downloads`, `%TEMP%` or `\\\\nas`:
/// GFiles knows them by their names.
fn is_named_place(typed: &Path) -> bool {
    typed.to_str().is_some_and(|text| {
        let begins = |with: &str| {
            text.get(..with.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(with))
        };
        text.starts_with(['~', '%'])
            || server_alone(text).is_some()
            || ["shell:", "this-pc:", "::{", "file://"].into_iter().any(begins)
    })
}

/// Starts GFiles with `args`, which hands them to the one that runs, if one does.
///
/// # Errors
///
/// When it can't be started.
fn start(home: &Home, args: &[OsString]) -> Result<(), Failed> {
    let args: Vec<OsString> = home
        .profile_argument
        .iter()
        .map(OsString::from)
        .chain(args.iter().cloned())
        .collect();
    // It outlives this process, whose folder it would keep from being deleted, and whose output it would keep open.
    let folder = home.exe.parent().unwrap_or(&home.exe);
    let started = glint_win::process::start_alone(&home.exe, &args, folder)
        .map_err(|why| Failed::Start(windows::core::Error::from(why).into()))?;
    // The terminal is in front, so this process may bring a window there and let another one do it.
    glint_win::window::allow_to_front(started);
    Ok(())
}

/// Refuses more than `most` of `what`.
///
/// # Errors
///
/// When there are `many` more.
fn at_most(many: usize, most: usize, what: &'static str) -> Result<(), Failed> {
    if many > most {
        return Err(Failed::TooMany { many, what, most });
    }
    Ok(())
}

/// `places` without those that were there already.
fn each_once(places: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    places.into_iter().filter(|place| seen.insert(place.clone())).collect()
}

/// Opens `paths` in tabs, or each in a `new_window`.
///
/// # Errors
///
/// When one isn't there, they are too many, or GFiles doesn't take them.
fn open(paths: &[PathBuf], new_window: bool, home: &Home) -> Result<(), Failed> {
    let mut places = Vec::new();
    for path in paths {
        if is_named_place(path) && !path.exists() {
            places.push(path.clone());
        } else {
            places.extend(all_existing(std::slice::from_ref(path))?);
        }
    }
    // GFiles reads its arguments as text.
    if let Some(odd) = places.iter().find(|place| place.to_str().is_none()) {
        return Err(Failed::NoText(odd.clone()));
    }
    if !new_window {
        let places = each_once(places);
        at_most(places.len(), MOST_TABS, "tabs")?;
        let places: Vec<OsString> = places.into_iter().map(PathBuf::into_os_string).collect();
        return start(home, &places);
    }
    let places = each_once(places.iter().map(|place| folder_of(place)).collect());
    at_most(places.len(), MOST_WINDOWS, "windows")?;
    let copy = Copy::of_this_account(&home.copy)?;
    let rest = match (first_window(&copy, home)?, places.split_first()) {
        (Some(window), _) => return tell(&copy, &window, &Ask::NewWindows(names(&places))),
        // It opens a window of its own anyway.
        (None, None) => return start(home, &[]),
        (None, Some((place, rest))) => {
            start(home, &[place.clone().into_os_string()])?;
            rest
        }
    };
    if rest.is_empty() {
        return Ok(());
    }
    let window = wait_for_window(&copy, home)?;
    tell(&copy, &window, &Ask::NewWindows(names(rest)))
}

/// The folder a new window shows for `place`: itself, or the one a file is in.
fn folder_of(place: &Path) -> PathBuf {
    let is_archive = || glint_core::archive::is_archive_name(&name_of(place));
    match place.parent() {
        Some(folder) if place.is_file() && !is_archive() => folder.into(),
        _ => place.into(),
    }
}

fn names(paths: &[PathBuf]) -> Vec<Name> {
    paths.iter().map(|path| Name::from(path.as_path())).collect()
}

/// Selects `paths` in their folders.
///
/// # Errors
///
/// When one isn't there, or GFiles doesn't take them.
fn select(paths: &[PathBuf], home: &Home) -> Result<(), Failed> {
    let paths = all_existing(paths)?;
    let copy = Copy::of_this_account(&home.copy)?;
    let window = if let Some(window) = first_window(&copy, home)? {
        window
    } else {
        start(home, &[])?;
        wait_for_window(&copy, home)?
    };
    tell(&copy, &window, &Ask::Select(names(&paths)))
}

/// The first window of this process's profile.
///
/// # Errors
///
/// When Windows doesn't list the pipes.
fn first_window(copy: &Copy, home: &Home) -> io::Result<Option<Found>> {
    let is_it = |found: &Found| found.whose == Whose::First && found.profile == home.profile;
    Ok(copy.windows()?.into_iter().find(is_it))
}

/// [`first_window`] of a GFiles that was just started.
///
/// # Errors
///
/// When it doesn't come.
fn wait_for_window(copy: &Copy, home: &Home) -> Result<Found, Failed> {
    let until = Instant::now() + START;
    while Instant::now() < until {
        if let Some(window) = first_window(copy, home)? {
            return Ok(window);
        }
        thread::sleep(LOOK);
    }
    Err(Failed::Silent)
}

/// Has `window` do what `ask` says.
///
/// # Errors
///
/// When it doesn't.
fn tell(copy: &Copy, window: &Found, ask: &Ask) -> Result<(), Failed> {
    glint_win::window::allow_to_front(window.process);
    match copy.ask(window, ask)? {
        Answer::Not(why) => Err(Failed::Refused(why)),
        Answer::Done | Answer::State(_) => Ok(()),
    }
}

/// Prints what is open.
///
/// # Errors
///
/// When Windows doesn't list the pipes or nobody reads what is printed.
fn state(json: bool, home: &Home, out: &mut dyn Write, errors: &mut dyn Write) -> Result<i32, Failed> {
    let copy = Copy::of_this_account(&home.copy)?;
    let mut state = State::default();
    let mut code = DONE;
    for window in copy.windows()? {
        let why = match copy.ask(&window, &Ask::State) {
            Ok(Answer::State(says)) => {
                state.windows.push(says);
                continue;
            }
            // Closed just now.
            Err(Unanswered::Gone) => continue,
            Ok(Answer::Not(why)) => why,
            Ok(Answer::Done) => "it says nothing".into(),
            Err(why) => why.to_string(),
        };
        writeln!(errors, "gfiles: the window of process {}: {why}", window.process)?;
        code = FAILED;
    }
    if json {
        write_json(out, &state)?;
    } else if state.windows.is_empty() && code == DONE {
        writeln!(out, "GFiles isn't running")?;
    } else {
        for (at, window) in state.windows.iter().enumerate() {
            write_window(out, at + 1, window)?;
        }
    }
    Ok(code)
}

/// Prints `what` as JSON.
///
/// # Errors
///
/// When nobody reads it.
fn write_json(out: &mut dyn Write, what: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, what)?;
    writeln!(out)
}

/// Prints `window`, the one with this `number`.
///
/// # Errors
///
/// When nobody reads it.
pub(crate) fn write_window(out: &mut dyn Write, number: usize, window: &Window) -> io::Result<()> {
    write!(out, "Window {number}")?;
    if let Some(profile) = &window.profile {
        write!(out, ", profile {}", shown(profile))?;
    }
    writeln!(out, "{}", if window.visible { "" } else { " (hidden)" })?;
    for (at, pane) in window.panes.iter().enumerate() {
        if window.panes.len() > 1 {
            writeln!(out, "  Pane {}{}", at + 1, if pane.active { " (active)" } else { "" })?;
        }
        for tab in &pane.tabs {
            let place = match &tab.path {
                Some(path) => shown(path),
                None if tab.locked => "(a folder with a password)".into(),
                None => shown(&tab.name),
            };
            writeln!(out, "  {} {place}", if tab.active { "*" } else { " " })?;
            for selected in &tab.selected {
                writeln!(out, "      {}", shown(selected))?;
            }
        }
    }
    Ok(())
}

/// `text` without what would steer the terminal: a file's name can hold such characters.
pub(crate) fn shown(text: &str) -> String {
    text.replace(char::is_control, "\u{FFFD}")
}

/// Tells `stop` once the standard input ends: the `gfiles` that started this process is gone.
fn stop_with_the_terminal(stop: &Arc<AtomicBool>) {
    let stop = stop.clone();
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock().take(u64::MAX), &mut io::sink());
        stop.store(true, Ordering::SeqCst);
    });
}

/// Makes `paths` into `to`.
///
/// # Errors
///
/// When one isn't there, or a program it takes is missing.
fn convert(
    paths: &[PathBuf],
    to: Target,
    options: Options,
    json: bool,
    out: &mut dyn Write,
    errors: &mut dyn Write,
) -> Result<i32, Failed> {
    let files = all_existing(paths)?;
    if let Some(need) = fg_convert::missing(&files, to) {
        let program = match need {
            fg_convert::Need::Tool(id) => id,
            fg_convert::Need::Office => "Microsoft Office or LibreOffice",
        };
        return Err(Failed::Refused(format!(
            "this takes {program}, which isn't on this PC. GFiles offers it when you convert a file there"
        )));
    }
    let stop = Arc::new(AtomicBool::new(false));
    stop_with_the_terminal(&stop);
    // Beside each file, under a name that is free.
    let beside = Output::Beside { suffix: String::new() };
    let report = fg_convert::convert(files, to, options, &beside, &stop, &|_| ())
        .map_err(|why| Failed::Refused(why.to_string()))?;
    write_report(&report, json, out, errors)
}

/// Prints what came of a conversion.
///
/// # Errors
///
/// When nobody reads it.
pub(crate) fn write_report(
    report: &Report,
    json: bool,
    out: &mut dyn Write,
    errors: &mut dyn Write,
) -> Result<i32, Failed> {
    if json {
        let failed = report.failed.iter();
        let failed: Vec<_> = failed
            .map(|(path, why)| serde_json::json!({ "path": path, "reason": why }))
            .collect();
        write_json(out, &serde_json::json!({ "made": report.made, "failed": failed }))?;
    } else {
        for made in &report.made {
            writeln!(out, "{}", shown(made))?;
        }
        for (path, why) in &report.failed {
            writeln!(errors, "gfiles: “{}”: {}", shown(path), shown(why))?;
        }
    }
    let is_whole = report.failed.is_empty() && !report.stopped;
    Ok(if is_whole { DONE } else { FAILED })
}

/// Every drive that instant search has read, as the folder to search.
///
/// # Errors
///
/// When it doesn't answer, or has read none yet.
fn covered(volumes: &[VolumeStatus], errors: &mut dyn Write) -> Result<Vec<String>, Failed> {
    let in_state = |state: VolumeState| {
        let these = volumes.iter().filter(move |one| one.state == state);
        these.map(|one| format!("{}\\", one.volume)).collect::<Vec<_>>()
    };
    let (ready, reading) = (in_state(VolumeState::Ready), in_state(VolumeState::Scanning).join(", "));
    match (ready.is_empty(), reading.is_empty()) {
        (true, true) => return Err(Failed::NoDrive),
        (true, false) => return Err(Failed::StillReading(reading)),
        (false, false) => writeln!(errors, "gfiles: {}", Failed::StillReading(reading))?,
        (false, true) => {}
    }
    Ok(ready)
}

/// Whether a window of this copy is open.
fn is_open(home: &Home) -> bool {
    let windows = Copy::of_this_account(&home.copy).and_then(|copy| copy.windows());
    windows.is_ok_and(|windows| !windows.is_empty())
}

/// Has the search ask the index that a portable copy makes for itself, if one of its windows is open.
///
/// # Errors
///
/// When Windows doesn't list the pipes.
fn ask_own_index(home: &Home) -> io::Result<()> {
    let copy = Copy::of_this_account(&home.copy)?;
    // The first window of a profile makes it, and any will do.
    let windows = copy.windows()?;
    let own = windows
        .iter()
        .find(|window| window.profile == home.profile)
        .or_else(|| windows.first());
    if let Some(window) = own.filter(|window| window.whose == Whose::First) {
        glint_core::index::own::of(window.process);
    }
    Ok(())
}

/// Searches, and prints what it finds.
///
/// # Errors
///
/// When instant search doesn't answer, or not for one of the folders.
fn find(search: &Search, home: &Home, out: &mut dyn Write, errors: &mut dyn Write) -> Result<(), Failed> {
    let mut roots = Vec::new();
    for folder in &search.folders {
        let path = existing(folder)?;
        if !path.is_dir() {
            return Err(Failed::NoFolder(folder.clone()));
        }
        roots.push(into_text(path));
    }
    let is_portable = glint_core::index::own::can_run();
    if is_portable {
        ask_own_index(home)?;
    }
    let status = client::status().map_err(|why| match Failed::from(why) {
        Failed::NoIndex if is_portable && !is_open(home) => Failed::NoOwnIndex,
        why => why,
    })?;
    if roots.is_empty() {
        roots = covered(&status.volumes, errors)?;
    }
    let request = SearchRequest {
        query: search.words.clone(),
        roots,
        hidden: search.hidden,
        exclude: Vec::new(),
        max_results: Some(search.most),
        matching: SearchMatching {
            fuzzy: false,
            rank: true,
        },
        answer: SearchAnswer::default(),
    };
    let mut hits: Vec<Hit> = Vec::new();
    let mut left_out = Vec::new();
    let mut any = false;
    client::search(&request, |event| {
        match event {
            client::Event::Plan { indexed, skipped, .. } => {
                any = !indexed.is_empty();
                left_out = skipped;
                return any;
            }
            client::Event::Hits(more) => hits.extend(more),
            client::Event::Done { .. } => {}
        }
        true
    })?;
    if !left_out.is_empty() {
        let missing = Failed::NotCovered(left_out.join(", "));
        if !any {
            return Err(missing);
        }
        writeln!(errors, "gfiles: {missing}")?;
    }
    write_hits(&hits, search.json, out)?;
    Ok(())
}

/// Prints what was found.
///
/// # Errors
///
/// When nobody reads it.
pub(crate) fn write_hits(hits: &[Hit], json: bool, out: &mut dyn Write) -> io::Result<()> {
    if json {
        let all: Vec<_> = hits
            .iter()
            .map(|hit| {
                serde_json::json!({
                    "path": hit.path,
                    "folder": hit.dir,
                    "size": hit.size,
                    // Milliseconds since 1970. 0 is unknown to the index.
                    "modified": (hit.modified != 0).then_some(hit.modified),
                })
            })
            .collect();
        return write_json(out, &all);
    }
    for hit in hits {
        writeln!(out, "{}", shown(&hit.path))?;
    }
    Ok(())
}

/// Whether `args`, without the program's name, are a command line for [`run`], and what is left of them then.
pub fn asked<I: Iterator<Item = OsString>>(args: I) -> Option<impl Iterator<Item = OsString>> {
    let mut args = args;
    (args.next().as_deref() == Some(OsStr::new("--cli"))).then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_made_whole() {
        let whole = |typed: &str| whole(Path::new(typed)).unwrap();
        assert_eq!(whole("C:\""), Path::new(r"C:\"), "what is left of \"C:\\\"");
        assert_eq!(whole("D:\\a b\""), Path::new(r"D:\a b\"));
        assert_eq!(whole("x"), std::env::current_dir().unwrap().join("x"));
        assert_eq!(whole(r"C:\a\..\b"), Path::new(r"C:\b"));
    }

    #[test]
    fn a_star_and_a_question_mark_stand_for_what_is_there() {
        let folder = std::env::temp_dir().join(format!("fg-cli-star-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["b10.png", "B2.PNG", "b.txt", "Ä1.png"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        let find = |pattern: &str| {
            let found = all_existing(&[folder.join(pattern)])?;
            Ok::<_, Failed>(found.iter().map(|path| name_of(path)).collect::<Vec<_>>())
        };
        assert_eq!(find("b*.png").unwrap(), ["B2.PNG", "b10.png"]);
        assert_eq!(find("ä?.png").unwrap(), ["Ä1.png"]);
        assert_eq!(find("*").unwrap().len(), 4);
        assert!(matches!(find("c*"), Err(Failed::Missing(_))));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_pattern_with_many_stars_is_tried_in_no_time() {
        let units = |text: &str| text.chars().collect::<Vec<_>>();
        let fits = |pattern: &str, name: &str| fits(&units(pattern), &units(name));
        // Tried by going back at every star, this took longer than anybody waits.
        assert!(!fits("*a*a*a*a*a*a*a*a*a*a*b", &"a".repeat(250)));
        assert!(fits("*a*b*", "xxaxxbxx"));
        assert!(fits("*ab", "aab"), "the star stands for one more");
        assert!(fits("a?c*", "abc"));
        assert!(!fits("a?c", "ac"));
        assert!(!fits("", "a"));
        assert!(fits("**", ""));
    }

    #[test]
    fn too_many_places_are_refused_and_none_is_opened_twice() {
        let places = ["a", "b", "a"].map(PathBuf::from).to_vec();
        assert_eq!(each_once(places), ["a", "b"].map(PathBuf::from));
        assert!(at_most(MOST_WINDOWS, MOST_WINDOWS, "windows").is_ok());
        let why = at_most(3000, MOST_WINDOWS, "windows").unwrap_err().to_string();
        assert_eq!(why, "that would open 3000 windows, and 20 are the most at once");
    }

    #[test]
    fn only_drives_that_were_read_are_searched() {
        let drive = |volume: &str, state| VolumeStatus {
            volume: volume.into(),
            state,
            ..VolumeStatus::default()
        };
        let ask = |volumes: &[VolumeStatus]| {
            let mut errors = Vec::new();
            let roots = covered(volumes, &mut errors).map_err(|why| why.to_string());
            (roots, String::from_utf8(errors).unwrap())
        };
        let (ready, reading) = (drive("C:", VolumeState::Ready), drive("D:", VolumeState::Scanning));
        assert_eq!(
            ask(std::slice::from_ref(&ready)),
            (Ok(vec!["C:\\".into()]), String::new())
        );
        let still = "Instant search is still reading D:\\. Try again in a moment";
        assert_eq!(
            ask(&[ready, reading.clone()]),
            (Ok(vec!["C:\\".into()]), format!("gfiles: {still}\n"))
        );
        assert_eq!(ask(&[reading]).0, Err(still.into()));
        assert_eq!(ask(&[]).0, Err("Instant search has read no drive".into()));
    }

    #[test]
    fn places_with_a_name_go_to_gfiles_as_they_are() {
        for named in [
            "shell:Downloads",
            "SHELL:x",
            "~\\Music",
            "%TEMP%",
            "this-pc:",
            r"\\nas",
            r"\\nas\",
        ] {
            assert!(is_named_place(Path::new(named)), "{named}");
        }
        for path in ["C:\\x", "shell", "a:b", "ü", r"\\nas\films", r"\\?\C:\x"] {
            assert!(!is_named_place(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn what_steers_a_terminal_is_not_printed() {
        assert_eq!(shown("a\u{1b}[2Jb\u{9b}c\nd ü"), "a\u{FFFD}[2Jb\u{FFFD}c\u{FFFD}d ü");
    }

    #[test]
    fn only_a_command_line_for_the_terminal_is_one() {
        let args = |all: &[&str]| all.iter().map(OsString::from).collect::<Vec<_>>().into_iter();
        let left = asked(args(&["--cli", "state", "--json"])).unwrap();
        assert_eq!(left.collect::<Vec<_>>(), ["state", "--json"]);
        assert!(asked(args(&["C:\\--cli"])).is_none());
        assert!(asked(args(&[])).is_none());
    }
}
