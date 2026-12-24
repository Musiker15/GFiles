//! Finding `git` and running it.

use crate::repo::{Repo, Underway};
use glint_win::job_objects::Job;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// How long looking at a repository may take.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often a run looks whether it is still wanted.
const LOOKS: Duration = Duration::from_millis(50);
/// The most that is kept of what `git` says.
const MOST_SAID: usize = 64 << 20;
/// The most that is kept of what it reports while it works.
const MOST_REPORTED: usize = 256 * 1024;

/// Why something didn't work.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Someone stopped it.
    #[error("stopped")]
    Stopped,
    /// Looking took longer than it may.
    #[error("it took too long")]
    TimedOut,
    /// The settings of the repository lead to another computer, or can't be made harmless. It isn't looked at.
    #[error("its settings aren't safe to read")]
    Unsafe,
    /// Git is in the middle of a merge or the like, which switching branches would lose.
    #[error("{0:?} under way")]
    Underway(Underway),
    /// What isn't committed waits in the stash, because it couldn't be put back after this went wrong.
    #[error("{0}")]
    InStash(Box<Error>),
    /// The server wants someone to sign in, or doesn't let them.
    #[error("{0}")]
    SignIn(String),
    /// Changes that aren't committed would be lost.
    #[error("{0}")]
    Uncommitted(String),
    /// The repository belongs to somebody else, and Git won't touch it before someone says that is fine.
    #[error("{0}")]
    NotOurs(String),
    /// Both sides changed the same lines.
    #[error("{0}")]
    Conflict(String),
    /// What `git` says about anything else.
    #[error("{0}")]
    Said(String),
    /// It didn't start.
    #[error(transparent)]
    Start(#[from] io::Error),
}

/// How far `git` is with something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Its word for what it does, such as "Receiving objects".
    pub step: String,
    /// From 0 to 100.
    pub percent: u8,
}

/// The `git` that is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Git(pub(crate) PathBuf);

impl Git {
    /// The one that is on the `PATH`, or where its installer puts it.
    #[must_use]
    pub fn find() -> Option<Self> {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        // A relative part of the `PATH` would be looked up in whatever folder is current.
        let on_path = std::env::var_os("PATH").unwrap_or_default();
        let on_path = std::env::split_paths(&on_path)
            .filter(|dir| dir.is_absolute())
            .collect::<Vec<_>>();
        let installed = [
            var("ProgramFiles").map(|dir| dir.join(r"Git\cmd")),
            var("LOCALAPPDATA").map(|dir| dir.join(r"Programs\Git\cmd")),
            var("ProgramFiles(x86)").map(|dir| dir.join(r"Git\cmd")),
        ];
        on_path
            .into_iter()
            .chain(installed.into_iter().flatten())
            .map(|dir| dir.join("git.exe"))
            .find(|exe| exe.is_file())
            .map(Self)
    }

    /// Which it is, such as "2.56.1.windows.2".
    ///
    /// # Errors
    ///
    /// When it doesn't answer.
    pub fn version(&self) -> Result<String, Error> {
        let said = run(
            self.command(None).arg("--version"),
            Some(&AtomicBool::new(false)),
            Some(PATIENCE),
            &mut |_| {},
        )?;
        let said = lossy(&said);
        Ok(said
            .trim()
            .strip_prefix("git version ")
            .unwrap_or_else(|| said.trim())
            .to_owned())
    }

