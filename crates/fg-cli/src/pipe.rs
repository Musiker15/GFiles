//! The pipe on which a window of GFiles answers `gfiles`. Each process has one of its own, and its name says whose it is.
//!
//! Only this account may open one, and a program with fewer rights can't ask a GFiles that has more. The one who asks
//! looks at who owns the pipe, so another account can't answer in GFiles' place, and lets the other end see who asks but
//! not act as them. What is said is a line of JSON each way.

use crate::talk::{Answer, Ask, Whose};
use std::convert::Infallible;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::{HSTRING, Owned, PWSTR};

/// Where Windows keeps pipes.
const PIPES: &str = r"\\.\pipe\";
/// What the names of these begin with.
const OURS: &str = "gfiles-cli";
/// How many can ask one window at the same time. One that is stopped in the middle keeps only its own place.
const AT_ONCE: u32 = 8;
/// The longest question: thousands of paths.
const LONGEST_ASK: u64 = 16 << 20;
/// The longest answer.
const LONGEST_ANSWER: u64 = 64 << 20;
/// How long a window has to answer. One that hangs doesn't.
const PATIENCE: Duration = Duration::from_secs(10);

/// Which windows belong together: those of one copy of GFiles and one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    /// The copy's own name: a portable one runs beside an installed one.
    pub name: String,
    /// The account, as Windows writes it out.
    pub account: String,
}

impl Copy {
    /// The copy called `name` of the account that this process runs as.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say which account that is.
    pub fn of_this_account(name: &str) -> io::Result<Self> {
        Ok(Self {
            name: name.into(),
            account: glint_win::security::user_sid().map_err(io::Error::other)?,
        })
    }

    /// The name of the pipe of the process `id`.
    fn pipe(&self, window: &Found) -> String {
        let whose = match window.whose {
            Whose::First => "first",
            Whose::Further => "further",
        };
        let profile = window.profile.as_deref().unwrap_or_default();
        format!("{}.{whose}.{profile}.{}", self.prefix(), window.process)
    }

    fn prefix(&self) -> String {
        format!("{OURS}.{}.{}", self.account, self.name)
    }

    /// The window whose pipe is called `name`, if it is one of this copy.
    fn read(&self, name: &str) -> Option<Found> {
        let rest = name.strip_prefix(&self.prefix())?.strip_prefix('.')?;
        let mut parts = rest.split('.');
        let (whose, profile, process) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        Some(Found {
            process: process.parse().ok()?,
            profile: Some(profile).filter(|id| !id.is_empty()).map(String::from),
            whose: match whose {
                "first" => Whose::First,
                "further" => Whose::Further,
                _ => return None,
            },
        })
    }

    /// The windows that answer now: the first of each profile before the further ones.
    ///
    /// # Errors
    ///
    /// When Windows doesn't list the pipes.
    pub fn windows(&self) -> io::Result<Vec<Found>> {
        let mut found: Vec<Found> = std::fs::read_dir(PIPES)?
            .filter_map(|entry| self.read(entry.ok()?.file_name().to_str()?))
            .collect();
        found.sort_by(|a, b| (a.whose, &a.profile, a.process).cmp(&(b.whose, &b.profile, b.process)));
        // One with several instances is listed once for each.
        found.dedup();
        Ok(found)
    }

    /// Asks `window`.
    ///
    /// # Errors
    ///
    /// When it can't be reached, belongs to someone else, or doesn't answer in time.
    pub fn ask(&self, window: &Found, ask: &Ask) -> Result<Answer, Unanswered> {
        let mut pipe = open(&format!("{PIPES}{}", self.pipe(window)))?;
        if owner(&pipe)? != self.account {
            return Err(Unanswered::Foreign);
        }
        let mut line = serde_json::to_vec(ask).map_err(io::Error::other)?;
        line.push(b'\n');
        if u64::try_from(line.len()).is_ok_and(|long| long > LONGEST_ASK) {
            return Err(Unanswered::TooMuch);
        }
        let (tell, told) = mpsc::channel();
        // A read of a pipe has no end of its own. The thread ends with the process, or as soon as the window does.
        thread::spawn(move || {
            let answer = pipe.write_all(&line).and_then(|()| read_line(pipe, LONGEST_ANSWER));
            let _ = tell.send(answer);
        });
        let answer = told.recv_timeout(PATIENCE).map_err(|_| Unanswered::Late)??;
        Ok(serde_json::from_slice(&answer).map_err(io::Error::other)?)
    }
}

