//! `gfiles`, the command for the terminal. GFiles.exe has no console, so a terminal wouldn't wait for it or show what it
//! says. This program starts it with `--cli` and the arguments, passes on what it writes, and ends with its exit code.
//!
//! GFiles.exe reads nothing from its standard input but its end: when this program is ended, with Ctrl+C say, it stops too.
#![forbid(unsafe_code)]
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// How long the last of what GFiles.exe wrote is waited for once it has ended.
const LAST_WORDS: Duration = Duration::from_secs(5);

/// The program in the folder of `own`, or in the one over it when that is `bin`, as it is in every installed copy.
fn app(own: &Path) -> Option<PathBuf> {
    let folder = own.parent()?;
    let is_bin = folder.file_name().is_some_and(|name| name.eq_ignore_ascii_case("bin"));
    let folder = if is_bin { folder.parent()? } else { folder };
    Some(folder.join("GFiles.exe"))
}

/// Copies `from` to `to` as it comes, on a thread of its own. The receiver hears when it has ended.
fn pass_on(mut from: impl Read + Send + 'static, mut to: impl Write + Send + 'static) -> mpsc::Receiver<()> {
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = [0; 16 << 10];
        while let Ok(read @ 1..) = from.read(&mut bytes) {
            // A reader that has gone, as in `gfiles search x | head`, ends it.
            if to.write_all(&bytes[..read]).and_then(|()| to.flush()).is_err() {
                break;
            }
        }
        let _ = done.send(());
    });
    ended
}

/// Runs GFiles.exe and says what it ended with.
///
/// # Errors
///
/// When it can't be started or waited for.
fn run() -> io::Result<i32> {
    let own = std::env::current_exe()?;
    let app = app(&own).ok_or(io::ErrorKind::NotFound)?;
    let mut child = Command::new(&app)
        .arg("--cli")
        .args(std::env::args_os().skip(1))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| io::Error::new(error.kind(), format!("{} couldn't be started: {error}", app.display())))?;
    // Open for as long as this program runs. `Child::wait` would close it.
    let stdin = child.stdin.take();
    let out = child.stdout.take().map(|out| pass_on(out, io::stdout()));
    let error = child.stderr.take().map(|error| pass_on(error, io::stderr()));
    let status = child.wait()?;
    for copied in [out, error].into_iter().flatten() {
        let _ = copied.recv_timeout(LAST_WORDS);
    }
    drop(stdin);
    Ok(status.code().unwrap_or(1))
}

fn main() -> ExitCode {
    match run() {
        // Windows' codes are 32 bits, and GFiles.exe's own are 0 to 2.
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(error) => {
            let _ = writeln!(io::stderr(), "gfiles: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_is_over_the_bin_folder_or_beside() {
        let over = |own: &str| app(Path::new(own));
        assert_eq!(over(r"C:\GFiles\bin\gfiles.exe"), Some(r"C:\GFiles\GFiles.exe".into()));
        assert_eq!(over(r"C:\GFiles\Bin\gfiles.exe"), Some(r"C:\GFiles\GFiles.exe".into()));
        assert_eq!(over(r"D:\debug\gfiles-cli.exe"), Some(r"D:\debug\GFiles.exe".into()));
    }
}
