//! `GFiles.exe --cli`, as `gfiles` in a terminal starts it, and a GFiles that it opens folders in. That one shows its
//! window, so only the CI runs these tests to the end.

#![expect(clippy::missing_panics_doc, reason = "a test fails by a panic")]

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A portable copy of GFiles, which has nothing to do with one that is installed. It is ended and deleted at the end.
struct Portable(PathBuf);

impl Portable {
    fn new(name: &str) -> Self {
        // cargo-nextest says where the program is when the tests were built on another machine.
        let program = std::env::var_os("NEXTEST_BIN_EXE_GFiles").unwrap_or_else(|| env!("CARGO_BIN_EXE_GFiles").into());
        let folder = std::env::temp_dir().join(format!("gfiles terminal ä {}-{name}", std::process::id()));
        std::fs::create_dir_all(folder.join("files")).expect("a folder");
        for file in ["one.txt", "two.txt", "three.txt"] {
            std::fs::write(folder.join("files").join(file), file).expect("a file");
        }
        std::fs::write(folder.join(".portable"), "").expect("the sign of a portable copy");
        std::fs::copy(program, folder.join("GFiles.exe")).expect("the app");
        Self(folder)
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = Command::new(self.0.join("GFiles.exe"));
        command.arg("--cli").args(args).current_dir(self.0.join("files"));
        // As `gfiles` starts it: a conversion stops when the standard input ends.
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut started = command.spawn().expect("started");
        let _open = started.stdin.take();
        started.wait_with_output().expect("ended")
    }

    /// The windows that are open, as `state --json` has them.
    fn windows(&self) -> Vec<Value> {
        let ran = self.run(&["state", "--json"]);
        assert!(ran.status.success(), "{ran:?}");
        let says: Value = serde_json::from_slice(&ran.stdout).expect("JSON");
        says["windows"].as_array().expect("a list").clone()
    }

