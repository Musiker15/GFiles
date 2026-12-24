//! Alternate data streams: more content that a file on NTFS can have beside its own, each with a name.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Whether `name` can be that of a stream.
#[must_use]
pub fn is_stream_name(name: &str) -> bool {
    let forbidden = |letter: char| matches!(letter, '\\' | '/' | ':') || letter.is_control();
    !name.trim().is_empty() && name.encode_utf16().count() <= 255 && !name.contains(forbidden)
}

/// Gives the file at `path` an empty stream called `name`. The file's date stays, and so does its write protection.
///
/// # Errors
///
/// `AlreadyExists` when it has one, or when the drive has no streams or Windows refuses.
pub fn add_stream(path: &Path, name: &str) -> io::Result<()> {
    if !is_stream_name(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let before = std::fs::metadata(path)?;
    let protected = before.permissions().readonly();
    if protected {
        protect(path, false)?;
    }
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(at(path, name))
        .and_then(|mut stream| {
            stream.flush()?;
            // The dates belong to the file, whichever of its streams is written.
            match before.modified() {
                Ok(modified) => stream.set_modified(modified),
                Err(_) => Ok(()),
            }
        });
    if protected {
        protect(path, true)?;
    }
    made
}

/// The path of the stream `name` of the file at `path`.
fn at(path: &Path, name: &str) -> PathBuf {
    let mut path = OsString::from(path);
    path.push(":");
    path.push(name);
    path.into()
}

/// Has the file at `path` write protected, or not.
///
/// # Errors
///
/// When Windows won't.
fn protect(path: &Path, on: bool) -> io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_readonly(on);
    std::fs::set_permissions(path, permissions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcut::tests::Dir;
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_file_gets_a_stream_and_keeps_its_date_and_protection() {
        let dir = Dir::new("stream");
        let file = dir.file("a.txt");
        let old = SystemTime::now() - Duration::from_hours(25);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(old)
            .unwrap();
        protect(&file, true).unwrap();
        add_stream(&file, "Notiz ä").unwrap();
        let after = std::fs::metadata(&file).unwrap();
        assert!(after.permissions().readonly());
        assert_eq!(after.modified().unwrap(), old);
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        let names: Vec<_> = glint_win::files::streams(&file)
            .unwrap()
            .into_iter()
            .map(|stream| stream.name)
            .collect();
        assert!(names.iter().any(|name| name == ":Notiz ä:$DATA"), "{names:?}");
        assert_eq!(
            add_stream(&file, "Notiz ä").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        protect(&file, false).unwrap();
    }

    #[test]
    fn names_that_would_be_something_else_are_refused() {
        for name in ["", "  ", "a:b", "a\\b", "a/b", "a\nb", "a:$DATA", &"x".repeat(256)] {
            assert!(!is_stream_name(name), "{name:?}");
        }
        assert!(is_stream_name("Zone.Identifier") && is_stream_name("a b"));
    }
}
