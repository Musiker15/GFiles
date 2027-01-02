//! Processes: whether this one runs as administrator, the package it runs from, how long ago Windows made it and the
//! memory it uses, the processes running and the program another runs, starting one in a folder, and waiting for one to
//! end.

use crate::error::{CallError, Named};
use crate::sync::wait;
use crate::text::{until_zero, wide};
use glint_num::size_u32;
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_SUCCESS, FILETIME, HANDLE,
};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows::Win32::System::Threading::{
    CREATE_DEFAULT_ERROR_MODE, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetCurrentProcess, GetProcessTimes,
    OpenProcess, PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, STARTF_USESTDHANDLES, STARTUPINFOW, STARTUPINFOW_FLAGS, SetProcessWorkingSetSize,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::core::{HSTRING, PCWSTR, PWSTR};

// At their old paths too, for callers outside this crate.
pub use crate::locale::user_languages;
pub use crate::system_information::windows_build;

/// The process creation flag for a program that is started for the user, who has to see why it doesn't run: it shows
/// Windows' error messages, whatever [`without_error_boxes`] said for this process. The shell starts programs that way.
pub const WITH_ERROR_BOXES: u32 = CREATE_DEFAULT_ERROR_MODE.0;

/// Keeps Windows' error messages away from this process and from the ones it starts, for as long as they run. A tool
/// that misses a DLL ends at once then, in place of waiting behind a box that nobody asked for. Programs started for the
/// user get [`WITH_ERROR_BOXES`].
pub fn without_error_boxes() {
    // SAFETY: the mode goes by value.
    let before = unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
    // SAFETY: as above. What else was off stays off.
    let _ = unsafe { SetErrorMode(before | SEM_FAILCRITICALERRORS) };
}

/// Whether this process runs with an administrator's rights, as it does when elevated.
#[must_use]
pub fn is_admin() -> bool {
    // SAFETY: no arguments.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// The family name (`Name_PublisherId`) of the MSIX package this process runs from. `None` when it runs from none.
#[must_use]
pub fn package_family_name() -> Option<OsString> {
    let mut name = [0u16; 256];
    let mut len = u32::try_from(name.len()).unwrap_or(u32::MAX);
    // SAFETY: `name` has the `len` units the call is told of, and both outlive the call.
    let status = unsafe { GetCurrentPackageFamilyName(&raw mut len, Some(PWSTR(name.as_mut_ptr()))) };
    // APPMODEL_ERROR_NO_PACKAGE when it runs from none. `len` counts the closing null.
    if status != ERROR_SUCCESS {
        return None;
    }
    name.get(..(len as usize).saturating_sub(1)).map(OsString::from_wide)
}

/// The session of Windows that this process is in: everybody who is signed in has one of their own.
///
/// # Errors
///
/// When Windows doesn't say.
pub fn session() -> Result<u32, CallError> {
    let mut session = 0;
    // SAFETY: `session` is a live local that the call fills in.
    unsafe { ProcessIdToSessionId(std::process::id(), &raw mut session) }.named("ProcessIdToSessionId")?;
    Ok(session)
}

/// The path of the program process `pid` runs. `None` when the process has ended or Windows won't say.
#[must_use]
pub fn image_path(pid: u32) -> Option<PathBuf> {
    image_path_from(pid, 260)
}

/// The longest path Windows has, in UTF-16 units with its NUL.
const LONGEST_PATH: usize = 32_768;

/// [`image_path`], read into a buffer of `units` UTF-16 units first, and into bigger ones while Windows says the path
/// doesn't fit.
fn image_path_from(pid: u32, units: usize) -> Option<PathBuf> {
    // SAFETY: no pointers. The handle it gives is owned below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: a handle just opened, which nothing else owns or closes.
    let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
    let mut path = vec![0u16; units];
    loop {
        let mut size = u32::try_from(path.len()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open until `process` is dropped, after the call; `path` has the `size` units the call
        // is told of.
        let read = unsafe {
            QueryFullProcessImageNameW(
                HANDLE(process.as_raw_handle()),
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &raw mut size,
            )
        };
        match read {
            Ok(()) => {
                let path = path.get(..size as usize)?;
                return (!path.is_empty()).then(|| PathBuf::from(OsString::from_wide(path)));
            }
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && path.len() < LONGEST_PATH => {
                path.resize((path.len() * 2).min(LONGEST_PATH), 0);
            }
            Err(_) => return None,
        }
    }
}

/// A process that ran when [`running`] listed them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProcess {
    /// The process id.
    pub id: u32,
    /// The id of the process that started it, which may have ended since. Another process may have that id now.
    pub parent_id: u32,
    /// The file name of the program it runs, such as `Glint.exe`, without its folder.
    pub exe_file: OsString,
}

impl RunningProcess {
    /// The process that `entry` describes, with its program name kept whole.
    fn from_entry(entry: &PROCESSENTRY32W) -> Self {
        Self {
            id: entry.th32ProcessID,
            parent_id: entry.th32ParentProcessID,
            exe_file: OsString::from_wide(until_zero(&entry.szExeFile)),
        }
    }
}

/// The session that the process `id` runs in: everyone who is signed in to this PC has one of their own. `None` when it has
/// ended, or Windows won't say.
#[must_use]
pub fn session_of(id: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: a number, and a local that the call writes.
    unsafe { ProcessIdToSessionId(id, &raw mut session) }.ok()?;
    Some(session)
}

/// The processes running now, read from a snapshot that is closed before this returns.
///
/// # Errors
///
/// When Windows can't take the snapshot or read it.
pub fn running() -> Result<Vec<RunningProcess>, CallError> {
    // SAFETY: no pointers. The handle it gives is owned below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.named("CreateToolhelp32Snapshot")?;
    // SAFETY: a handle just made, which nothing else owns or closes.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_u32::<PROCESSENTRY32W>(),
        ..Default::default()
    };
    let mut processes = Vec::new();
    let mut first = true;
    while next_entry(snapshot.as_handle(), &mut entry, first)? {
        processes.push(RunningProcess::from_entry(&entry));
        first = false;
    }
    Ok(processes)
}

/// Reads the next entry of a process `snapshot` into `entry`, or the first one when `first`, and returns whether there
/// was one.
///
/// # Errors
///
/// When Windows can't read the snapshot.
fn next_entry(snapshot: BorrowedHandle<'_>, entry: &mut PROCESSENTRY32W, first: bool) -> Result<bool, CallError> {
    let snapshot = HANDLE(snapshot.as_raw_handle());
    let read = if first {
        // SAFETY: the snapshot is open while it is borrowed, and `entry` has its size set, which the call requires.
        unsafe { Process32FirstW(snapshot, entry) }.named("Process32FirstW")
    } else {
        // SAFETY: the snapshot is open while it is borrowed, and `entry` has its size set, which the call requires.
        unsafe { Process32NextW(snapshot, entry) }.named("Process32NextW")
    };
    match read {
        Ok(()) => Ok(true),
        Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => Ok(false),
        Err(error) => Err(error),
    }
}

/// How long ago Windows made this process. `None` when Windows won't say.
#[must_use]
pub fn age() -> Option<Duration> {
    let (mut made, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: the out-parameters are locals the call writes, and the pseudo-handle needs no closing.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut made,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .ok()?;
    // SAFETY: no arguments. The time comes back by value.
    let now = unsafe { GetSystemTimePreciseAsFileTime() };
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    // A FILETIME counts 100 ns.
    Some(Duration::from_nanos(
        ticks(now).saturating_sub(ticks(made)).saturating_mul(100),
    ))
}

/// The memory a process uses, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// What of it is in RAM now, with the pages it shares with other processes.
    pub working_set: usize,
    /// The most `working_set` has been.
    pub peak_working_set: usize,
    /// What it has for itself alone, in RAM or not.
    pub private: usize,
}

/// The memory this process uses. `None` when Windows won't say.
#[must_use]
pub fn memory() -> Option<Memory> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_u32::<PROCESS_MEMORY_COUNTERS_EX>(),
        ..Default::default()
    };
    // SAFETY: the call takes either of the two structures and writes as much as `cb` says, which is the size of this
    // one, a local that outlives the call. The pseudo-handle needs no closing.
    let read = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), counters.cb) };
    read.as_bool().then_some(Memory {
        working_set: counters.WorkingSetSize,
        peak_working_set: counters.PeakWorkingSetSize,
        private: counters.PrivateUsage,
    })
}

