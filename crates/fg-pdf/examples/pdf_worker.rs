//! The process that reads PDFs, for `tests/process.rs`, as `GFiles.exe` is it.
#![forbid(unsafe_code)]

fn main() {
    std::process::exit(fg_pdf::worker().unwrap_or(2));
}
