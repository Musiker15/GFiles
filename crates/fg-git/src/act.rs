//! What someone can have done with a repository.

use crate::names::is_branch_name;
use crate::read::Branch;
use crate::repo::Repo;
use crate::run::{Error, Git, Progress, lossy};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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
    /// The changes couldn't be put on the other branch, and wait in the stash.
    ChangesWait,
    /// The other branch has changed the same lines: both are in the files, and the changes are in the stash as well.
    Conflict,
}

/// A repository to clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clone {
    /// From where ([`crate::address`]).
    pub from: String,
    /// Into this folder, which is made.
    pub into: PathBuf,
}

/// What Git says when only writing the files of a clone failed.
pub(crate) const CLONED: &str = "Clone succeeded, but checkout failed";

/// How a run is stopped, and who hears how far it is.
type Told<'a> = &'a mut dyn FnMut(Progress);

impl Git {
    /// Gets what is new on the server, without changing a file.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn fetch(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        self.act(repo, &["fetch", "--prune", "--progress"], Some(stop), told)
    }

    /// Gets what is new and merges it into the branch that is checked out, or rebases it where the person's settings say
    /// so. It can be stopped until files begin to change.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn pull(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        self.fetch(repo, stop, told)?;
        let upstream = self.said(repo, &["rev-parse", "--symbolic-full-name", "@{upstream}"]);
        let mut args = vec!["pull", "--progress", "--no-edit"];
        // Without a choice Git refuses once both sides have commits. Files merges then.
        if !self.chooses_how(repo) {
            args.push("--no-rebase");
        }
        // What was fetched just now, instead of asking the server once more. Without an upstream Git says what is missing.
        if let Some(upstream) = &upstream {
            args.extend([".", upstream]);
        }
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Stopped);
        }
        self.act(repo, &args, None, told)
    }

    /// Whether the person's settings say what a pull does with commits on both sides.
    fn chooses_how(&self, repo: &Repo) -> bool {
        let own = self.said(repo, &["symbolic-ref", "--short", "HEAD"]);
        let own = own.map(|name| format!("branch.{name}.rebase"));
        let mut keys = ["pull.rebase", "pull.ff"].into_iter().chain(own.as_deref());
        keys.any(|key| self.said(repo, &["config", "--get", key]).is_some())
    }

    /// What `git` answers to `args`, which take no time, as part of something someone asked for. None when it says no.
    fn said(&self, repo: &Repo, args: &[&str]) -> Option<String> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let said = self.doing(&repo.root, &args, None, &mut |_| {}).ok()?;
        Some(lossy(&said).trim().to_owned())
    }

    /// Sends the commits of the branch that is checked out. One without an upstream gets one of its name.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    pub fn push(&self, repo: &Repo, stop: &AtomicBool, told: Told) -> Result<(), Error> {
        let name = self.said(repo, &["symbolic-ref", "HEAD"]);
        let upstream = self.said(repo, &["rev-parse", "--verify", "--quiet", "@{upstream}"]);
        match (name, upstream) {
            // Of a commit without a branch Git says that there is nothing to push to.
            (Some(name), None) => {
                let args = ["push", "--progress", "--set-upstream", "origin", &name];
                self.act(repo, &args, Some(stop), told)
            }
            _ => self.act(repo, &["push", "--progress"], Some(stop), told),
        }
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

    /// How many files have changes that aren't committed, those that Git doesn't know among them. Asked for something that
    /// someone wants done.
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
        let said = self.doing(&repo.root, &args, Some(stop), &mut |_| {})?;
        Ok(said.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()).count())
    }

    /// Checks out `branch`. One of a server gets a branch of its own here, or the one there is. Nothing ends this halfway:
    /// the changes would be neither here nor there.
    ///
    /// # Errors
    ///
    /// When it doesn't work, or a merge is under way. The changes are where they were then, or [`Error::InStash`].
    pub fn check_out(&self, repo: &Repo, branch: &Branch, changes: Changes, told: Told) -> Result<Moved, Error> {
        if let Some(underway) = repo.underway() {
            return Err(Error::Underway(underway));
        }
        if branch.name.starts_with('-') {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let (_, own) = branch.name.split_once('/').unwrap_or(("", &branch.name));
        let there = branch.remote && self.has(repo, &format!("refs/heads/{own}"));
        let mut args = vec!["switch", "--progress"];
        if changes == Changes::Discard {
            args.push("--discard-changes");
        }
        if branch.remote && !there {
            args.push("--track");
        }
        args.push(if there { own } else { &branch.name });
        let stashed = changes != Changes::Discard && self.stash(repo)?;
        let switched = self.act(repo, &args, None, told);
        if !stashed || (switched.is_ok() && changes == Changes::Leave) {
            return switched.map(|()| Moved::Whole);
        }
        // They come along, or back to where they were.
        let back = self.unstash(repo);
        match (switched, back) {
            (Ok(()), back) => Ok(back),
            (Err(error), Moved::Whole) => Err(error),
            (Err(error), _) => Err(Error::InStash(Box::new(error))),
        }
    }

    /// Takes back what [`Self::stash`] put away, as far as it fits.
    fn unstash(&self, repo: &Repo) -> Moved {
        // What was staged is staged again where that works.
        for args in [&["stash", "pop", "--index"][..], &["stash", "pop"]] {
            if self.act(repo, args, None, &mut |_| {}).is_ok() {
                return Moved::Whole;
            }
            if self.is_unmerged(repo) {
                return Moved::Conflict;
            }
        }
        Moved::ChangesWait
    }

    /// Whether files have both sides of a merge in them.
    fn is_unmerged(&self, repo: &Repo) -> bool {
        self.said(repo, &["ls-files", "--unmerged"])
            .is_some_and(|said| !said.is_empty())
    }

    /// Puts what isn't committed into the stash, and says whether there was anything.
    ///
    /// # Errors
    ///
    /// When it doesn't work.
    fn stash(&self, repo: &Repo) -> Result<bool, Error> {
        if self.uncommitted(repo, &AtomicBool::new(false))? == 0 {
            return Ok(false);
        }
        let before = self.top_of_stash(repo);
        self.act(repo, &["stash", "push", "--include-untracked"], None, &mut |_| {})?;
        // Something that Git counts and can't stash, such as a changed submodule, makes no entry.
        Ok(self.top_of_stash(repo) != before)
    }

    /// The number of what was stashed last.
    fn top_of_stash(&self, repo: &Repo) -> Option<String> {
        self.said(repo, &["rev-parse", "--verify", "--quiet", "refs/stash"])
    }

    fn has(&self, repo: &Repo, name: &str) -> bool {
        self.said(repo, &["show-ref", "--verify", "--quiet", name]).is_some()
    }

    /// Makes the branch `name` where the branch or the commit `from` is, and checks it out with `check_out`. Without a
    /// commit there is nowhere to begin: the branch there is gets the name then.
    ///
    /// # Errors
    ///
    /// When it can't be called that, there is one, or it can't be checked out.
    pub fn new_branch(&self, repo: &Repo, name: &str, from: &str, check_out: bool) -> Result<(), Error> {
        if !is_branch_name(name) || from.starts_with('-') {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        if !self.has_commits(repo) {
            return self.act(repo, &["switch", "--create", name], None, &mut |_| {});
        }
        // A tag can have the name of a branch.
        let whole = ["refs/heads/", "refs/remotes/"].map(|of| format!("{of}{from}"));
        let from = whole
            .iter()
            .find(|whole| self.has(repo, whole))
            .map_or(from, |whole| whole);
        let args = if check_out {
            ["switch", "--no-track", "--create", name, from]
        } else {
            ["branch", "--no-track", "--", name, from]
        };
        self.act(repo, &args, None, &mut |_| {})
    }

    fn has_commits(&self, repo: &Repo) -> bool {
        self.said(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_some()
    }

    /// Deletes the branch `name` of this PC, also when it has commits that no other has.
    ///
    /// # Errors
    ///
    /// When it is checked out, or there is none.
    pub fn delete_branch(&self, repo: &Repo, name: &str) -> Result<(), Error> {
        self.act(repo, &["branch", "--delete", "--force", "--", name], None, &mut |_| {})
    }

    /// Makes `folder` a repository.
    ///
    /// # Errors
    ///
    /// When it can't be.
    pub fn init(&self, folder: &Path) -> Result<(), Error> {
        let args = ["init", "--quiet"].map(OsStr::new);
        self.doing(folder, &args, None, &mut |_| {}).map(|_| ())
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
        let cloned = self.doing(above, &args, Some(stop), told).map(|_| ());
        match &cloned {
            // All of it is here but a file that Windows can't have, such as `aux.c`. Git keeps it, and so does this.
            Err(Error::Said(said)) if said.contains(CLONED) => {}
            Err(_) => remove(into),
            Ok(()) => {}
        }
        cloned
    }

    /// # Errors
    ///
    /// Those of [`Git::doing`].
    fn act(&self, repo: &Repo, args: &[&str], stop: Option<&AtomicBool>, told: Told) -> Result<(), Error> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.doing(&repo.root, &args, stop, told).map(|_| ())
    }
}

/// Removes a clone that didn't get done. Git writes its objects protected, which Windows won't delete as they are.
pub(crate) fn remove(folder: &Path) {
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
    // Windows keeps the files of a Git that was just ended for a moment. What stays after two seconds is told by the folder
    // being there.
    for _ in 0..20 {
        writable(folder);
        if std::fs::remove_dir_all(folder).is_ok() || !folder.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