    /// Waits until the windows are as `are` wants them.
    fn wait(&self, what: &str, are: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let windows = self.windows();
            if are(&windows) {
                return windows;
            }
            assert!(Instant::now() < until, "{what}: {windows:#?}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Portable {
    fn drop(&mut self) {
        let ran = self.run(&["state", "--json"]);
        let says: Value = serde_json::from_slice(&ran.stdout).unwrap_or_default();
        for window in says["windows"].as_array().into_iter().flatten() {
            let process = window["process"].to_string();
            let _ = Command::new("taskkill").args(["/F", "/PID", &process]).output();
        }
        // Windows lets go of the program a moment after it has ended.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.0).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The tabs of `window`, in all of its panes.
fn tabs(window: &Value) -> Vec<&Value> {
    let panes = window["panes"].as_array().expect("panes");
    panes
        .iter()
        .flat_map(|pane| pane["tabs"].as_array().expect("tabs"))
        .collect()
}

fn shows(window: &Value, folder: &Path) -> bool {
    let is_it = |tab: &Value| tab["active"] == true && tab["path"] == folder.display().to_string();
    tabs(window).into_iter().any(is_it)
}

#[test]
fn it_answers_without_a_window() {
    let copy = Portable::new("alone");
    let ran = copy.run(&["--version"]);
    assert_eq!(
        ran.stdout,
        format!("GFiles {}\n", env!("CARGO_PKG_VERSION")).into_bytes()
    );
    assert!(copy.windows().is_empty(), "nothing was started");
    let ran = copy.run(&["select", "one.txt", "nowhere.txt"]);
    assert_eq!(ran.status.code(), Some(1));
    assert!(copy.windows().is_empty(), "not for something that isn't there");
    assert_eq!(copy.run(&["--what"]).status.code(), Some(2));
}

/// What `ran` wrote to its standard error.
fn error_of(ran: &Output) -> String {
    String::from_utf8(ran.stderr.clone()).expect("UTF-8")
}

#[test]
fn it_converts_a_picture_and_replaces_nothing() {
    let copy = Portable::new("converts");
    let files = copy.0.join("files");
    let picture = include_bytes!("../../../assets/logo/GFiles-256.png");
    std::fs::write(files.join("logo.png"), picture).expect("a picture");
    std::fs::write(files.join("broken.png"), "no picture").expect("a file");
    std::fs::write(files.join("logo.jpg"), "mine").expect("a file");
    let ran = copy.run(&["convert", "logo.png", "--to", "jpg", "--json"]);
    assert!(ran.status.success(), "{ran:?}");
    let says: Value = serde_json::from_slice(&ran.stdout).expect("JSON");
    let made = PathBuf::from(says["made"][0].as_str().expect("a path"));
    assert_eq!(made.parent(), Some(&*files), "beside the original");
    assert!(
        std::fs::read(&made).expect("made").starts_with(&[0xFF, 0xD8, 0xFF]),
        "a JPEG"
    );
    assert_eq!(std::fs::read(files.join("logo.jpg")).expect("still there"), b"mine");
    let ran = copy.run(&["convert", "broken.png", "--to", "jpg"]);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert!(error_of(&ran).contains("broken.png"), "{ran:?}");
    assert!(copy.windows().is_empty(), "no window for that");
}

#[test]
fn a_program_that_gfiles_downloaded_is_used() {
    let copy = Portable::new("tools");
    // Any program will do to be found. This one looks for files, and ends at once.
    let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows' folder"));
    let folder = copy.0.join("data").join("tools").join("ffmpeg");
    std::fs::create_dir_all(&folder).expect("a folder");
    for name in ["ffmpeg.exe", "ffprobe.exe"] {
        std::fs::copy(windows.join("System32").join("where.exe"), folder.join(name)).expect("a program");
    }
    std::fs::write(copy.0.join("files").join("a.wav"), "no sound").expect("a file");
    let ran = copy.run(&["convert", "a.wav", "--to", "mp3"]);
    assert_eq!(ran.status.code(), Some(1), "it can't convert it");
    assert!(!error_of(&ran).contains("isn't on this PC"), "{ran:?}");
}

#[test]
fn a_search_says_that_no_window_is_open() {
    // Where an installed copy has turned the service on, that answers.
    if std::env::var_os("CI").is_none() {
        return;
    }
    let ran = Portable::new("searches").run(&["search", "one"]);
    assert_eq!(ran.status.code(), Some(1), "{ran:?}");
    assert!(error_of(&ran).contains("only while it is open"), "{ran:?}");
}

#[test]
fn it_opens_folders_and_selects_files_in_the_window() {
    if std::env::var_os("CI").is_none() {
        return;
    }
    let copy = Portable::new("window");
    let files = copy.0.join("files");
    // None runs yet: this starts one.
    let ran = copy.run(&["select", "one.txt", "two.txt"]);
    assert!(ran.status.success(), "{ran:?}");
    let selected = ["one.txt", "two.txt"].map(|name| Value::from(files.join(name).display().to_string()));
    copy.wait("both are selected", |windows| {
        let [window] = windows else { return false };
        shows(window, &files)
            && tabs(window)
                .iter()
                .any(|tab| tab["selected"].as_array().is_some_and(|all| all[..] == selected))
    });
    // The one that runs opens it, by a path from the terminal's folder.
    let ran = copy.run(&["open", ".."]);
    assert!(ran.status.success(), "{ran:?}");
    copy.wait(
        "the folder over it",
        |windows| matches!(windows, [window] if shows(window, &copy.0)),
    );
    let ran = copy.run(&["open", "--new-window", "one.txt"]);
    assert!(ran.status.success(), "{ran:?}");
    let windows = copy.wait("a second window", |windows| windows.len() == 2);
    assert!(shows(&windows[0], &copy.0), "the first one stays");
    copy.wait("the file's folder", |windows| {
        windows.get(1).is_some_and(|second| shows(second, &files))
    });
    // A place that has a name goes to the window that runs, which knows where it is.
    let ran = copy.run(&["open", "--new-window", "shell:Windows"]);
    assert!(ran.status.success(), "{ran:?}");
    let named = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows' folder"));
    copy.wait("the folder with a name", |windows| {
        let is_it = |tab: &&Value| {
            let path = tab["path"].as_str().map(str::to_lowercase);
            path == named.to_str().map(str::to_lowercase)
        };
        windows.len() == 3 && windows.iter().any(|window| tabs(window).iter().any(is_it))
    });
}