/// Hands the pages this process has in RAM back to Windows. They stay the process's own, and each comes back at its
/// next use: from RAM, while Windows has not needed it for anything else. For a time when nothing of the process is
/// looked at, so that what it read and drew then is in nobody's way.
pub fn rest_memory() {
    // SAFETY: the pseudo-handle of this process needs no closing, and the two sizes are the ones Windows documents
    // for taking as many pages out of the working set as it can.
    let rested = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    // Refused, the pages stay where they are, as they did before.
    drop(rested);
}

/// Starts the command line `command` in the folder `folder`, as File Explorer starts an app's command, and returns
/// without waiting for it.
///
/// # Errors
///
/// When Windows can't start it.
pub fn start_in(command: &OsStr, folder: &Path) -> Result<(), CallError> {
    start_line(command, folder, STARTUPINFOW_FLAGS::default()).map(|_| ())
}

/// Starts `program` with `args` in the folder `folder`, and gives its id without waiting for it. Nothing that is open here
/// goes along. `std::process::Command` hands on every handle that can be inherited, also one that this process has from
/// whoever started it. A program that lives longer would keep it open, and whoever reads this process's output would wait
/// for the end of that one.
///
/// # Errors
///
/// When Windows can't start it.
pub fn start_alone(program: &Path, args: &[OsString], folder: &Path) -> Result<u32, CallError> {
    let mut line = quoted(program.as_os_str());
    for arg in args {
        line.push(" ");
        line.push(quoted(arg));
    }
    // With no handles named, a program for the console is handed this process's own ones, inherited or not.
    start_line(&line, folder, STARTF_USESTDHANDLES)
}