/// A window of GFiles that answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub process: u32,
    /// The profile's id. None is the first one.
    pub profile: Option<String>,
    pub whose: Whose,
}

/// Why a window didn't answer.
#[derive(Debug, thiserror::Error)]
pub enum Unanswered {
    /// It was closed since.
    #[error("the window is gone")]
    Gone,
    /// It has more rights than this process.
    #[error("GFiles runs as administrator, so only a terminal that does too can ask it")]
    Above,
    /// It isn't this account's.
    #[error("another account answers in its place")]
    Foreign,
    /// It hangs.
    #[error("it doesn't answer")]
    Late,
    /// The question is too long.
    #[error("these are too many files at once")]
    TooMuch,
    /// Windows' own reason.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Opens the pipe `path`, and tries again for a while when all its places are taken.
///
/// # Errors
///
/// When it is gone or can't be opened.
fn open(path: &str) -> Result<File, Unanswered> {
    let mut left = 50;
    loop {
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            // The window can see who asks, but can't act as them.
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(path);
        let busy = |error: &io::Error| error.raw_os_error() == Some(ERROR_PIPE_BUSY.0.cast_signed());
        return match opened {
            Ok(pipe) => Ok(pipe),
            Err(error) if busy(&error) && left > 0 => {
                left -= 1;
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(error) => Err(match error.kind() {
                io::ErrorKind::NotFound => Unanswered::Gone,
                io::ErrorKind::PermissionDenied => Unanswered::Above,
                _ => Unanswered::Io(error),
            }),
        };
    }
}

/// The account that owns `pipe`.
///
/// # Errors
///
/// When Windows doesn't say.
fn owner(pipe: &File) -> io::Result<String> {
    let (mut sid, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the handle is open as long as `pipe`, and the rest are locals the call writes.
    unsafe {
        GetSecurityInfo(
            HANDLE(pipe.as_raw_handle()),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut sid),
            None,
            None,
            None,
            Some(&raw mut descriptor),
        )
    }
    .ok()?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it. `sid` points into it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    let mut text = PWSTR::null();
    // SAFETY: `sid` is valid while `_memory` lives, and `text` is a local the call writes.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }?;
    // SAFETY: allocated with `LocalAlloc` as well.
    let _text = unsafe { Owned::new(HLOCAL(text.0.cast())) };
    // SAFETY: the call succeeded, so the text ends in a zero, and it lives until `_text` goes.
    unsafe { text.to_string() }.map_err(io::Error::other)
}

/// A line, without its end.
///
/// # Errors
///
/// When it can't be read, is longer than `most`, or the other end goes before it is whole.
fn read_line(from: impl Read, most: u64) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    BufReader::new(from.take(most)).read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

/// Answers whoever asks this process, a window of `copy`, with what `answer` says, until the process ends. `answer` is
/// called on a thread of its own for each.
///
/// # Errors
///
/// When there can't be such a pipe.
pub fn serve(copy: &Copy, window: &Found, answer: impl Fn(Ask) -> Answer + Send + Sync + 'static) -> io::Result<()> {
    let path = format!("{PIPES}{}", copy.pipe(window));
    let rights = rights(&copy.account, glint_win::process::is_admin());
    let mut next = instance(&path, &rights, true)?;
    let answer = Arc::new(answer);
    #[expect(
        clippy::infinite_loop,
        reason = "it listens until the process ends, which is what `Infallible` says"
    )]
    let listen = move || -> Infallible {
        loop {
            let connected = connect(&next);
            let made = loop {
                match instance(&path, &rights, false) {
                    Ok(made) => break made,
                    // All places are taken.
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            };
            let pipe = File::from(std::mem::replace(&mut next, made));
            if connected.is_ok() {
                let answer = answer.clone();
                // Without a thread nobody is answered, and the next one tries again.
                let _ = thread::Builder::new()
                    .name("gfiles-cli-answer".into())
                    .spawn(move || converse(pipe, &*answer));
            }
        }
    };
    thread::Builder::new().name("gfiles-cli".into()).spawn(listen)?;
    Ok(())
}

/// Reads a question and answers it. A program that goes in the middle gets nothing.
fn converse(mut pipe: File, answer: &(impl Fn(Ask) -> Answer + ?Sized)) {
    let Ok(line) = read_line(&pipe, LONGEST_ASK) else {
        return;
    };
    let says = match serde_json::from_slice(&line) {
        Ok(ask) => answer(ask),
        Err(_) => Answer::Not("the running GFiles is another version".into()),
    };
    let Ok(mut line) = serde_json::to_vec(&says) else {
        return;
    };
    line.push(b'\n');
    if pipe.write_all(&line).is_ok() {
        // Waits until it is read: what is still in the pipe goes with it.
        let _ = pipe.sync_all();
    }
}

/// Who may open the pipe: the account alone, and with an administrator's rights (`elevated`) only its programs that have
/// them too.
fn rights(account: &str, elevated: bool) -> String {
    let level = if elevated { "HI" } else { "ME" };
    format!("O:{account}G:{account}D:P(A;;GA;;;{account})S:(ML;;NRNW;;;{level})")
}

/// One place at the pipe `path`: the `first`, which fails when somebody else has such a pipe, or a further one.
///
/// # Errors
///
/// When Windows makes none.
fn instance(path: &str, rights: &str, first: bool) -> io::Result<OwnedHandle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the text ends with a zero, and `descriptor` is a local the call writes.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &HSTRING::from(rights),
            SDDL_REVISION_1,
            &raw mut descriptor,
            None,
        )
    }?;
    // SAFETY: the call allocated the descriptor with `LocalAlloc`, and nothing else frees it.
    let _memory = unsafe { Owned::new(HLOCAL(descriptor.0)) };
    let attributes = SECURITY_ATTRIBUTES {
        nLength: glint_num::size_u32::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    let first = if first {
        FILE_FLAG_FIRST_PIPE_INSTANCE
    } else {
        FILE_FLAGS_AND_ATTRIBUTES(0)
    };
    // SAFETY: the name ends with a zero, and what `attributes` points to lives until the call has returned.
    let pipe = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(path),
            PIPE_ACCESS_DUPLEX | first,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            AT_ONCE,
            1 << 16,
            1 << 16,
            0,
            Some(&raw const attributes),
        )
    };
    if pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: just made, and nothing else owns or closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(pipe.0) })
}

