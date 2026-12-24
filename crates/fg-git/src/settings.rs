//! What the settings of a repository itself name, looked through before `git` reads anything there. They came with the
//! repository: from an archive, a stick, another person.
//!
//! Each file is read on its own, without being in the repository and without what it includes, so that nothing is
//! followed before it was looked at.

use crate::repo::{Repo, computer_of};
use crate::run::{Error, Git};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// How many files with settings may lead to one another.
const MOST_FILES: usize = 32;

/// Settings that are addresses, not places on a disk: `git` follows none of them while it only reads.
const ADDRESSES: [&str; 4] = ["remote.", "url.", "branch.", "submodule."];

impl Git {
    /// The settings that switch off what `repo` could have run, beyond those that are the same for every repository.
    ///
    /// # Errors
    ///
    /// [`Error::Unsafe`] when a setting leads to another computer, or can't be told from others by its name.
    pub(crate) fn harmless(&self, repo: &Repo, stop: &AtomicBool) -> Result<Vec<(OsString, &'static str)>, Error> {
        let here = computer_of(&repo.root);
        let away = |path: &str| computer_of(Path::new(path)).is_some_and(|there| Some(there) != here);
        // Where a repository keeps objects that it shares with others.
        let borrowed = std::fs::read(repo.shared.join("objects").join("info").join("alternates")).unwrap_or_default();
        if String::from_utf8_lossy(&borrowed).lines().any(away) {
            return Err(Error::Unsafe);
        }
        let mut files = vec![repo.shared.join("config"), repo.own.join("config.worktree")];
        let (mut seen, mut filters, mut extends_lfs) = (HashSet::new(), Vec::new(), false);
        while let Some(file) = files.pop() {
            if !seen.insert(file.clone()) || !file.is_file() {
                continue;
            }
            if seen.len() > MOST_FILES {
                return Err(Error::Unsafe);
            }
            for (key, value) in self.settings_in(&file, stop)? {
                let start = key.to_ascii_lowercase();
                if !ADDRESSES.iter().any(|address| start.starts_with(address)) && away(&value) {
                    return Err(Error::Unsafe);
                }
                if start == "include.path"
                    || (start.starts_with("includeif.") && start.rsplit('.').next() == Some("path"))
                {
                    files.push(included(&value, &file));
                }
                extends_lfs |= start.starts_with("lfs.extension.");
                if let Some(end) = key.rfind('.').filter(|end| start.starts_with("filter.") && *end > 6) {
                    let driver = key.get(..=end).unwrap_or_default().to_owned();
                    if !filters.contains(&driver) {
                        filters.push(driver);
                    }
                }
            }
        }
        // Git LFS is the person's own filter, and starts the programs that a repository names as its extensions.
        if extends_lfs {
            filters.push("filter.lfs.".to_owned());
        }
        let off = [("clean", ""), ("smudge", ""), ("process", ""), ("required", "false")];
        let each = filters
            .iter()
            .flat_map(|driver| off.map(|(what, value)| (format!("{driver}{what}").into(), value)));
        Ok(each.collect())
    }

    /// The settings in `file` and in no other.
    ///
    /// # Errors
    ///
    /// When it can't be read, and [`Error::Unsafe`] for one that isn't UTF-8: it couldn't be named to be switched off.
    fn settings_in(&self, file: &Path, stop: &AtomicBool) -> Result<Vec<(String, String)>, Error> {
        let args = [
            OsStr::new("config"),
            "--file".as_ref(),
            file.as_os_str(),
            "--no-includes".as_ref(),
        ];
        let args = [&args[..], &["--list", "-z"].map(OsStr::new)].concat();
        let said = self.outside(&args, stop)?;
        let mut settings = Vec::new();
        for entry in said.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()) {
            let entry = std::str::from_utf8(entry).map_err(|_| Error::Unsafe)?;
            let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
            settings.push((key.to_owned(), value.to_owned()));
        }
        Ok(settings)
    }
}

/// Where `value`, included by `file`, is.
fn included(value: &str, file: &Path) -> PathBuf {
    if let Some(below) = value.strip_prefix("~/") {
        return std::env::home_dir().unwrap_or_default().join(below);
    }
    file.parent().unwrap_or(file).join(value)
}