/// `arg` as one argument of a command line, quoted so the C runtime's rules, which Rust's `args` follow, read it back
/// unchanged. Backslashes before a quote, or before the closing quote, are doubled ("C:\"). It reads UTF-16 units,
/// so a name that isn't valid Unicode stays whole.
#[must_use]
pub fn quoted(arg: &OsStr) -> OsString {
    let (backslash, quote_mark) = (u16::from(b'\\'), u16::from(b'"'));
    let mut out = vec![quote_mark];
    let mut backslashes = 0;
    for unit in arg.encode_wide() {
        if unit == backslash {
            backslashes += 1;
            continue;
        }
        let escaped = if unit == quote_mark {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n(backslash, escaped));
        out.push(unit);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n(backslash, backslashes * 2));
    out.push(quote_mark);
    OsString::from_wide(&out)
}

/// Starts the command line `command` in `folder`, with `flags` for how, and gives the id of the process.
///
/// # Errors
///
/// When Windows can't start it.
fn start_line(command: &OsStr, folder: &Path, flags: STARTUPINFOW_FLAGS) -> Result<u32, CallError> {
    let mut line = wide(command);
    let startup = STARTUPINFOW {
        cb: size_u32::<STARTUPINFOW>(),
        dwFlags: flags,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: `line` is a NUL-terminated buffer of its own, which `CreateProcessW` may write to; the folder is a
    // NUL-terminated `HSTRING`; `startup` has its size set and `process` is a local the call fills; all outlive the
    // call.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT | CREATE_DEFAULT_ERROR_MODE,
            None,
            &HSTRING::from(folder.as_os_str()),
            &raw const startup,
            &raw mut process,
        )
    }
    .named("CreateProcessW")?;
    // Closed in this order when dropped: the thread's handle, then the process's.
    // SAFETY: `CreateProcessW` just gave this caller both handles, which nothing else owns or closes.
    let _handles = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hThread.0),
            OwnedHandle::from_raw_handle(process.hProcess.0),
        )
    };
    Ok(process.dwProcessId)
}

/// Why a process couldn't be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// No process has that id: it has ended, or never ran.
    #[error("there is no such process")]
    NoSuchProcess,
    /// A call to Windows failed.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// A process to wait for, held open until dropped.
#[derive(Debug)]
pub struct Process(OwnedHandle);

