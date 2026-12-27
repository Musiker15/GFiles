//! Has a process of its own do the work, and puts what it made in its place.

use crate::trouble::{Trouble, What};
use crate::wire::{Ask, Asked, Facts, File, MOST_FILE, Say, Work, send, take, take_file, take_length};
use crate::worker;
use glint_core::actions::{self, Batch, Job, Output, Progress, Report};
use glint_model::english;
use glint_model::i18n;
use glint_win::job_objects::Job as Limits;
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// `CREATE_NO_WINDOW`.
const NO_WINDOW: u32 = 0x0800_0000;
/// The most memory the process gets.
const MEMORY: usize = 4 << 30;
/// Windows' `ERROR_SHARING_VIOLATION`.
const IN_USE: i32 = 32;
/// How long it may take to make a file one that can be shown. It is asked for each that someone selects.
const SHOWN: Duration = Duration::from_secs(30);
/// How often a file that another program has for itself is tried, a tenth of a second apart. A search or a backup is
/// soon done with it.
const TRIES: u32 = 20;
/// How often it is looked whether it is to stop.
const LOOKS: Duration = Duration::from_millis(50);

/// Why a PDF wasn't made, said in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// One of the files can't be used. Holds its name where there are several.
    #[error("{}", of(name.as_deref(), *what))]
    File {
        /// The file's name.
        name: Option<String>,
        /// What is wrong with it.
        what: What,
    },
    /// The process ended before it was done: out of memory, most likely.
    #[error("{}", said(english!("GFiles couldn't work with this PDF"), &[]))]
    Ended,
    /// It was stopped, which is never shown.
    #[error("{}", glint_core::cancel::CANCELLED)]
    Cancelled,
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Error {
    /// What is wrong with a file, if that is it.
    #[must_use]
    pub fn what(&self) -> Option<What> {
        match self {
            Self::File { what, .. } => Some(*what),
            _ => None,
        }
    }
}

fn said(text: &'static str, with: &[(&str, &str)]) -> String {
    i18n::t(i18n::current(), text, with).into_owned()
}

fn of(name: Option<&str>, what: What) -> String {
    let why = what.to_string();
    match name {
        Some(name) => said(english!("{name}: {error}"), &[("name", name), ("error", &why)]),
        None => why,
    }
}

impl std::fmt::Display for What {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&said(
            match self {
                Self::NotPdf => english!("This isn't a PDF"),
                Self::Damaged => english!("The PDF is damaged and can't be read"),
                Self::Password { wrong: false } => english!("The PDF needs a password"),
                Self::Password { wrong: true } => english!("The password is wrong"),
                Self::Restricted => english!("The PDF allows changes only with its owner's password"),
                Self::Unsupported => english!("The PDF is locked in a way that GFiles doesn't know"),
                Self::TooBig => english!("The PDF is too big"),
                Self::BadPassword => english!("A PDF can't have this password"),
                Self::NoPages => english!("The PDF doesn't have these pages"),
                Self::NotSmaller => english!("The PDF can't be made smaller this way"),
            },
            &[],
        ))
    }
}

/// A PDF to work with.
#[derive(Clone, Debug)]
pub struct Source {
    /// Where it is.
    pub path: PathBuf,
    /// What opens it, if something was typed.
    pub password: Option<Zeroizing<String>>,
}

impl Source {
    /// One without a password.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            password: None,
        }
    }
}

/// Something to do.
#[derive(Clone, Debug)]
pub struct Task {
    /// With these.
    pub sources: Vec<Source>,
    /// What.
    pub work: Work,
    /// What the files that come of it are called, in their order. They go beside the first of the sources.
    pub names: Vec<String>,
}

/// What `source` is.
///
/// # Errors
///
/// When it can't be read, or needs a password that is missing or wrong.
pub fn look(source: &Source, stop: &AtomicBool) -> Result<Facts, Error> {
    look_with(&std::env::current_exe()?, source, stop)
}

/// [`look`] in a process of the program `exe`.
///
/// # Errors
///
/// As [`look`]'s.
pub fn look_with(exe: &Path, source: &Source, stop: &AtomicBool) -> Result<Facts, Error> {
    let mut facts = None;
    ask(
        exe,
        std::slice::from_ref(source),
        Asked::Facts,
        None,
        stop,
        &mut |say, _| {
            if let Say::Facts(these) = say {
                facts = Some(*these);
            }
            Ok(())
        },
    )?;
    facts.ok_or(Error::Ended)
}

/// `source` as a PDF without a password that any program can show, for the window alone: it isn't written anywhere.
///
/// # Errors
///
/// When it can't be read, needs a password that is missing or wrong, or takes too long.
pub fn plain(source: &Source) -> Result<Vec<u8>, Error> {
    plain_with(&std::env::current_exe()?, source)
}

/// [`plain`] in a process of the program `exe`.
///
/// # Errors
///
/// As [`plain`]'s.
pub fn plain_with(exe: &Path, source: &Source) -> Result<Vec<u8>, Error> {
    let mut made = Vec::new();
    let sources = std::slice::from_ref(source);
    ask(
        exe,
        sources,
        Asked::Plain,
        Some(SHOWN),
        &AtomicBool::new(false),
        &mut |say, mut from| {
            if matches!(say, Say::Made) {
                made = take_file(&mut from, u64::MAX)?;
            }
            Ok(())
        },
    )?;
    Ok(made)
}

