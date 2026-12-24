//! What someone can have done with a repository.

use crate::names::is_branch_name;
use crate::read::Branch;
use crate::repo::{Head, Repo};
use crate::run::{Error, Git, Progress};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// What becomes of changes that aren't committed when another branch is checked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Changes {
    /// They wait on the branch they were made on, in Git's stash.
    Leave,
    /// They come along.
    Bring,
    /// They are lost.
    Discard,
}

/// How checking out another branch went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// As asked.
    Whole,
    /// The changes didn't fit on the other branch, and wait in the stash.
    ChangesWait,
}

/// A repository to clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clone {
    /// From where ([`crate::address`]).
    pub from: String,
    /// Into this folder, which is made.
    pub into: PathBuf,
}

/// How a run is stopped, and who hears how far it is.
type Told<'a> = &'a mut dyn FnMut(Progress);

impl Git {
    /// Gets what is new on the server, without changing a file.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn fetch(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        self.act(repo, &["fetch", "--prune", "--progress"], stop, told)
    }

    /// Gets what is new and merges it into the branch that is checked out, or rebases it where the person's settings say
    /// so.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn pull(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let mut args = vec!["pull", "--prune", "--progress", "--no-edit"];
        // Without a choice Git refuses once both sides have commits. Files merges then.
        let chosen = r"^(pull\.(rebase|ff)|branch\..*\.rebase)$";
        let chosen = self.doing(
            &repo.root,
            &["config", "--get-regexp", chosen].map(OsStr::new),
            stop,
            &mut |_| {},
        );
        if chosen.is_err() {
            args.push("--no-rebase");
        }
        self.act(repo, &args, stop, told)
    }

    /// Sends the commits of the branch that is checked out. One without an upstream gets one of its name.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn push(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let Some(Head::Branch(name)) = repo.head() else {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        };
        let known = self.current(repo, stop)?;
        if known.is_some_and(|branch| branch.upstream.is_some()) {
            return self.act(repo, &["push", "--progress"], stop, told);
        }
        let to = format!("refs/heads/{name}");
        self.act(
            repo,
            &["push", "--progress", "--set-upstream", "origin", &to],
            stop,
            told,
        )
    }

    /// Pulls, and pushes once that worked.
    ///
    /// # Errors
    ///
    /// When either doesn't work or it is stopped.
    pub fn sync(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        self.pull(repo, stop, told)?;
        self.push(repo, stop, told)
    }

    /// How many files have changes that aren't committed, those that Git doesn't know among them.
    ///
    /// # Errors
    ///
    /// When it can't be told.
    pub fn uncommitted(&self, repo: &Repo, stop: &AtomicBool) -> Result<usize, Error> {
        let args = [
            "status",
            "--porcelain",
            "-z",
            "--no-renames",
            "--ignore-submodules=dirty",
        ]
        .map(OsStr::new);
        let said = self.reading(repo, &repo.root, &args, stop)?;
        Ok(said.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()).count())
    }

    /// Checks out `branch`. One of a server gets a branch of its own here, or the one there is.
    ///
    /// # Errors
    ///
    /// When it doesn't work. The changes are where they were then.
    pub fn check_out(
        &self,
        repo: &Repo,
        branch: &Branch,
        changes: Changes,
        stop: &AtomicBool,
        told: Told,
    ) -> Result<Moved, Error> {
        let (_, own) = branch.name.split_once('/').unwrap_or(("", &branch.name));
        let here = format!("refs/heads/{own}");
        let there = branch.remote && self.has(repo, &here, stop);
        let mut args = vec!["switch", "--progress"];
        if changes == Changes::Discard {
            args.push("--discard-changes");
        }
        if branch.remote && !there {
            args.push("--track");
        }
        args.push(if there { own } else { &branch.name });
        if branch.name.starts_with('-') {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let stashed = changes != Changes::Discard && self.stash(repo, stop)?;
        let switched = self.act(repo, &args, stop, told);
        if !stashed || (switched.is_ok() && changes == Changes::Leave) {
            return switched.map(|()| Moved::Whole);
        }
        // They come along, or back to where they were. Nobody can stop that halfway.
        let never = AtomicBool::new(false);
        let back = self.act(repo, &["stash", "pop", "--index"], &never, &mut |_| {});
        let back = back.or_else(|_| self.act(repo, &["stash", "pop"], &never, &mut |_| {}));
        switched?;
        Ok(if back.is_ok() { Moved::Whole } else { Moved::ChangesWait })
    }

    /// Puts what isn't committed into the stash, and says whether there was anything.
    ///
    /// # Errors
    ///
    /// When it doesn't work.
    fn stash(&self, repo: &Repo, stop: &AtomicBool) -> Result<bool, Error> {
        if self.uncommitted(repo, stop)? == 0 {
            return Ok(false);
        }
        let before = self.stashes(repo, stop);
        self.act(repo, &["stash", "push", "--include-untracked"], stop, &mut |_| {})?;
        // Something that Git counts and can't stash, such as a changed submodule, makes no entry.
        Ok(self.stashes(repo, stop) > before)
    }

    fn stashes(&self, repo: &Repo, stop: &AtomicBool) -> usize {
        let args = ["stash", "list", "-z", "--format=%H"].map(OsStr::new);
        let said = self.reading(repo, &repo.root, &args, stop).unwrap_or_default();
        said.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()).count()
    }

    fn has(&self, repo: &Repo, name: &str, stop: &AtomicBool) -> bool {
        let args = ["show-ref", "--verify", "--quiet", name].map(OsStr::new);
        self.reading(repo, &repo.root, &args, stop).is_ok()
    }

    /// Makes the branch `name` where `from` is, and checks it out with `check_out`.
    ///
    /// # Errors
    ///
    /// When it can't be called that, there is one, or it can't be checked out.
    pub fn new_branch(
        &self,
        repo: &Repo,
        name: &str,
        from: &str,
        check_out: bool,
        stop: &AtomicBool,
    ) -> Result<(), Error> {
        if !is_branch_name(name) || from.starts_with('-') {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let args = if check_out {
            ["switch", "--no-track", "--create", name, from]
        } else {
            ["branch", "--no-track", "--", name, from]
        };
        self.act(repo, &args, stop, &mut |_| {})
    }

    /// Deletes the branch `name` of this PC, also when it has commits that no other has.
    ///
    /// # Errors
    ///
    /// When it is checked out, or there is none.
    pub fn delete_branch(&self, repo: &Repo, name: &str, stop: &AtomicBool) -> Result<(), Error> {
        self.act(repo, &["branch", "--delete", "--force", "--", name], stop, &mut |_| {})
    }

    /// Makes `folder` a repository.
    ///
    /// # Errors
    ///
    /// When it can't be.
    pub fn init(&self, folder: &Path) -> Result<(), Error> {
        let args = ["init", "--quiet"].map(OsStr::new);
        self.doing(folder, &args, &AtomicBool::new(false), &mut |_| {})
            .map(|_| ())
    }

    /// Clones what `clone` says. A folder that wasn't there is gone again when it doesn't work.
    ///
    /// # Errors
    ///
    /// When there is something in the folder already, or it doesn't work or is stopped.
    pub fn clone_repo(&self, clone: &Clone, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let from = crate::address(&clone.from).ok_or(io::ErrorKind::InvalidInput);
        self.clone_from(&from.map_err(io::Error::from)?, &clone.into, stop, told)
    }

    /// # Errors
    ///
    /// As [`Self::clone_repo`].
    pub(crate) fn clone_from(&self, from: &str, into: &Path, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let above = into
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)
            .map_err(io::Error::from)?;
        std::fs::create_dir_all(above)?;
        // Made here, so that it is known to be ours if it has to go again.
        std::fs::create_dir(into)?;
        let args = ["clone", "--progress", "--"].map(OsStr::new);
        let args = [&args[..], &[OsStr::new(from), into.as_os_str()]].concat();
        let cloned = self.doing(above, &args, stop, told).map(|_| ());
        if cloned.is_err() {
            remove(into);
        }
        cloned
    }

    /// # Errors
    ///
    /// Those of [`Git::doing`].
    fn act(&self, repo: &Repo, args: &[&str], stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.doing(&repo.root, &args, stop, told).map(|_| ())
    }
}

/// Removes a clone that didn't get done. Git writes its objects protected, which Windows won't delete as they are.
fn remove(folder: &Path) {
    fn writable(folder: &Path) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                writable(&entry.path());
            } else if let Ok(mut permissions) = entry.metadata().map(|data| data.permissions())
                && permissions.readonly()
            {
                #[expect(
                    clippy::permissions_set_readonly_false,
                    reason = "on Windows this only takes the attribute away"
                )]
                permissions.set_readonly(false);
                let _ = std::fs::set_permissions(entry.path(), permissions);
            }
        }
    }
    writable(folder);
    // What stays is told by the folder being there.
    let _ = std::fs::remove_dir_all(folder);
}
