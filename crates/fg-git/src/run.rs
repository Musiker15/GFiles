//! Finding `git` and running it.

use crate::repo::Repo;
use glint_win::job_objects::Job;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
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
    /// It was stopped, or took longer than it may.
    #[error("stopped")]
    Stopped,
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
            &AtomicBool::new(false),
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

    /// Does `args` in `folder` as in a console, tells `progress` how far it is, and ends when `stop` is set.
    ///
    /// # Errors
    ///
    /// When `git` says it didn't work, or it is stopped.
    pub(crate) fn doing(
        &self,
        folder: &Path,
        args: &[&OsStr],
        stop: &AtomicBool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Vec<u8>, Error> {
        run(self.command(Some(folder)).args(args), stop, None, progress)
    }

    /// Asks `args` in `folder`, a folder of `repo`, without running anything that `repo` names: a repository that came in
    /// an archive can have programs in its settings, for filters, for hooks and for watching its files.
    ///
    /// # Errors
    ///
    /// When `git` says it didn't work, takes longer than ten seconds, or `stop` is set.
    pub(crate) fn reading(
        &self,
        repo: &Repo,
        folder: &Path,
        args: &[&OsStr],
        stop: &AtomicBool,
    ) -> Result<Vec<u8>, Error> {
        let mut command = self.command(Some(folder));
        let mut settings: Vec<(OsString, &str)> = [
            ("core.fsmonitor", "false"),
            ("core.hooksPath", "NUL"),
            ("core.untrackedCache", "keep"),
            ("log.showSignature", "false"),
            ("log.follow", "false"),
            ("submodule.recurse", "false"),
        ]
        .map(|(key, value)| (key.into(), value))
        .into();
        for driver in self.own_filters(repo, stop)? {
            for (what, value) in [("clean", ""), ("smudge", ""), ("process", ""), ("required", "false")] {
                let mut key = driver.clone();
                key.push(what);
                settings.push((key, value));
            }
        }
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
        run(command.args(args), stop, Some(PATIENCE), &mut |_| {})
    }

    /// The filters that the settings of `repo` itself name, each as `filter.<name>.`. Those of the person stay: Git LFS
    /// is one.
    ///
    /// # Errors
    ///
    /// When its settings can't be read.
    fn own_filters(&self, repo: &Repo, stop: &AtomicBool) -> Result<Vec<OsString>, Error> {
        use std::os::windows::ffi::OsStringExt as _;
        let mut command = self.command(Some(&repo.root));
        // Reading settings runs nothing.
        command.args(["config", "--list", "--show-scope", "--name-only", "-z", "--includes"]);
        let said = run(&mut command, stop, Some(PATIENCE), &mut |_| {})?;
        let mut parts = said.split(|byte| *byte == 0);
        let mut found = Vec::new();
        while let (Some(scope), Some(key)) = (parts.next(), parts.next()) {
            let own = matches!(scope, b"local" | b"worktree" | b"command");
            let Some(end) = key.iter().rposition(|byte| *byte == b'.') else {
                continue;
            };
            let driver = key.get(..=end).unwrap_or_default();
            if own
                && driver.len() > 7
                && driver
                    .get(..7)
                    .is_some_and(|start| start.eq_ignore_ascii_case(b"filter."))
            {
                // A name that isn't UTF-8 can't be given back to `git` in the environment.
                let units: Vec<u16> = lossy(driver).encode_utf16().collect();
                let driver = OsString::from_wide(&units);
                if !found.contains(&driver) {
                    found.push(driver);
                }
            }
        }
        Ok(found)
    }
}

/// Runs `command` to its end, or ends it and what it started.
///
/// # Errors
///
/// When it doesn't start, says it failed, is stopped, or isn't done after `patience`.
fn run(
    command: &mut Command,
    stop: &AtomicBool,
    patience: Option<Duration>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Vec<u8>, Error> {
    let began = Instant::now();
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Ends `git`'s own children with it, once this is dropped.
    let job = Job::ending().ok();
    if let Some(job) = &job {
        // One that is over already stays out.
        let _ = job.assign(&child);
    }
    let (tells, told) = mpsc::channel();
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(io::Error::from(io::ErrorKind::BrokenPipe).into());
    };
    let said = thread::Builder::new()
        .name("git-said".into())
        .spawn(move || at_most(out, MOST_SAID))?;
    let reported = thread::Builder::new()
        .name("git-reported".into())
        .spawn(move || lines(err, &tells))?;
    let mut last = None;
    let stopped = loop {
        match told.recv_timeout(LOOKS) {
            // It says the same number many times over.
            Ok(now) if last.as_ref() != Some(&now) => {
                progress(now.clone());
                last = Some(now);
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            // It has closed its end: it is over, or about to be.
            Err(RecvTimeoutError::Disconnected) => break false,
        }
        if stop.load(Ordering::Relaxed) || patience.is_some_and(|patience| began.elapsed() > patience) {
            break true;
        }
    };
    if stopped {
        let _ = child.kill();
    }
    let status = child.wait()?;
    // Something it left running can hold the pipes open.
    drop(job);
    let said = said.join().unwrap_or_default();
    let reported = reported.join().unwrap_or_default();
    if stopped {
        Err(Error::Stopped)
    } else if status.success() {
        Ok(said)
    } else {
        Err(why(&reported, &lossy(&said)))
    }
}

/// Reads all of `from` and keeps the first `most` bytes: a pipe nobody reads would hold `git` up.
fn at_most(mut from: impl Read, most: usize) -> Vec<u8> {
    let (mut kept, mut piece) = (Vec::new(), vec![0; 64 * 1024]);
    while let Ok(read @ 1..) = from.read(&mut piece) {
        let room = most.saturating_sub(kept.len()).min(read);
        kept.extend_from_slice(piece.get(..room).unwrap_or_default());
    }
    kept
}

/// Reads what `git` reports line by line, tells how far it is, and keeps the rest.
fn lines(mut from: impl Read, tells: &mpsc::Sender<Progress>) -> String {
    let (mut kept, mut line, mut piece) = (String::new(), Vec::new(), vec![0; 4096]);
    let mut ends = |line: &mut Vec<u8>| {
        let text = lossy(line);
        line.clear();
        if let Some(progress) = progress_of(&text) {
            // Nobody listens any more once it is stopped.
            let _ = tells.send(progress);
        } else if !text.trim().is_empty() && kept.len() < MOST_REPORTED {
            kept.push_str(text.trim_end());
            kept.push('\n');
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
    kept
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
    let bad = |line: &&str| line.starts_with("fatal: ") || line.starts_with("error: ") || line.starts_with('\t');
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
