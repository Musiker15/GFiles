//! Files' list of tagged items, `HKCU\Software\Files Community\<name>\v1\FileTags`, and that of folders with a layout
//! of their own beside it, `LayoutPreferences`. Each has a key per path and one per number.
//!
//! Files is a packaged app, so Windows keeps what it writes there in a file of the package's own, which no other
//! program sees and which stays locked while Files' server runs. A program started in the package sees the key, so
//! `reg.exe` is started there to export it.

use crate::layouts::{FolderLayout, layout, once};
use crate::{MAX_BYTES, Tagged};
use glint_core::proc::spawn_tool;
use serde_json::{Map, Value};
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

/// What the Files with this package family lists. `temp` holds the export for a moment.
///
/// # Errors
///
/// In words for the log, when Windows doesn't let the package's key be read.
pub(crate) fn export(family: &str, temp: &Path) -> Result<Listed, String> {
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

/// What Files keeps of single items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listed {
    /// What has a tag.
    pub tagged: Vec<Tagged>,
    /// The folders with a layout of their own.
    pub layouts: Vec<FolderLayout>,
}

/// What is in `reg.exe`'s `text`. Files lists each item twice, under its path and under its number: the first counts,
/// and the second only where the first is missing.
pub(crate) fn parse_reg(text: &str) -> Listed {
    let (mut by_path, mut by_number) = (Vec::new(), Vec::new());
    let (mut layouts, mut layouts_by_number) = (Vec::new(), Vec::new());
    // A long value goes on in the next line after a backslash.
    let text = text.replace("\r\n", "\n").replace("\\\n", "");
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(key) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) else {
            continue;
        };
        let mut values = Map::new();
        while let Some(line) = lines.next_if(|line| !line.starts_with('[')) {
            if let Some((name, value)) = read_value(line) {
                put(&mut values, &name, value);
            }
        }
        if let Some((_, under)) = key.split_once(r"\v1\LayoutPreferences\") {
            let into = if under.starts_with(r"FRN\") {
                &mut layouts_by_number
            } else {
                &mut layouts
            };
            into.extend(layout(&Value::Object(values)));
        } else if let Some((_, under)) = key.split_once(r"\v1\FileTags\")
            && let Some(item) = tagged(&values)
        {
            let into = if under.starts_with(r"FRN\") {
                &mut by_number
            } else {
                &mut by_path
            };
            into.push(item);
        }
    }
    layouts.append(&mut layouts_by_number);
    by_path.append(&mut by_number);
    let mut seen = HashSet::new();
    by_path.retain(|(path, _)| seen.insert(path.to_lowercase()));
    Listed {
        tagged: by_path.into_iter().map(|(_, item)| item).collect(),
        layouts: once(layouts),
    }
}

/// The item whose tags are these `values`, with its path. None when it has none.
fn tagged(values: &Map<String, Value>) -> Option<(String, Tagged)> {
    let path = values.get("FilePath")?.as_str().filter(|path| !path.is_empty())?;
    let uids: Vec<String> = values
        .get("Tags")?
        .as_array()?
        .iter()
        .filter_map(|uid| uid.as_str().map(str::to_owned))
        .collect();
    let item = Tagged {
        path: path.into(),
        id: values.get("Frn").and_then(Value::as_u64),
        uids,
    };
    (!item.uids.is_empty()).then(|| (path.to_owned(), item))
}

/// Puts `value` where the dots in `name` say, as Files' export nests it.
fn put(values: &mut Map<String, Value>, name: &str, value: Value) {
    match name.split_once('.') {
        None => {
            values.insert(name.to_owned(), value);
        }
        Some((first, rest)) => {
            let inside = values.entry(first).or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(inside) = inside {
                put(inside, rest, value);
            }
        }
    }
}

/// The name and the value in a line of `reg.exe`'s: a text, a number or a list of texts.
fn read_value(line: &str) -> Option<(String, Value)> {
    let (name, value) = line.strip_prefix('"')?.split_once("\"=")?;
    let value = if let Some(text) = value.strip_prefix('"') {
        unescaped(text.strip_suffix('"')?).into()
    } else if let Some(number) = value.strip_prefix("dword:") {
        u32::from_str_radix(number, 16).ok()?.into()
    } else if let Some(bytes) = value.strip_prefix("hex(b):") {
        u64::from_le_bytes(hex(bytes)?.try_into().ok()?).into()
    } else {
        let bytes = hex(value.strip_prefix("hex(7):")?)?;
        let (units, _) = bytes.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
        let texts = units.split(|&unit| unit == 0).filter(|text| !text.is_empty());
        texts.map(|text| Value::from(text_of(text))).collect()
    };
    Some((unescaped(name), value))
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