impl Process {
    /// Opens process `pid` to wait for it to end, and for nothing else.
    ///
    /// # Errors
    ///
    /// [`OpenError::NoSuchProcess`] when no process has that id, and [`OpenError::Call`] when Windows won't open it.
    pub fn open_to_wait(pid: u32) -> Result<Self, OpenError> {
        // SAFETY: no pointers. The handle it gives is owned below.
        let opened = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) };
        if opened
            .as_ref()
            .is_err_and(|error| error.code() == ERROR_INVALID_PARAMETER.to_hresult())
        {
            return Err(OpenError::NoSuchProcess);
        }
        let handle = opened.named("OpenProcess")?;
        // SAFETY: a handle just opened, which nothing else owns or closes.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle.0) }))
    }

    /// Waits up to `timeout` for the process to end: whether it has.
    ///
    /// # Errors
    ///
    /// When Windows can't wait on the process.
    pub fn wait(&self, timeout: Duration) -> Result<bool, CallError> {
        wait(self.0.as_handle(), timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::{Mutex, PoisonError};

    /// Runs this test again in a process of its own, which says there what error mode it got.
    #[test]
    fn tools_start_without_windows_error_messages_and_programs_for_the_user_with_them() {
        use std::os::windows::process::CommandExt as _;
        use windows::Win32::System::Diagnostics::Debug::{GetErrorMode, THREAD_ERROR_MODE};
        const ASKED: &str = "GLINT_TEST_ERROR_MODE";
        if std::env::var_os(ASKED).is_some() {
            // SAFETY: no arguments.
            println!("mode={}", unsafe { GetErrorMode() } & SEM_FAILCRITICALERRORS.0);
            return;
        }
        // As started from File Explorer. A shell can hand on another mode.
        // SAFETY: the mode goes by value.
        let _ = unsafe { SetErrorMode(THREAD_ERROR_MODE(0)) };
        without_error_boxes();
        let mode_with = |flags: u32| {
            let name = "process::tests::tools_start_without_windows_error_messages_and_programs_for_the_user_with_them";
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name, "--nocapture"])
                .env(ASKED, "1")
                .creation_flags(flags)
                .output()
                .unwrap();
            let said = String::from_utf8(child.stdout).unwrap();
            said.split_once("mode=").and_then(|(_, rest)| rest.chars().next())
        };
        assert_eq!(mode_with(0), Some('1'));
        assert_eq!(mode_with(WITH_ERROR_BOXES), Some('0'));
    }

    #[test]
    fn quotes_arguments_as_the_runtime_reads_them() {
        let text = |arg: &str| quoted(OsStr::new(arg));
        assert_eq!(text(r"C:\PerfLogs"), r#""C:\PerfLogs""#);
        assert_eq!(text(r"C:\"), r#""C:\\""#);
        assert_eq!(text(r"C:\My Folder\sub\"), r#""C:\My Folder\sub\\""#);
        assert_eq!(text(r#"a\"b"#), r#""a\\\"b""#);
        // "C:\a\u{D800}\", with an unpaired surrogate, which stays as it is.
        let arg = OsString::from_wide(&[0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x5C]);
        let units: Vec<u16> = quoted(&arg).encode_wide().collect();
        assert_eq!(units, [0x22, 0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x5C, 0x5C, 0x22]);
    }

    /// Held by the tests that make a big block and count memory: each would count the other's.
    static BIG_BLOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn a_program_started_here_runs_in_this_session() {
        let mut child = Command::new("cmd")
            .args(["/d", "/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("a program");
        let sessions = (session_of(std::process::id()), session_of(child.id()));
        drop(child.stdin.take());
        child.wait().expect("it ends");
        assert!(sessions.0.is_some() && sessions.0 == sessions.1, "{sessions:?}");
        assert_eq!(session_of(0xFFFF_FFFC), None);
    }

    /// A path longer than the buffer it is first read into comes back whole. It came back as none.
    #[test]
    fn a_program_path_that_doesnt_fit_is_read_again_whole() {
        let own = image_path_from(std::process::id(), 4).expect("this process's program");
        assert!(own.as_os_str().len() > 4);
        assert_eq!(Some(own), image_path(std::process::id()));
    }

    #[test]
    fn memory_in_use_is_counted() {
        const BLOCK: usize = 64 << 20;
        let _alone = BIG_BLOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let before = memory().expect("Windows says");
        let block = std::hint::black_box(vec![1u8; BLOCK]);
        let with = memory().expect("Windows says");
        // Half of it: the other tests run in this process too, and may let go of some meanwhile.
        assert!(with.private > before.private + BLOCK / 2, "{before:?} {with:?}");
        assert!(with.peak_working_set >= with.working_set, "{with:?}");
        drop(block);
    }

    #[test]
    fn rested_memory_is_out_of_ram_and_all_there() {
        const BLOCK: usize = 32 << 20;
        let _alone = BIG_BLOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let block = std::hint::black_box(vec![7u8; BLOCK]);
        let before = memory().expect("Windows says");
        rest_memory();
        let rested = memory().expect("Windows says");
        // The block alone was in RAM before. The other tests run in this process too and bring pages back meanwhile,
        // but not that many in a moment.
        assert!(
            rested.working_set + BLOCK / 2 < before.working_set,
            "{before:?} {rested:?}"
        );
        assert!(
            rested.private + BLOCK / 2 > before.private,
            "it is all still the process's: {before:?} {rested:?}"
        );
        assert!(block.iter().all(|&byte| byte == 7));
    }

    #[test]
    fn a_test_runs_from_no_package() {
        assert_eq!(package_family_name(), None);
    }

    #[test]
    fn a_process_is_waited_for_until_it_ends() {
        let mut child = Command::new("cmd")
            .args(["/c", "ping -n 2 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .spawn()
            .expect("cmd starts");
        let process = Process::open_to_wait(child.id()).expect("a child can be waited for");
        assert_eq!(process.wait(Duration::ZERO).ok(), Some(false), "it is still running");
        assert_eq!(
            process.wait(Duration::from_secs(30)).ok(),
            Some(true),
            "and then it ends"
        );
        let _ = child.wait();
    }

    #[test]
    fn a_snapshot_entry_keeps_every_unit_of_the_program_name() {
        let mut entry = PROCESSENTRY32W {
            th32ProcessID: 8,
            th32ParentProcessID: 4,
            ..Default::default()
        };
        let name = [0x0061, 0xD800, 0x002E, 0x0065, 0x0078, 0x0065];
        entry.szExeFile[..name.len()].copy_from_slice(&name);
        // What follows the zero isn't part of the name.
        entry.szExeFile[name.len() + 1] = 0x007A;
        assert_eq!(
            RunningProcess::from_entry(&entry),
            RunningProcess {
                id: 8,
                parent_id: 4,
                exe_file: OsString::from_wide(&name),
            }
        );
        entry.szExeFile = [0x0078; 260];
        assert_eq!(
            RunningProcess::from_entry(&entry).exe_file,
            OsString::from("x".repeat(260)),
            "a name that fills the buffer has no zero"
        );
    }

    #[test]
    fn this_process_and_a_child_are_listed_with_their_programs() {
        // Until its input closes, cmd waits for commands.
        let mut child = Command::new("cmd")
            .arg("/q")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("cmd starts");
        let listed = running();
        drop(child.stdin.take());
        let _ = child.wait();
        let listed = listed.expect("the processes running");
        let me = listed
            .iter()
            .find(|process| process.id == std::process::id())
            .expect("this process is listed");
        let program = std::env::current_exe().expect("this program's path");
        assert_eq!(Some(me.exe_file.as_os_str()), program.file_name());
        let cmd = listed
            .iter()
            .find(|process| process.id == child.id())
            .expect("the child is listed");
        assert_eq!(cmd.parent_id, std::process::id());
        assert!(cmd.exe_file.eq_ignore_ascii_case("cmd.exe"), "{:?}", cmd.exe_file);
    }

    #[test]
    fn a_process_program_is_read_by_its_id() {
        let program = std::env::current_exe().expect("this program's path");
        let found = image_path(std::process::id()).expect("this process's program");
        assert_eq!(found.file_name(), program.file_name());
        // Process ids are multiples of 4, so this one is never in use.
        assert_eq!(image_path(0x7FFF_FFFE), None);
    }

    #[test]
    fn this_process_is_older_than_a_moment_ago() {
        let first = age().expect("this process's age");
        std::thread::sleep(Duration::from_millis(20));
        let then = age().expect("this process's age");
        assert!(
            first > Duration::ZERO && then >= first + Duration::from_millis(15),
            "{first:?} then {then:?}"
        );
    }

    #[test]
    fn a_program_that_is_started_alone_gets_its_arguments() {
        let folder = std::env::temp_dir().join(format!("glint win alone {}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let script = folder.join("say it.cmd");
        std::fs::write(&script, "@echo %~2>\"%~1\"").expect("the script is written");
        let written = folder.join("what it says.txt");
        let args = [written.clone().into(), "a b".into()];
        let id = start_alone(&script, &args, &folder).expect("the script starts");
        assert_ne!(id, 0);
        let says = || std::fs::read_to_string(&written).is_ok_and(|text| text.trim() == "a b");
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !says() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let said = says();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(said, "it wrote its last argument to the file");
        assert!(start_alone(Path::new("glint-no-such-program.exe"), &[], &std::env::temp_dir()).is_err());
    }

    #[test]
    fn a_command_starts_in_its_folder() {
        let folder = std::env::temp_dir().join(format!("glint-win-start-in-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        start_in(OsStr::new("cmd /c echo started>here.txt"), &folder).expect("cmd starts");
        let written = folder.join("here.txt");
        let read = || {
            std::fs::read_to_string(&written)
                .ok()
                .filter(|text| text.trim() == "started")
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while read().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = read();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(text.is_some(), "the command wrote in its folder");
        assert!(start_in(OsStr::new("glint-no-such-program.exe"), &std::env::temp_dir()).is_err());
    }

    #[test]
    fn an_id_without_a_process_is_no_such_process() {
        // Process ids are multiples of 4, so this one is never in use.
        assert!(matches!(
            Process::open_to_wait(0x7FFF_FFFE),
            Err(OpenError::NoSuchProcess)
        ));
    }
}