/// Waits for somebody to open `pipe`.
///
/// # Errors
///
/// When they are gone again.
fn connect(pipe: &OwnedHandle) -> io::Result<()> {
    // SAFETY: the pipe is open as long as `pipe`, and isn't made for overlapped use, so the call returns when it is done.
    match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
        // They came before this was called.
        Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
        done => Ok(done?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy that no other test has.
    fn copy(name: &str) -> Copy {
        Copy::of_this_account(&format!("test-{name}-{}", std::process::id())).unwrap()
    }

    fn window(process: u32, whose: Whose) -> Found {
        Found {
            process,
            profile: None,
            whose,
        }
    }

    #[test]
    fn a_window_is_found_by_its_name_and_only_by_its_own_copy() {
        let copy = Copy {
            name: "v1".into(),
            account: "S-1-5-21-1".into(),
        };
        let work = Found {
            process: 7,
            profile: Some("a1".into()),
            whose: Whose::Further,
        };
        for found in [work, window(8, Whose::First)] {
            assert_eq!(copy.read(&copy.pipe(&found)), Some(found));
        }
        let read = |name: &str| copy.read(name);
        assert_eq!(read("gfiles-cli.S-1-5-21-1.v12.first..8"), None, "another copy");
        assert_eq!(read("gfiles-cli.S-1-5-21-11.v1.first..8"), None, "another account");
        assert_eq!(read("gfiles-cli.S-1-5-21-1.v1.first..8.9"), None);
        assert_eq!(read("gfiles-cli.S-1-5-21-1.v1.other..8"), None);
    }

    #[test]
    fn every_window_answers_and_the_first_ones_come_first() {
        let copy = copy("answers");
        for (process, whose) in [(3, Whose::Further), (4, Whose::First)] {
            serve(&copy, &window(process, whose), move |ask| {
                assert_eq!(ask, Ask::State);
                Answer::State(crate::Window {
                    process,
                    ..Default::default()
                })
            })
            .unwrap();
        }
        let found = copy.windows().unwrap();
        assert_eq!(found, [window(4, Whose::First), window(3, Whose::Further)]);
        // More than have a place at once.
        let asked: Vec<_> = (0..40)
            .map(|_| {
                let (copy, found) = (copy.clone(), found[0].clone());
                thread::spawn(move || copy.ask(&found, &Ask::State).unwrap())
            })
            .collect();
        for asked in asked {
            let Answer::State(says) = asked.join().unwrap() else {
                panic!("no state");
            };
            assert_eq!(says.process, 4);
        }
    }

    #[test]
    fn one_that_says_nothing_keeps_nobody_else_from_asking() {
        let copy = copy("silent");
        let window = window(5, Whose::First);
        serve(&copy, &window, |_| Answer::Done).unwrap();
        let silent: Vec<_> = (0..3)
            .map(|_| open(&format!("{PIPES}{}", copy.pipe(&window))).unwrap())
            .collect();
        assert_eq!(copy.ask(&window, &Ask::State).unwrap(), Answer::Done);
        drop(silent);
    }

    #[test]
    fn a_question_of_another_version_is_answered_with_that() {
        let copy = copy("version");
        let window = window(6, Whose::First);
        serve(&copy, &window, |_| Answer::Done).unwrap();
        let mut pipe = open(&format!("{PIPES}{}", copy.pipe(&window))).unwrap();
        pipe.write_all(b"\"dance\"\n").unwrap();
        let line = read_line(pipe, LONGEST_ANSWER).unwrap();
        assert!(matches!(serde_json::from_slice(&line).unwrap(), Answer::Not(_)));
    }

    #[test]
    fn a_pipe_of_somebody_else_is_not_believed() {
        let copy = copy("foreign");
        let window = window(9, Whose::First);
        serve(&copy, &window, |_| Answer::Done).unwrap();
        assert!(
            serve(&copy, &window, |_| Answer::Done).is_err(),
            "nobody else can have that name now"
        );
        // Another account's window would be called like this. The pipe is this account's.
        let theirs = Copy {
            account: "S-1-5-21-1".into(),
            ..copy.clone()
        };
        let path = format!("{PIPES}{}", theirs.pipe(&window));
        let _made = instance(&path, &rights(&copy.account, false), true).unwrap();
        let answer = theirs.ask(&window, &Ask::State);
        assert!(matches!(answer, Err(Unanswered::Foreign)), "{answer:?}");
    }

    #[test]
    fn a_window_that_is_gone_says_so() {
        let gone = copy("gone").ask(&window(1, Whose::First), &Ask::State);
        assert!(matches!(gone, Err(Unanswered::Gone)), "{gone:?}");
    }

    #[test]
    fn thousands_of_files_are_asked_for_and_too_many_are_refused() {
        let copy = copy("many");
        let window = window(10, Whose::First);
        serve(&copy, &window, |ask| match ask {
            Ask::Select(names) => Answer::Not(names.len().to_string()),
            _ => Answer::Done,
        })
        .unwrap();
        let ask = |many: usize| {
            let name = crate::Name::from(std::path::Path::new(&format!(r"C:\{}", "ä".repeat(100))));
            copy.ask(&window, &Ask::Select(vec![name; many]))
        };
        assert_eq!(ask(40_000).unwrap(), Answer::Not("40000".into()));
        assert!(matches!(ask(100_000), Err(Unanswered::TooMuch)));
    }

    #[test]
    fn only_the_account_itself_may_ask() {
        let account = "S-1-5-21-1";
        let says = "O:S-1-5-21-1G:S-1-5-21-1D:P(A;;GA;;;S-1-5-21-1)S:(ML;;NRNW;;;";
        assert_eq!(rights(account, false), format!("{says}ME)"));
        assert_eq!(rights(account, true), format!("{says}HI)"));
    }
}
