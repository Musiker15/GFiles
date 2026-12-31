//! The process that reads models, for `tests/process.rs`, as `GFiles.exe` is it.
#![forbid(unsafe_code)]

fn main() {
    std::process::exit(fg_models::worker().unwrap_or(2));
}
