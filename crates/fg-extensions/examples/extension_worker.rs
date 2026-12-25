//! The process an extension runs in, for the tests: `GFiles.exe` itself is it otherwise.

fn main() {
    std::process::exit(fg_extensions::worker().unwrap_or(9));
}