    /// `git` in `folder`, without a window and without asking anything in a console nobody sees.
    fn command(&self, folder: Option<&Path>) -> Command {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new(&self.0);
        if let Some(folder) = folder {
            command.current_dir(folder);
        }
        // What an outer `git` left behind, when GFiles was started by a hook or an alias.
        for name in [
            "GIT_CONFIG",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CONFIG_COUNT",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_OBJECT_DIRECTORY",
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_PREFIX",
            "GIT_COMMON_DIR",
            "GIT_NAMESPACE",
        ] {
            command.env_remove(name);
        }
        command
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env("GIT_EDITOR", "true")
            .env("GIT_PAGER", "cat")
            .stdin(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        command
    }

    /// Does `args` in `folder` as in a console, tells `progress` how far it is, and ends when `stop` is set. Without a
    /// `stop` it is done to its end, also when GFiles isn't: ending `git` while it changes files leaves them half done
    /// and the repository locked.
    ///
    /// # Errors
    ///
    /// When `git` says it didn't work, or it is stopped.
    pub(crate) fn doing(
        &self,
        folder: &Path,
        args: &[&OsStr],
        stop: Option<&AtomicBool>,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Vec<u8>, Error> {
        run(self.command(Some(folder)).args(args), stop, None, progress)
    }

    /// Asks `args` of no repository: `git` is where none is.
    ///
    /// # Errors
    ///
    /// As [`Self::reading`]'s.
    pub(crate) fn outside(&self, args: &[&OsStr], stop: &AtomicBool) -> Result<Vec<u8>, Error> {
        let mut command = self.command(self.0.parent());
        command.env("GIT_CEILING_DIRECTORIES", self.0.parent().unwrap_or(&self.0));
        run(command.args(args), Some(stop), Some(PATIENCE), &mut |_| {})
    }

    /// Asks `args` in `folder`, a folder of `repo`, without running anything that `repo` names: a repository that came in
    /// an archive can have programs in its settings, for filters, for hooks and for watching its files.
    ///
    /// # Errors
    ///
    /// When `git` says it didn't work, takes longer than ten seconds, `stop` is set, or the settings of `repo` aren't
    /// safe to read.
    pub(crate) fn reading(
        &self,
        repo: &Repo,
        folder: &Path,
        args: &[&OsStr],
        stop: &AtomicBool,
    ) -> Result<Vec<u8>, Error> {
        let mut settings: Vec<(OsString, &str)> = [
            ("core.fsmonitor", "false"),
            ("core.hooksPath", "NUL"),
            ("core.untrackedCache", "keep"),
            ("log.showSignature", "false"),
            ("log.follow", "false"),
            ("submodule.recurse", "false"),
            ("safe.bareRepository", "explicit"),
        ]
        .map(|(key, value)| (key.into(), value))
        .into();
        settings.extend(self.harmless(repo, stop)?);
        let mut command = self.command(Some(folder));
        // The repository that was looked through, and none that Git would find on its own in a folder below.
        command.env("GIT_DIR", &repo.own).env("GIT_WORK_TREE", &repo.root);
        command.env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (at, (key, value)) in settings.iter().enumerate() {
            command
                .env(format!("GIT_CONFIG_KEY_{at}"), key)
                .env(format!("GIT_CONFIG_VALUE_{at}"), value);
        }
        // Writes nothing, and fetches nothing that a partial clone lacks.
        command
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "none");
        run(command.args(args), Some(stop), Some(PATIENCE), &mut |_| {})
    }
}

/// What a thread has read so far.
type Kept = Arc<Mutex<Vec<u8>>>;

/// Runs `command` to its end, or ends it and what it started. Without a `stop` nothing ends it.
///
/// # Errors
///
/// When it doesn't start, says it failed, is stopped, or isn't done after `patience`.
fn run(
    command: &mut Command,
    stop: Option<&AtomicBool>,
    patience: Option<Duration>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Vec<u8>, Error> {
    /// How long what is still on its way is waited for once `git` is over. Something it left running, such as a server
    /// that a hook started, can hold the pipes open for good.
    const LAST_WORDS: Duration = Duration::from_millis(500);
    let began = Instant::now();
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Ends `git`'s own children with it, once this is dropped.
    let job = stop.and_then(|_| Job::ending().ok());
    if let Some(job) = &job {
        // One that is over already stays out.
        let _ = job.assign(&child);
    }
    let (tells, told) = mpsc::channel();
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(io::Error::from(io::ErrorKind::BrokenPipe).into());
    };
    let (said, reported) = (Kept::default(), Kept::default());
    let (keeps, words) = (said.clone(), reported.clone());
    let reading = [
        thread::Builder::new()
            .name("git-said".into())
            .spawn(move || at_most(out, MOST_SAID, &keeps))?,
        thread::Builder::new()
            .name("git-reported".into())
            .spawn(move || lines(err, &tells, &words))?,
    ];
    let mut last = None;
    let ended = loop {
        match told.recv_timeout(LOOKS) {
            // It says the same number many times over.
            Ok(now) if last.as_ref() != Some(&now) => {
                progress(now.clone());
                last = Some(now);
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(Duration::from_millis(1)),
        }
        if child.try_wait()?.is_some() {
            break None;
        }
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            break Some(Error::Stopped);
        }
        if patience.is_some_and(|patience| began.elapsed() > patience) {
            break Some(Error::TimedOut);
        }
    };
    if let Some(error) = ended {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let status = child.wait()?;
    let over = Instant::now();
    while !reading.iter().all(thread::JoinHandle::is_finished) && over.elapsed() < LAST_WORDS {
        thread::sleep(Duration::from_millis(5));
    }
    if patience.is_none() {
        // What it left running goes on, as it would in a console.
        std::mem::forget(job);
    }
    let take = |read: &Kept| std::mem::take(&mut *read.lock().unwrap_or_else(PoisonError::into_inner));
    let (said, reported) = (take(&said), take(&reported));
    if status.success() {
        Ok(said)
    } else {
        Err(why(&lossy(&reported), &lossy(&said)))
    }
}

/// Reads all of `from` and keeps the first `most` bytes: a pipe nobody reads would hold `git` up.
fn at_most(mut from: impl Read, most: usize, kept: &Kept) {
    let mut piece = vec![0; 64 * 1024];
    while let Ok(read @ 1..) = from.read(&mut piece) {
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        let room = most.saturating_sub(kept.len()).min(read);
        kept.extend_from_slice(piece.get(..room).unwrap_or_default());
    }
}

/// Reads what `git` reports line by line, tells how far it is, and keeps the rest.
fn lines(mut from: impl Read, tells: &mpsc::Sender<Progress>, kept: &Kept) {
    let (mut line, mut piece) = (Vec::new(), vec![0; 4096]);
    let ends = |line: &mut Vec<u8>| {
        let text = lossy(line);
        line.clear();
        if let Some(progress) = progress_of(&text) {
            // Nobody listens any more once it is stopped.
            let _ = tells.send(progress);
        } else if !text.trim().is_empty() {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            if kept.len() < MOST_REPORTED {
                kept.extend_from_slice(text.trim_end().as_bytes());
                kept.push(b'\n');
            }
        }
    };
    while let Ok(read @ 1..) = from.read(&mut piece) {
        for byte in piece.get(..read).unwrap_or_default() {
            match byte {
                b'\r' | b'\n' => ends(&mut line),
                _ if line.len() < MOST_REPORTED => line.push(*byte),
                _ => {}
            }
        }
    }
    ends(&mut line);
}

/// How far it is, from a line such as `Receiving objects:  45% (12/34), 1.2 MiB`.
fn progress_of(line: &str) -> Option<Progress> {
    let (step, rest) = line.split_once(':')?;
    let (percent, rest) = rest.split_once('%')?;
    let percent: u8 = percent.trim().parse().ok().filter(|percent| *percent <= 100)?;
    rest.trim_start().starts_with('(').then(|| Progress {
        step: step.trim().trim_start_matches("remote:").trim().to_owned(),
        percent,
    })
}

/// What went wrong, from what `git` reported and said.
fn why(reported: &str, said: &str) -> Error {
    let has = |words: &[&str]| words.iter().any(|words| reported.contains(words));
    let text = words_of(reported, said);
    if has(&["detected dubious ownership"]) {
        Error::NotOurs(text)
    } else if has(&[
        "Authentication failed",
        "could not read Username",
        "could not read Password",
        "Permission denied (publickey",
        "Repository not found",
        "The requested URL returned error: 403",
        "terminal prompts disabled",
    ]) {
        Error::SignIn(text)
    } else if has(&[
        "would be overwritten by",
        "Please commit your changes or stash them",
        "contains modified",
    ]) {
        Error::Uncommitted(text)
    } else if said.contains("CONFLICT") || has(&["CONFLICT", "you need to resolve your current index first"]) {
        Error::Conflict(text)
    } else {
        Error::Said(text)
    }
}

/// What of it is worth reading: the errors, or else the last lines.
fn words_of(reported: &str, said: &str) -> String {
    /// More would fill the window.
    const MOST_LINES: usize = 8;
    let without = |line: &str| {
        let line = line.trim();
        let line = line
            .strip_prefix("fatal: ")
            .or_else(|| line.strip_prefix("error: "))
            .unwrap_or(line);
        line.to_owned()
    };
    let bad = |line: &&str| {
        line.contains(crate::act::CLONED)
            || line.starts_with("fatal: ")
            || line.starts_with("error: ")
            || line.starts_with('\t')
    };
    let mut lines: Vec<String> = reported.lines().filter(bad).map(without).collect();
    if lines.is_empty() {
        let all = if reported.trim().is_empty() { said } else { reported };
        let all: Vec<&str> = all.lines().filter(|line| !line.trim().is_empty()).collect();
        lines = all
            .iter()
            .skip(all.len().saturating_sub(MOST_LINES))
            .copied()
            .map(without)
            .collect();
    }
    lines.truncate(MOST_LINES);
    lines.join("\n")
}

/// `bytes` to be read by people, or a name that is UTF-8 as Git keeps all names on Windows.
pub(crate) fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
