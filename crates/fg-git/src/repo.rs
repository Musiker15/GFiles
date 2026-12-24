//! Finding the repository a folder is in and reading what it has checked out, from its files alone: that is asked for
//! each folder that is opened, and starting `git` takes longer than listing one.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// The largest file read here. What Git keeps in them is a line.
const MOST: u64 = 64 * 1024;

/// A repository with files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repo {
    /// The folder with its files.
    pub root: PathBuf,
    /// Where Git keeps what belongs to this folder alone: `HEAD`, the index.
    pub own: PathBuf,
    /// Where it keeps what all worktrees share: the branches, the settings.
    pub shared: PathBuf,
}

/// What is checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// This branch.
    Branch(String),
    /// A commit and no branch, by the beginning of its number.
    Commit(String),
}

/// What Git is in the middle of, which has to be ended before other branches can be checked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Underway {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

impl Repo {
    /// The repository that `folder` is in. Inside of `.git` there is none.
    #[must_use]
    pub fn of(folder: &Path) -> Option<Self> {
        if folder.components().any(|part| is_git(&part)) {
            return None;
        }
        folder.ancestors().find_map(Self::at)
    }

    /// The repository whose files are right in `root`.
    fn at(root: &Path) -> Option<Self> {
        let entry = root.join(".git");
        let own = match fs::metadata(&entry) {
            Ok(there) if there.is_dir() => entry,
            // A worktree or a submodule: the file says where it is.
            Ok(_) => {
                let text = read(&entry)?;
                here(root, absolute(root, text.strip_prefix("gitdir:")?.trim()))?
            }
            Err(_) => return None,
        };
        if !own.join("HEAD").is_file() {
            return None;
        }
        let shared = match read(&own.join("commondir")) {
            Some(text) => here(root, absolute(&own, text.trim()))?,
            None => own.clone(),
        };
        Some(Self {
            root: root.to_path_buf(),
            own,
            shared,
        })
    }

    /// What is checked out. `None` when it can't be read, as where Git keeps the branches in a table
    /// ([`Self::has_table`]).
    #[must_use]
    pub fn head(&self) -> Option<Head> {
        let text = read(&self.own.join("HEAD"))?;
        let text = text.trim();
        if let Some(name) = text.strip_prefix("ref:") {
            let name = name.trim();
            let name = name.strip_prefix("refs/heads/").unwrap_or(name);
            return (name != ".invalid").then(|| Head::Branch(name.to_owned()));
        }
        let number = text.len() >= 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        number.then(|| Head::Commit(text.chars().take(7).collect()))
    }

    /// Whether the branches are in a table that only Git reads. Its `HEAD` says nothing then.
    #[must_use]
    pub fn has_table(&self) -> bool {
        self.shared.join("reftable").is_dir()
    }

    /// What Git is in the middle of here.
    #[must_use]
    pub fn underway(&self) -> Option<Underway> {
        [
            ("rebase-merge", Underway::Rebase),
            ("rebase-apply", Underway::Rebase),
            ("MERGE_HEAD", Underway::Merge),
            ("CHERRY_PICK_HEAD", Underway::CherryPick),
            ("REVERT_HEAD", Underway::Revert),
            ("BISECT_LOG", Underway::Bisect),
        ]
        .into_iter()
        .find_map(|(file, underway)| self.own.join(file).exists().then_some(underway))
    }
}

fn is_git(part: &Component) -> bool {
    matches!(part, Component::Normal(name) if name.eq_ignore_ascii_case(".git"))
}

/// `path`, unless it leads to another computer than `root` is on: a folder that is only looked at must not have Windows
/// sign in anywhere.
fn here(root: &Path, path: PathBuf) -> Option<PathBuf> {
    let there = computer_of(&path);
    (there.is_none() || there == computer_of(root)).then_some(path)
}

/// The other computer that `path` is on, in small letters. None for one on this PC, and for a drive with a letter.
#[expect(
    clippy::disallowed_methods,
    reason = "only the beginning counts, and no path is made of it"
)]
pub(crate) fn computer_of(path: &Path) -> Option<String> {
    let text = path.to_string_lossy().replace('/', "\\");
    let rest = text.strip_prefix(r"\\")?;
    // `\\?\C:\` is a drive, `\\?\UNC\server\` isn't.
    let rest = match rest.strip_prefix(['?', '.']).and_then(|rest| rest.strip_prefix('\\')) {
        Some(device) => match device.split_at_checked(4) {
            Some((unc, rest)) if unc.eq_ignore_ascii_case(r"UNC\") => rest,
            _ => return None,
        },
        None => rest,
    };
    Some(rest.split('\\').next().unwrap_or_default().to_lowercase())
}

fn absolute(from: &Path, path: &str) -> PathBuf {
    // `join` takes an absolute one as it is. Git writes `/` between the parts.
    let joined = from.join(path.replace('/', "\\"));
    std::path::absolute(&joined).unwrap_or(joined)
}

/// The text of a small file. `None` for a big one, one that isn't there, and one that isn't text.
fn read(path: &Path) -> Option<String> {
    let small = fs::metadata(path).ok()?.len() <= MOST;
    small.then(|| fs::read_to_string(path).ok()).flatten()
}