/// Does `tasks`, one after the other. What is made goes beside what it is made of, and nothing is written over.
///
/// # Errors
///
/// When a task has no files.
pub fn make(tasks: &[Task], stop: &AtomicBool, progress: &(dyn Fn(Progress) + Sync)) -> Result<Report, actions::Error> {
    let exe = std::env::current_exe().unwrap_or_default();
    make_with(&exe, tasks, stop, progress)
}

/// [`make`] in processes of the program `exe`.
///
/// # Errors
///
/// As [`make`]'s.
pub fn make_with(
    exe: &Path,
    tasks: &[Task],
    stop: &AtomicBool,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Report, actions::Error> {
    let jobs: Vec<Job> = tasks
        .iter()
        .map(|task| Job {
            inputs: task.sources.iter().map(|source| source.path.clone()).collect(),
        })
        .collect();
    let batch = Batch {
        owner: 0,
        tag: "pdf",
        at_once: 1,
        stop,
    };
    let beside = Output::Beside { suffix: String::new() };
    actions::run(&batch, &jobs, &beside, progress, |job, part, folder| {
        let task = jobs
            .iter()
            .position(|other| std::ptr::eq(other, job))
            .and_then(|at| tasks.get(at))
            .ok_or(Error::Ended)?;
        one(exe, task, stop, part, folder)
    })
}

/// Does one, into `folder`.
///
/// # Errors
///
/// When one of its files can't be used, or what is made can't be written.
fn one(exe: &Path, task: &Task, stop: &AtomicBool, part: &dyn Fn(f32), folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut made = Vec::new();
    let work = Asked::Files(task.work.clone());
    ask(exe, &task.sources, work, None, stop, &mut |say, mut from| {
        match say {
            Say::Progress(far) => part(*far),
            Say::Made => {
                let name = task.names.get(made.len()).ok_or(io::ErrorKind::InvalidData)?;
                let path = folder.join(name);
                let length = take_length(&mut from, u64::MAX)?;
                let mut to = fs::File::create_new(&path)?;
                if io::copy(&mut Read::take(&mut from, length), &mut to)? < length {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                made.push(path);
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(made)
}

/// What hears each answer, and takes what follows it.
type Hear<'a> = &'a mut dyn FnMut(&Say, &mut dyn Read) -> io::Result<()>;

/// Opens the file at `path`, also when another program has it for itself just now.
///
/// # Errors
///
/// When it can't be opened, or not soon.
fn open(path: &Path) -> io::Result<fs::File> {
    let mut tries = 0;
    loop {
        match fs::File::open(path) {
            Err(error) if error.raw_os_error() == Some(IN_USE) && tries < TRIES => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Has a process of `exe` do `work` with `sources`, for no longer than `most`.
///
/// # Errors
///
/// When it can't be started, a file can't be read or used, or it ends early.
fn ask(
    exe: &Path,
    sources: &[Source],
    work: Asked,
    most: Option<Duration>,
    stop: &AtomicBool,
    hear: Hear<'_>,
) -> Result<(), Error> {
    let until = most.map(|most| Instant::now() + most);
    let mut command = Command::new(exe);
    let mut child = command
        .creation_flags(NO_WINDOW)
        .arg(worker::WORD)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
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
    let done = AtomicBool::new(false);
    let ended = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::SeqCst) {
                if stop.load(Ordering::SeqCst) || until.is_some_and(|until| Instant::now() > until) {
                    return end(&mut child.lock().unwrap_or_else(PoisonError::into_inner));
                }
                std::thread::sleep(LOOKS);
            }
        });
        let ended = talk(sources, work, to, from, hear);
        done.store(true, Ordering::SeqCst);
        ended
    });
    end(&mut child.lock().unwrap_or_else(PoisonError::into_inner));
    match ended {
        Err(_) if stop.load(Ordering::SeqCst) => Err(Error::Cancelled),
        ended => ended,
    }
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Tells the process at the other end of the two pipes what to do, and hears its answers until it is done.
///
/// # Errors
///
/// When a file can't be read or used, or the process is gone.
pub(crate) fn talk(
    sources: &[Source],
    work: Asked,
    to: impl Write,
    from: impl Read,
    hear: Hear<'_>,
) -> Result<(), Error> {
    let gone = |_: io::Error| Error::Ended;
    let trouble = |Trouble { what, file }| {
        let source = sources.get(file).filter(|_| sources.len() > 1);
        Error::File {
            name: source.and_then(|source| Some(source.path.file_name()?.display().to_string())),
            what,
        }
    };
    let mut to = BufWriter::new(to);
    let files = sources.iter().map(|source| File {
        name: source
            .path
            .file_stem()
            .map(|name| name.display().to_string())
            .unwrap_or_default(),
        password: source.password.clone(),
    });
    let ask = Ask {
        work,
        files: files.collect(),
    };
    send(&mut to, &ask).map_err(gone)?;
    for (at, source) in sources.iter().enumerate() {
        let mut file = open(&source.path)?;
        let length = file.metadata()?.len();
        if length > MOST_FILE {
            return Err(trouble(Trouble {
                what: What::TooBig,
                file: at,
            }));
        }
        to.write_all(&length.to_le_bytes()).map_err(gone)?;
        if io::copy(&mut (&mut file).take(length), &mut to).map_err(gone)? < length {
            // Someone writes to it.
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
    }
    to.flush().map_err(gone)?;
    let mut from = BufReader::new(from);
    loop {
        let say: Say = take(&mut from).map_err(gone)?;
        match say {
            Say::Done => return Ok(()),
            Say::Trouble(why) => return Err(trouble(why)),
            other => {
                hear(&other, &mut from)?;
                if matches!(other, Say::Facts(_)) {
                    return Ok(());
                }
            }
        }
    }
}
