//! Runs a function of an extension in a process of its own, and answers what that process asks for: only what the person
//! allowed the extension, and only for what the function was called with.

use crate::manifest::{is_inside, is_script};
use crate::reach::Reach;
use crate::wire::{Answer, Ask, Done, MOST_BODY, Start, send, take};
use crate::{Error, Installed, Reads, Rights, net, worker};
use glint_win::job_objects::Job as Limits;
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The most memory of the process.
const MEMORY: usize = 512 << 20;
/// How long a preview may take. Someone waits for it, and nothing says that it runs.
const PREVIEW: Duration = Duration::from_secs(10);
/// How often it is looked at whether it has to end.
const LOOKS: Duration = Duration::from_millis(25);
/// Windows' `CREATE_NO_WINDOW`.
const NO_WINDOW: u32 = 0x0800_0000;
/// The most bytes of what is shown.
const MOST_SHOWN: usize = 1 << 20;
/// The most bytes of a notice.
const MOST_SAID: usize = 1000;
/// The most bytes that are kept of its log.
const MOST_LOG: usize = 256 << 10;
/// The most entries of a folder it is told.
const MOST_LISTED: usize = 100_000;

/// Something selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Where it is.
    pub path: PathBuf,
    /// Whether it is a folder.
    pub folder: bool,
    /// Its size, where it is known.
    pub size: u64,
}

/// What of an extension runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// The command with this id.
    Command(&'a str),
    /// The preview with this id, of the one item.
    Preview(&'a str),
}

/// One run.
#[derive(Clone, Copy, Debug)]
pub struct Job<'a> {
    /// The extension.
    pub extension: &'a Installed,
    /// What of it.
    pub part: Part<'a>,
    /// What is selected.
    pub items: &'a [Item],
    /// The folder shown, if it is one on a disk.
    pub folder: Option<&'a Path>,
    /// The code of the window's language.
    pub language: &'a str,
    /// Folders in which it writes nothing, whatever is shown.
    pub closed: &'a [PathBuf],
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// What a command says when it is done.
    pub message: Option<String>,
    /// What a preview shows, as Markdown.
    pub markdown: String,
    /// The preview goes on after that.
    pub more: bool,
    /// The text for the clipboard.
    pub copied: Option<String>,
    /// The files and folders it made.
    pub made: Vec<PathBuf>,
}

/// Runs `job` until it is done or `stop` is set, and says through `progress` how far it is. What it writes to its log goes
/// to `log`, whether it works or not.
///
/// # Errors
///
/// When it throws, takes too long, or its process can't be started or ends.
pub fn run(job: &Job<'_>, stop: &AtomicBool, progress: &dyn Fn(f64, f64), log: &mut String) -> Result<Outcome, Error> {
    run_with(&std::env::current_exe()?, job, stop, progress, log)
}

/// [`run`] in a process of the program `exe`.
///
/// # Errors
///
/// As [`run`]'s.
pub fn run_with(
    exe: &Path,
    job: &Job<'_>,
    stop: &AtomicBool,
    progress: &dyn Fn(f64, f64),
    log: &mut String,
) -> Result<Outcome, Error> {
    let mut command = Command::new(exe);
    let mut child = command
        .creation_flags(NO_WINDOW)
        .arg(worker::WORD)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // None of the program's own variables may tell it more than it was allowed.
        .env_clear()
        .envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)))
        .spawn()?;
    // Within its limits before it is told anything: it does nothing until then.
    let limits = Limits::limited(MEMORY).and_then(|limits| limits.assign(&child).map(|()| limits));
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (Ok(_limits), Some((to, from))) = (limits, pipes) else {
        end(&mut child);
        return Err(io::Error::other("its process couldn't be limited").into());
    };
    let child = Mutex::new(child);
    let ending = || end(&mut child.lock().unwrap_or_else(PoisonError::into_inner));
    let done = watched(job.part, stop, &ending, || serve(job, from, to, stop, progress, log));
    ending();
    done
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// What `work` gives. `end` is called when that takes too long or `stop` is set, and `work` then fails.
///
/// # Errors
///
/// As `work`'s, or why it was ended.
pub(crate) fn watched(
    part: Part<'_>,
    stop: &AtomicBool,
    end: &(dyn Fn() + Sync),
    work: impl FnOnce() -> Result<Outcome, Error>,
) -> Result<Outcome, Error> {
    let done = AtomicBool::new(false);
    let until = matches!(part, Part::Preview(_)).then(|| Instant::now() + PREVIEW);
    let worked = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                if stop.load(Ordering::SeqCst) || until.is_some_and(|until| Instant::now() > until) {
                    return end();
                }
                std::thread::sleep(LOOKS);
            }
        });
        let worked = work();
        done.store(true, Ordering::SeqCst);
        worked
    });
    match worked {
        Err(_) if stop.load(Ordering::SeqCst) => Err(Error::Cancelled),
        worked => worked,
    }
}

