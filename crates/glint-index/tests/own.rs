//! The app's own index as a process: it answers the app alone, starts once, and ends when it is told to.

// As in `name_costs.rs`.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_index::client::{self, own};
use std::path::Path;
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(20);

/// Waits until `is_so`, for as long as [`SOON`].
fn waits(is_so: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while started.elapsed() < SOON {
        if is_so() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn the_apps_own_index_answers_and_ends_as_it_is_told() {
    assert!(own::stop(Duration::ZERO, false), "there is none to begin with");
    let missing = Path::new("C:/no such folder/glint-index.exe");
    assert!(own::start(missing, None).is_err());
    assert!(!own::is_running());

    // cargo-nextest says where the program is when the tests were built on another machine.
    let program = std::env::var_os("NEXTEST_BIN_EXE_glint-index");
    let program = program.unwrap_or_else(|| env!("CARGO_BIN_EXE_glint-index").into());
    let exe = Path::new(&program);
    own::start(exe, None).unwrap();
    // It runs, so this starts no other.
    own::start(exe, None).unwrap();
    // Where the service runs, that answers in its place.
    assert!(waits(|| client::status().is_ok()));
    assert!(own::is_running());
    assert!(own::stop(SOON, false), "it is told to end by its input");
    assert!(!own::is_running());
    let left = client::status();
    assert!(left.is_err() || left.is_ok_and(|status| !status.own));
}
