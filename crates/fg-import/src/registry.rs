//! Files' list of tagged items: `HKCU\Software\Files Community\<name>\v1\FileTags`, a key per path.
//!
//! Files is a packaged app, so Windows keeps what it writes there in a file of the package's own, which no other
//! program sees and which stays locked while Files' server runs. A program started in the package sees the key, so
//! `reg.exe` is started there to export it.

use crate::{MAX_BYTES, Tagged};
use glint_core::proc::spawn_tool;
use std::collections::HashSet;
use std::io::{self, Read as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How long the export may take. It took well under two seconds where it was tried.
const PATIENCE: Duration = Duration::from_secs(10);

/// What PowerShell runs. Nothing is put into it: the values come from the environment and are arguments there,
/// never code.
const RUN: &str = "$ErrorActionPreference = 'Stop'; Invoke-CommandInDesktopPackage -PackageFamilyName \
                   $env:GFILES_FAMILY -AppId App -Command $env:GFILES_REG -Args $env:GFILES_ARGS";

/// The export, gone when this is dropped.
struct Gone(PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Removes exports in `temp` that `reg.exe` finished after we gave up on it: they have the paths of tagged items.
pub(crate) fn tidy(temp: &Path, now: SystemTime) {
    const LEFT_AFTER: Duration = Duration::from_secs(60);
    let Ok(files) = std::fs::read_dir(temp) else { return };
    for file in files.flatten() {
        let name = file.file_name().into_string().unwrap_or_default();
        let ours = name
            .strip_prefix("files-tags-")
            .is_some_and(|name| name.strip_suffix(".reg").is_some());
        // Another window may be waiting for a new one.
        let old = || {
            let written = file.metadata().and_then(|file| file.modified()).ok()?;
            now.duration_since(written).ok()
        };
        if ours && old().is_some_and(|age| age > LEFT_AFTER) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// What the Files with this package family lists as tagged. `temp` holds the export for a moment.
///
/// # Errors
///
/// In words for the log, when Windows doesn't let the package's key be read.
pub(crate) fn export(family: &str, temp: &Path) -> Result<Vec<Tagged>, String> {
    // Two windows may ask at once.
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    std::fs::create_dir_all(temp).map_err(|e| format!("the temp folder: {e}"))?;
    tidy(temp, SystemTime::now());
    let out = Gone(temp.join(format!("files-tags-{}-{next}.reg", std::process::id())));
    let _ = std::fs::remove_file(&out.0);
    let until = Instant::now() + PATIENCE;

    let mut shell = spawn_tool(&mut command(family, &out.0)).map_err(|e| format!("PowerShell: {e}"))?;
    let status = loop {
        match shell.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) | Err(_) => {
                let _ = shell.kill();
                let _ = shell.wait();
                return Err("PowerShell didn't answer in time".into());
            }
        }
    };
    if !status.success() {
        return Err(format!("Windows didn't start reg.exe in the package ({status})"));
    }
    // It comes back before reg.exe is done.
    loop {
        match take(&out.0) {
            Ok(Some(text)) => return Ok(parse_reg(&text)),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => return Err("reg.exe wrote no export in time".into()),
            Err(e) => return Err(format!("the export: {e}")),
        }
    }
}

/// The program that has Windows run `reg.exe` in the package and export the key above Files' list to `out`. It is that
/// one because it is there in any Files that ran once: no file then means it didn't work, not that nothing is tagged.
pub(crate) fn command(family: &str, out: &Path) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32");
    let mut args = std::ffi::OsString::from(r#"export "HKCU\Software\Files Community" ""#);
    args.push(out);
    args.push(r#"" /y"#);
    let mut command = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", RUN])
        .env("GFILES_FAMILY", family)
        .env("GFILES_REG", system.join("reg.exe"))
        .env("GFILES_ARGS", args)
        // Set by PowerShell 7 when it started this app: its modules don't load in Windows' own.
        .env_remove("PSModulePath")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    command
}

/// The text of the export at `path`, or None while it isn't there or is still being written.
///
/// # Errors
///
/// When it can't be read for another reason.
pub(crate) fn take(path: &Path) -> io::Result<Option<String>> {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let file = match std::fs::File::options().read(true).share_mode(0).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let (units, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
    let text = text_of(&units);
    Ok(Some(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)))
}

#[expect(
    clippy::disallowed_methods,
    reason = "reg.exe's text; a path that isn't valid Unicode is not found again, and the import says so"
)]
fn text_of(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// The values of one key that matter here.
#[derive(Default)]
struct Entry {
    path: Option<String>,
    id: Option<u64>,
    uids: Vec<String>,
}

/// The tagged items in `reg.exe`'s `text`. Files lists each twice, under its path and under its number: the first
/// counts, and the second only where the first is missing.
pub(crate) fn parse_reg(text: &str) -> Vec<Tagged> {
    let (mut by_path, mut by_number) = (Vec::new(), Vec::new());
    // A long value goes on in the next line after a backslash.
    let text = text.replace("\r\n", "\n").replace("\\\n", "");
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(key) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) else {
            continue;
        };
        let mut entry = Entry::default();
        while let Some(value) = lines.next_if(|line| !line.starts_with('[')) {
            read_value(value, &mut entry);
        }
        let Some((_, under)) = key.split_once(r"\v1\FileTags\") else {
            continue;
        };
        let Some(path) = entry.path.filter(|path| !path.is_empty() && !entry.uids.is_empty()) else {
            continue;
        };
        let into = if under.starts_with(r"FRN\") {
            &mut by_number
        } else {
            &mut by_path
        };
        into.push((path, entry.id, entry.uids));
    }
    by_path.append(&mut by_number);
    let mut seen = HashSet::new();
    by_path
        .into_iter()
        .filter(|(path, ..)| seen.insert(path.to_lowercase()))
        .map(|(path, id, uids)| Tagged {
            path: path.into(),
            id,
            uids,
        })
        .collect()
}

fn read_value(line: &str, entry: &mut Entry) {
    if let Some(text) = line
        .strip_prefix(r#""FilePath"=""#)
        .and_then(|text| text.strip_suffix('"'))
    {
        entry.path = Some(unescaped(text));
    } else if let Some(bytes) = line.strip_prefix(r#""Frn"=hex(b):"#).and_then(hex) {
        entry.id = bytes.try_into().ok().map(u64::from_le_bytes);
    } else if let Some(bytes) = line.strip_prefix(r#""Tags"=hex(7):"#).and_then(hex) {
        let (units, _) = bytes.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
        entry.uids = units
            .split(|&unit| unit == 0)
            .filter(|uid| !uid.is_empty())
            .map(text_of)
            .collect();
    }
}

/// `text` of a string value without the backslash `reg.exe` puts before a backslash and a quote.
fn unescaped(text: &str) -> String {
    let mut chars = text.chars();
    std::iter::from_fn(|| match chars.next()? {
        '\\' => chars.next(),
        other => Some(other),
    })
    .collect()
}

/// The bytes of a value such as `a1,00,ff`, or None when it isn't one.
fn hex(text: &str) -> Option<Vec<u8>> {
    text.split(',')
        .map(str::trim)
        .filter(|byte| !byte.is_empty())
        .map(|byte| u8::from_str_radix(byte, 16).ok())
        .collect()
}