/// What a run may do, and what it did.
struct Broker<'a> {
    job: &'a Job<'a>,
    rights: Rights,
    reach: Reach,
    outcome: Outcome,
    stop: &'a AtomicBool,
    progress: &'a dyn Fn(f64, f64),
    log: &'a mut String,
}

/// Has the process at the other end of the two pipes do `job`, and answers it.
///
/// # Errors
///
/// What the extension threw, or that its process is gone.
pub(crate) fn serve(
    job: &Job<'_>,
    mut from: impl Read,
    mut to: impl Write,
    stop: &AtomicBool,
    progress: &dyn Fn(f64, f64),
    log: &mut String,
) -> Result<Outcome, Error> {
    let gone = |_: io::Error| Error::Stopped;
    let (table, id) = match job.part {
        Part::Command(id) => ("commands", id),
        Part::Preview(id) => ("previews", id),
    };
    let paths: Vec<PathBuf> = job.items.iter().map(|item| item.path.clone()).collect();
    let (rights, reach) = match job.part {
        Part::Command(_) => {
            let rights = job.extension.manifest.rights.clone();
            let reach = Reach::new(rights.read, rights.write, &paths, job.folder)
                .closed(job.closed.iter().cloned())
                .marked(!rights.hosts.is_empty());
            (rights, reach)
        }
        // It runs for each file someone selects, so it gets that file and nothing else.
        Part::Preview(_) => (Rights::default(), Reach::new(Reads::Selection, false, &paths, None)),
    };
    let start = Start {
        table: table.into(),
        id: id.into(),
        main: job.extension.manifest.main.clone(),
        context: context(job)?,
        language: job.language.into(),
    };
    send(&mut to, &start, &[]).map_err(|error| match error.kind() {
        io::ErrorKind::InvalidInput => Error::TooMany,
        _ => gone(error),
    })?;
    let mut broker = Broker {
        job,
        rights,
        reach,
        outcome: Outcome::default(),
        stop,
        progress,
        log,
    };
    loop {
        let (ask, body) = take::<Ask>(&mut from).map_err(gone)?;
        if let Ask::Done(done) = ask {
            return broker.finish(done);
        }
        let (answer, body) = match broker.answer(ask, body) {
            Ok((value, body)) => (Answer::Here(value), body),
            Err(why) => (Answer::No(why), Vec::new()),
        };
        let sent = match send(&mut to, &answer, &body) {
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                send(&mut to, &Answer::No("too much for one answer".into()), &[])
            }
            sent => sent,
        };
        sent.map_err(gone)?;
    }
}

/// What the function is given.
///
/// # Errors
///
/// When a path is no text, which JavaScript couldn't name.
fn context(job: &Job<'_>) -> Result<Value, Error> {
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::Threw(["not a name in Unicode: ", &path.display().to_string()].concat()))
    };
    let items = job.items.iter().map(|item| {
        let path = text(&item.path)?;
        Ok(about(&path, item.folder, item.size))
    });
    let items = items.collect::<Result<Vec<Value>, Error>>()?;
    let folder = job.folder.map(text).transpose()?;
    Ok(match job.part {
        Part::Command(_) => json!({ "folder": folder, "items": items }),
        Part::Preview(_) => json!({ "item": items.first() }),
    })
}

/// A file or folder as JavaScript is told of it.
fn about(path: &str, folder: bool, size: u64) -> Value {
    let name = path.rsplit('\\').next().unwrap_or(path);
    let ending = match name.rsplit_once('.') {
        Some((stem, ending)) if !folder && !stem.is_empty() => ending.to_lowercase(),
        _ => String::new(),
    };
    json!({ "path": path, "name": name, "ending": ending, "folder": folder, "size": size })
}

type Answered = Result<(Value, Vec<u8>), String>;

