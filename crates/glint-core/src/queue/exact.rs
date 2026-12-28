//! The standard library's calls for the queue, each with the path as it is. A name can end in a dot or a space, which
//! Windows drops from a path that is given to it plainly: "report." would be "report", another file. What the queue asks,
//! makes and removes goes through here, or through `glint_win::files`, which does the same.

use glint_win::text::exact_path;
use std::fs::{self, File, Metadata, OpenOptions, ReadDir};
use std::io;
use std::path::{Path, PathBuf};

/// What is at `path` itself, a link as the link.
///
/// # Errors
///
/// When nothing is there, or it can't be asked.
pub(super) fn symlink_metadata(path: &Path) -> io::Result<Metadata> {
    fs::symlink_metadata(exact_path(path))
}

/// What is at `path`, a link as what it points at.
///
/// # Errors
///
/// When nothing is there, or it can't be asked.
pub(super) fn metadata(path: &Path) -> io::Result<Metadata> {
    fs::metadata(exact_path(path))
}

/// Whether there is something at `path`, a link that leads nowhere left out.
pub(super) fn exists(path: &Path) -> bool {
    exact_path(path).exists()
}

/// Whether `path` is a folder, or a link to one.
pub(super) fn is_dir(path: &Path) -> bool {
    exact_path(path).is_dir()
}

/// Whether `path` is a link itself, a junction included, rather than what it points at.
pub(super) fn is_link(path: &Path) -> bool {
    symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

/// Where `path` leads in the end.
///
/// # Errors
///
/// When nothing is there, or it can't be asked.
pub(super) fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(exact_path(path))
}

/// What the link at `path` points at.
///
/// # Errors
///
/// When it isn't a link, or can't be read.
pub(super) fn read_link(path: &Path) -> io::Result<PathBuf> {
    fs::read_link(exact_path(path))
}

/// What is in the folder at `path`.
///
/// # Errors
///
/// When it can't be listed.
pub(super) fn read_dir(path: &Path) -> io::Result<ReadDir> {
    fs::read_dir(exact_path(path))
}

/// Makes the folder at `path`, and those above it.
///
/// # Errors
///
/// When one can't be made.
pub(super) fn create_dir_all(path: &Path) -> io::Result<()> {
    fs::create_dir_all(exact_path(path))
}

/// Removes the empty folder at `path`.
///
/// # Errors
///
/// When it isn't empty, or can't be removed.
pub(super) fn remove_dir(path: &Path) -> io::Result<()> {
    fs::remove_dir(exact_path(path))
}

/// Removes the file at `path`.
///
/// # Errors
///
/// When it can't be removed.
pub(super) fn remove_file(path: &Path) -> io::Result<()> {
    fs::remove_file(exact_path(path))
}

/// Opens the file at `path` as `options` say.
///
/// # Errors
///
/// When it can't be opened.
pub(super) fn open(path: &Path, options: &OpenOptions) -> io::Result<File> {
    options.open(exact_path(path))
}
