//! The start by which GFiles gives an item to another owner, as the program itself. Not as an administrator here: a file
//! of this user goes to this user.

#![expect(clippy::missing_panics_doc, reason = "a test fails by a panic")]

use fg_properties::{item_number, rights};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// A file of this test's own, gone when it is dropped.
struct Own(PathBuf);

impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The code GFiles ends with, started to set an owner. One that shows a window doesn't end.
fn ends_with(item: &str, path: &Path) -> Option<i32> {
    let me = rights(path).expect("read").owner.expect("it has one");
    // cargo-nextest says where the program is when the tests were built on another machine.
    let program = std::env::var_os("NEXTEST_BIN_EXE_GFiles").unwrap_or_else(|| env!("CARGO_BIN_EXE_GFiles").into());
    let mut started = Command::new(program)
        .args(["--set-owner", me.as_str(), item])
        .arg(path)
        .spawn()
        .expect("started");
    let from = Instant::now();
    loop {
        if let Some(ended) = started.try_wait().expect("asked") {
            return ended.code();
        }
        if from.elapsed() > Duration::from_secs(20) {
            started.kill().expect("ended");
            started.wait().expect("gone");
            panic!("GFiles goes on running");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn setting_an_owner_shows_no_window() {
    let path = std::env::temp_dir().join(format!("gfiles owner ä {}.txt", std::process::id()));
    std::fs::write(&path, "a").expect("written");
    let file = Own(path);
    let item = item_number(&file.0).expect("it has one");
    assert_eq!(ends_with(&item, &file.0), Some(0));
    // That it ends with an error tells it from a start that hands its folder to a running GFiles.
    assert_eq!(ends_with("0:0", &file.0), Some(87));
}