impl Broker<'_> {
    ///
    /// # Errors
    ///
    /// When it isn't allowed or doesn't work, and why.
    fn answer(&mut self, ask: Ask, body: Vec<u8>) -> Answered {
        let done = |()| (Value::Null, Vec::new());
        let bytes = |bytes| (Value::Null, bytes);
        match ask {
            Ask::Script(name) if is_script(&name) => self.own(&name).map(bytes),
            Ask::Asset(name) => self.own(&name).map(bytes),
            Ask::Script(name) => Err(["not a script: ", &name].concat()),
            Ask::Read { path, most } => self.reach.read(&path, most).map(bytes),
            Ask::List(path) => {
                let found = self.reach.list(&path, MOST_LISTED)?;
                let found = found.iter().map(|(path, folder, size)| about(path, *folder, *size));
                Ok((found.collect(), Vec::new()))
            }
            Ask::Write(path) => self.reach.write(&path, &body).map(done),
            Ask::MakeFolder(path) => self.reach.make_folder(&path).map(done),
            Ask::Rename { path, name } => {
                let now = self.reach.rename(&path, &name)?;
                Ok((now.into(), Vec::new()))
            }
            Ask::Fetch(what) => {
                let answer = net::ask(&what, body, &self.rights.hosts, MOST_BODY, self.stop);
                let answer = answer.map_err(|error| error.to_string())?;
                let headers: serde_json::Map<String, Value> = answer
                    .headers
                    .into_iter()
                    .map(|(name, value)| (name, value.into()))
                    .collect();
                Ok((json!({ "status": answer.status, "headers": headers }), answer.body))
            }
            Ask::Copy if self.rights.clipboard => {
                self.outcome.copied = Some(String::from_utf8(body).map_err(|error| error.to_string())?);
                Ok(done(()))
            }
            Ask::Copy => Err("not allowed to use the clipboard".into()),
            Ask::Progress { done: far, total } => {
                (self.progress)(far, total);
                Ok(done(()))
            }
            Ask::Log => {
                if self.log.len() + body.len() < MOST_LOG {
                    self.log.push_str(&String::from_utf8(body).unwrap_or_default());
                    self.log.push('\n');
                }
                Ok(done(()))
            }
            Ask::Done(_) => Err("not a question".into()),
        }
    }

    /// One of the extension's own files.
    ///
    /// # Errors
    ///
    /// When it is none of them, or can't be read.
    fn own(&self, name: &str) -> Result<Vec<u8>, String> {
        if !is_inside(name) {
            return Err(["not one of its files: ", name].concat());
        }
        let path = self.job.extension.folder.join(name.split('/').collect::<PathBuf>());
        let file = fs::File::open(path).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        let read = file.take(MOST_BODY as u64).read_to_end(&mut bytes);
        read.map_err(|error| error.to_string())?;
        Ok(bytes)
    }

    /// What came of it all.
    ///
    /// # Errors
    ///
    /// What it threw.
    fn finish(self, done: Done) -> Result<Outcome, Error> {
        if let Some(threw) = done.threw {
            return Err(Error::Threw(cut(&threw, MOST_SAID).0));
        }
        let mut outcome = self.outcome;
        outcome.made = self.reach.made.into_iter().map(|made| made.shown).collect();
        let part = |name: &str| done.value.get(name).and_then(Value::as_str);
        match self.job.part {
            Part::Command(_) => {
                let said = done.value.as_str().or_else(|| part("message"));
                outcome.message = said.map(|said| cut(said, MOST_SAID).0);
            }
            Part::Preview(_) => {
                let (shown, more) = match (part("markdown"), part("text").or_else(|| done.value.as_str())) {
                    (Some(markdown), _) => cut(markdown, MOST_SHOWN),
                    (None, Some(text)) => {
                        let (text, more) = cut(text, MOST_SHOWN);
                        (fenced(&text, part("language").unwrap_or("")), more)
                    }
                    (None, None) => (String::new(), false),
                };
                outcome.markdown = shown;
                outcome.more = more;
            }
        }
        Ok(outcome)
    }
}

/// The start of `text`, at most `most` bytes, and whether it goes on.
fn cut(text: &str, most: usize) -> (String, bool) {
    if text.len() <= most {
        return (text.to_owned(), false);
    }
    let mut end = 0;
    let start = text.chars().take_while(|c| {
        end += c.len_utf8();
        end <= most
    });
    (start.collect(), true)
}

/// `text` as code in Markdown, whatever is in it.
pub(crate) fn fenced(text: &str, language: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    let language: String = language
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '#'))
        .collect();
    [
        &fence,
        language.as_str(),
        "\n",
        text.trim_end_matches('\n'),
        "\n",
        &fence,
        "\n",
    ]
    .concat()
}
