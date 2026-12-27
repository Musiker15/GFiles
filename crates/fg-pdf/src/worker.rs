//! The process that reads the PDFs: this program, started again with one word. It gets their bytes and gives back those
//! of the new ones. It opens no file itself and has the right to write none, whatever is in a PDF.

use crate::document::{self, Lock, Opened};
use crate::trouble::{Trouble, What};
use crate::wire::{Ask, Asked, Facts, MOST_FILE, Say, Work, send, take, take_file};
use crate::{combine, pages, smaller};
use glint_win::security::lower_integrity;
use std::ffi::OsStr;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::sync::{Mutex, PoisonError};

/// The word this program is started with to be it.
pub(crate) const WORD: &str = "--pdf-worker";
/// The stack it reads with: what is in a PDF can be in something in something.
const STACK: usize = 64 << 20;

/// Runs as that process, if this program was started as one: its exit code.
#[must_use]
pub fn worker() -> Option<i32> {
    (std::env::args_os().nth(1).as_deref() == Some(OsStr::new(WORD))).then(|| {
        if lower_integrity().is_err() {
            return 3;
        }
        let thread = std::thread::Builder::new().stack_size(STACK);
        let done = thread.spawn(|| serve(BufReader::new(io::stdin()), BufWriter::new(io::stdout())));
        match done.map(std::thread::JoinHandle::join) {
            Ok(Ok(Ok(()))) => 0,
            _ => 1,
        }
    })
}

/// Why it ended early.
enum End {
    /// It says so.
    Trouble(Trouble),
    /// The other side is gone.
    Gone(io::Error),
}

impl From<io::Error> for End {
    fn from(error: io::Error) -> Self {
        Self::Gone(error)
    }
}

/// Does what it is told first on `from`, and gives what it made to `to`.
///
/// # Errors
///
/// When the other side is gone.
pub(crate) fn serve(mut from: impl Read, to: impl Write + Send) -> io::Result<()> {
    let ask: Ask = take(&mut from)?;
    let mut files = Vec::with_capacity(ask.files.len());
    for _ in &ask.files {
        files.push(take_file(&mut from, MOST_FILE)?);
    }
    let to = Mutex::new(to);
    let done = match perform(&ask, files, &to) {
        Ok(()) => Say::Done,
        Err(End::Trouble(trouble)) => Say::Trouble(trouble),
        Err(End::Gone(error)) => return Err(error),
    };
    send(&mut *to.lock().unwrap_or_else(PoisonError::into_inner), &done)
}

/// # Errors
///
/// When one of the files can't be used, or the other side is gone.
fn perform(ask: &Ask, files: Vec<Vec<u8>>, to: &Mutex<impl Write + Send>) -> Result<(), End> {
    let say = |say: &Say| send(&mut *to.lock().unwrap_or_else(PoisonError::into_inner), say);
    // What is lost here is only how far it is.
    let far = |part: f32| drop(say(&Say::Progress(part)));
    let made = |bytes: Vec<u8>| {
        let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
        send(&mut *to, &Say::Made)?;
        to.write_all(&(bytes.len() as u64).to_le_bytes())?;
        to.write_all(&bytes)
    };
    let of = |file: usize| move |what: What| End::Trouble(Trouble { what, file });
    let open = |file: usize, bytes: &[u8]| {
        let password = ask.files.get(file).and_then(|file| file.password.as_ref());
        let password = password.map(|password| password.as_str());
        let opened = match ask.work {
            Asked::Plain => document::open_to_see(bytes, password).map(|doc| Opened { doc, lock: None }),
            _ => document::open(bytes, password),
        };
        opened.map_err(of(file))
    };
    if ask.work == Asked::Files(Work::Combine) {
        let count = files.len();
        let mut docs = Vec::with_capacity(count);
        for (at, (bytes, file)) in files.into_iter().zip(&ask.files).enumerate() {
            docs.push((file.name.clone(), open(at, &bytes)?.doc));
            #[expect(clippy::cast_precision_loss, reason = "a part of the whole, to be shown")]
            far((at + 1) as f32 / (count + 1) as f32);
        }
        return Ok(made(document::write(combine::combine(docs), None).map_err(of(0))?)?);
    }
    for (at, bytes) in files.into_iter().enumerate() {
        let Opened { mut doc, lock } = open(at, &bytes)?;
        let lock = lock.as_ref();
        match &ask.work {
            Asked::Facts => {
                return Ok(say(&Say::Facts(Facts {
                    pages: doc.page_iter().count(),
                    is_locked: lock.is_some(),
                    is_signed: document::is_signed(&doc),
                }))?);
            }
            Asked::Plain => made(document::write(doc, None).map_err(of(at))?)?,
            Asked::Files(Work::Pages(parts)) => {
                for (done, part) in parts.iter().enumerate() {
                    let mut doc = doc.clone();
                    pages::keep(&mut doc, part).map_err(of(at))?;
                    made(document::write(doc, lock).map_err(of(at))?)?;
                    #[expect(clippy::cast_precision_loss, reason = "a part of the whole, to be shown")]
                    far((done + 1) as f32 / parts.len() as f32);
                }
            }
            Asked::Files(Work::Smaller(level)) => {
                document::unsign(&mut doc);
                smaller::shrink(&mut doc, *level, &far);
                let smaller = document::write(doc, lock).map_err(of(at))?;
                // A hundredth less isn't worth another file.
                if smaller.len() >= bytes.len() - bytes.len() / 100 {
                    return Err(of(at)(What::NotSmaller));
                }
                made(smaller)?;
            }
            Asked::Files(Work::Lock(password)) => {
                document::unsign(&mut doc);
                made(document::write(doc, Some(&Lock::whole(password))).map_err(of(at))?)?;
            }
            Asked::Files(Work::Unlock) => {
                document::unsign(&mut doc);
                made(document::write(doc, None).map_err(of(at))?)?;
            }
            Asked::Files(Work::Combine) => {}
        }
    }
    Ok(())
}
