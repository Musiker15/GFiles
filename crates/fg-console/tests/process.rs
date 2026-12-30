//! `gfiles` as it is started in a terminal, with the example `stand_in` as the GFiles.exe over its folder.

#![expect(clippy::missing_panics_doc, reason = "tests panic when they fail")]

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A copy of GFiles with this command in it, gone when it is dropped.
struct Installed(PathBuf);

impl Installed {
    fn new(name: &str) -> Self {
        let own = std::env::current_exe().expect("this program");
        let mut places = own.ancestors().map(|above| above.join(r"examples\stand_in.exe"));
        let app = places.find(|place| place.exists()).expect("cargo builds the examples");
        // cargo-nextest says where the program is when the tests were built on another machine.
        let command =
            std::env::var_os("NEXTEST_BIN_EXE_gfiles-cli").unwrap_or_else(|| env!("CARGO_BIN_EXE_gfiles-cli").into());
        let folder = std::env::temp_dir().join(format!("gfiles console ä {}-{name}", std::process::id()));
        std::fs::create_dir_all(folder.join("bin")).expect("a folder");
        std::fs::copy(app, folder.join("GFiles.exe")).expect("the app");
        std::fs::copy(command, folder.join(r"bin\gfiles.exe")).expect("the command");
        Self(folder)
    }

    fn command(&self) -> Command {
        Command::new(self.0.join(r"bin\gfiles.exe"))
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn it_passes_on_the_arguments_what_is_printed_and_the_code() {
    let installed = Installed::new("passes");
    let ran = installed
        .command()
        .args(["search", "a b\"c", "ä\\", "", "fail"])
        .output()
        .expect("started");
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).expect("UTF-8");
    assert_eq!(text(&ran.stdout).trim_end(), "--cli|search|a b\"c|ä\\||fail");
    assert_eq!(text(&ran.stderr).trim_end(), "an error ü");
    assert_eq!(ran.status.code(), Some(1));
    let ran = installed.command().output().expect("started");
    assert_eq!((text(&ran.stdout).trim_end(), ran.status.code()), ("--cli", Some(0)));
}

#[test]
fn the_app_stops_when_the_command_is_ended() {
    let installed = Installed::new("stops");
    let sign = installed.0.join("sign");
    let mut started = installed
        .command()
        .arg("wait")
        .arg(&sign)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("started");
    // The app runs once it has printed something.
    let mut first = [0];
    let printed = started.stdout.as_mut().expect("a pipe").read(&mut first);
    assert_eq!(printed.expect("read"), 1);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!sign.exists(), "nobody ended it yet");
    started.kill().expect("ended");
    started.wait().expect("gone");
    assert!(comes(&sign), "the app goes on alone");
    // Its file can be deleted once it is gone.
    let until = Instant::now() + Duration::from_secs(10);
    while std::fs::remove_file(installed.0.join("GFiles.exe")).is_err() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn what_it_starts_keeps_nobody_waiting() {
    let installed = Installed::new("lives");
    let since = Instant::now();
    // Whoever captures the output reads until everyone who has the other end is gone. The window would be one of them.
    let ran = installed.command().arg("live").output().expect("started");
    assert!(ran.status.success(), "{ran:?}");
    assert!(since.elapsed() < Duration::from_secs(6), "it waited for the window");
    // That one ends by itself, and the folder can be deleted.
    while std::fs::remove_file(installed.0.join("GFiles.exe")).is_err() && since.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_reader_who_takes_a_break_gets_everything() {
    let installed = Installed::new("floods");
    let mut started = installed
        .command()
        .arg("flood")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("started");
    // Longer than a program that has ended was waited for once.
    std::thread::sleep(Duration::from_millis(5500));
    let mut all = String::new();
    let mut out = started.stdout.take().expect("a pipe");
    out.read_to_string(&mut all).expect("read");
    assert_eq!(all.lines().count(), 20_001);
    assert!(started.wait().expect("gone").success());
}

#[test]
fn without_the_app_it_says_so() {
    let installed = Installed::new("without");
    std::fs::remove_file(installed.0.join("GFiles.exe")).expect("deleted");
    let ran = installed.command().arg("state").output().expect("started");
    let says = String::from_utf8(ran.stderr).expect("UTF-8");
    assert!(says.contains("GFiles.exe couldn't be started"), "{says}");
    assert_eq!(ran.status.code(), Some(1));
}

/// Whether `file` is there within ten seconds.
fn comes(file: &Path) -> bool {
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        if file.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}
