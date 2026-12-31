//! Has a process of its own read a model.

use crate::soup::Model;
use crate::trouble::Trouble;
use crate::worker::{self, Said};
use glint_model::{english, i18n};
use glint_win::job_objects::Job;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// `CREATE_NO_WINDOW` and `BELOW_NORMAL_PRIORITY_CLASS`.
const FLAGS: u32 = 0x0800_0000 | 0x0000_4000;
/// The most memory the process gets.
const MEMORY: usize = 4 << 30;
/// How long it may take.
const LONGEST: Duration = Duration::from_secs(120);
/// How often it is looked whether it still is waited for.
const LOOKS: Duration = Duration::from_millis(50);
/// Of what it says before the triangles no more is read.
const MOST_SAID: u64 = 1 << 20;

/// Why a model wasn't read, said in the interface's language.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Something is wrong with it.
    #[error(transparent)]
    Trouble(#[from] TroubleError),
    /// The process ended before it was done, or took too long.
    #[error("{}", i18n::t(i18n::current(), english!("This 3D model takes too much memory or time to be read."), &[]))]
    Ended,
    /// Nobody waits for it any more.
    #[error("Nobody waits for it any more.")]
    Cancelled,
    /// The process couldn't be started.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What is wrong with a model, as an error.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct TroubleError(pub Trouble);

impl Error {
    /// What is wrong with the model, if that is it.
    #[must_use]
    pub fn trouble(&self) -> Option<&Trouble> {
        match self {
            Self::Trouble(TroubleError(trouble)) => Some(trouble),
            _ => None,
        }
    }
}

/// Reads the model at `path`, for as long as it `goes_on`.
///
/// # Errors
///
/// When it can't be shown.
pub fn read(path: &Path, goes_on: impl Fn() -> bool) -> Result<Model, Error> {
    read_with(&std::env::current_exe()?, path, goes_on)
}

/// [`read`] in a process of the program `exe`.
///
/// # Errors
///
/// As [`read`]'s.
pub fn read_with(exe: &Path, path: &Path, goes_on: impl Fn() -> bool) -> Result<Model, Error> {
    let path = std::path::absolute(path)?;
    let mut child = Command::new(exe)
        .creation_flags(FLAGS)
        .arg(worker::WORD)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear()
        .envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)))
        .spawn()?;
    // Within its limits before it is told what to read. It ends with the job, whichever way this is left.
    let job = Job::limited(MEMORY).and_then(|job| job.assign(&child).map(|()| job));
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (Ok(job), Some((mut to, from))) = (job, pipes) else {
        let _ = child.kill();
        return Err(io::Error::other("its process couldn't be limited").into());
    };
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    let mut line = serde_json::to_vec(&units).map_err(io::Error::from)?;
    line.push(b'\n');
    if to.write_all(&line).and_then(|()| to.flush()).is_err() {
        return Err(Error::Ended);
    }
    let (told, hearing) = mpsc::channel();
    std::thread::Builder::new()
        .name("model-reader".to_owned())
        .spawn(move || drop(told.send(heard(BufReader::with_capacity(1 << 18, from)))))?;
    let until = Instant::now() + LONGEST;
    let answer = loop {
        match hearing.recv_timeout(LOOKS) {
            Ok(answer) => break answer.map_err(|_| Error::Ended),
            Err(RecvTimeoutError::Timeout) if !goes_on() => break Err(Error::Cancelled),
            Err(RecvTimeoutError::Timeout) if Instant::now() < until => {}
            Err(_) => break Err(Error::Ended),
        }
    };
    drop(job);
    let _ = child.kill();
    let _ = child.wait();
    Ok(answer?.map_err(TroubleError)?)
}

/// What the process says.
///
/// # Errors
///
/// When it ends before it is done.
pub(crate) fn heard(mut from: impl BufRead) -> io::Result<Result<Model, Trouble>> {
    let mut line = Vec::new();
    (&mut from).take(MOST_SAID).read_until(b'\n', &mut line)?;
    let (facts, count, has_colors) = match serde_json::from_slice(&line)? {
        Said::Trouble(trouble) => return Ok(Err(trouble)),
        Said::Model {
            facts,
            triangles,
            has_colors,
        } => (facts, triangles, has_colors),
    };
    if count > crate::MOST_TRIANGLES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut triangles = Vec::with_capacity(count);
    let mut bytes = [0; 36];
    for _ in 0..count {
        from.read_exact(&mut bytes)?;
        let mut numbers = bytes.as_chunks().0.iter().map(|bytes| f32::from_le_bytes(*bytes));
        // It is drawn with what is within a ball of one.
        let mut number = || numbers.next().filter(|at| at.abs() <= 1.01).unwrap_or(0.);
        triangles.push([(); 3].map(|()| [(); 3].map(|()| number())));
    }
    let colored = if has_colors { count } else { 0 };
    let mut colors = Vec::with_capacity(colored);
    for _ in 0..colored {
        let mut color = [0; 4];
        from.read_exact(&mut color)?;
        let [has, red, green, blue] = color;
        colors.push((has != 0).then_some([red, green, blue]));
    }
    Ok(Ok(Model {
        facts,
        triangles,
        colors,
    }))
}
