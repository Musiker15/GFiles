//! Where the window's Git comes from: `git` on this PC, a fake in tests.

use fg_git::{Branch, Changes, Clone as Cloning, Error, Git, Head, Moved, Progress, Repo, Underway};
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

/// What the files of a repository say without starting `git`. Another answer means that something happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Look {
    pub(crate) repo: Repo,
    pub(crate) head: Head,
    pub(crate) underway: Option<Underway>,
    /// When each of the files changed that `git` writes when something is committed, fetched or pushed.
    pub(crate) written: Vec<Option<SystemTime>>,
}

/// What can be done with the repository of the folder shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Fetch,
    Pull,
    Push,
    /// Pulls, then pushes.
    Sync,
    /// Checks out a branch, and does this with changes that aren't committed.
    CheckOut(Branch, Changes),
    /// Makes a branch where another is, and checks it out if wanted.
    NewBranch {
        name: String,
        from: String,
        check_out: bool,
    },
    Delete(String),
}

impl Act {
    /// Whether someone can end it halfway. What changes files here has to be done to its end.
    pub(crate) fn stops(&self) -> bool {
        matches!(self, Self::Fetch | Self::Pull | Self::Push | Self::Sync)
    }
}

/// Blocks, all of it but [`Backend::installed`] after the first time.
pub(crate) trait Backend: Send + Sync {
    /// Whether there is a `git`.
    fn installed(&self) -> bool;
    /// Which `git` there is, to be read by people.
    fn version(&self) -> Option<String>;
    /// The code editors there are, by their id and name.
    fn editors(&self) -> Vec<(&'static str, &'static str)>;
    fn look(&self, folder: &Path) -> Option<Look>;
    /// The branch that is checked out ([`Git::current`]).
    ///
    /// # Errors
    ///
    /// When it can't be told.
    fn current(&self, repo: &Repo) -> Result<Option<Branch>, Error>;
    /// The branches ([`Git::branches`]).
    ///
    /// # Errors
    ///
    /// When they can't be told.
    fn branches(&self, repo: &Repo) -> Result<Vec<Branch>, Error>;
    /// How many files aren't committed ([`Git::uncommitted`]).
    ///
    /// # Errors
    ///
    /// When it can't be told.
    fn uncommitted(&self, repo: &Repo) -> Result<usize, Error>;
    /// Does `act`.
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    fn act(&self, repo: &Repo, act: &Act, stop: &AtomicBool, told: &mut dyn FnMut(Progress)) -> Result<Moved, Error>;
    /// Makes `folder` a repository ([`Git::init`]).
    ///
    /// # Errors
    ///
    /// When it can't be.
    fn init(&self, folder: &Path) -> Result<(), Error>;
    /// Clones a repository ([`Git::clone_repo`]).
    ///
    /// # Errors
    ///
    /// When it doesn't work or is stopped.
    fn clone_repo(&self, clone: &Cloning, stop: &AtomicBool, told: &mut dyn FnMut(Progress)) -> Result<(), Error>;
}

/// The `git` of this PC.
#[derive(Default)]
pub(crate) struct OnPc {
    /// The one found last. One that isn't there is looked for again: someone may install it meanwhile.
    found: Mutex<Option<Git>>,
}

impl OnPc {
    /// # Errors
    ///
    /// `NotFound` without one.
    fn git(&self) -> Result<Git, Error> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        if found.is_none() {
            *found = Git::find();
        }
        found
            .clone()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound).into())
    }
}

impl Backend for OnPc {
    fn installed(&self) -> bool {
        self.git().is_ok()
    }

    fn version(&self) -> Option<String> {
        self.git().ok()?.version().ok()
    }

    fn editors(&self) -> Vec<(&'static str, &'static str)> {
        let found = glint_core::host::async_runtime::block_on(glint_core::openers::openers()).unwrap_or_default();
        found
            .iter()
            .filter(|one| !one.terminal)
            .map(|one| (one.id, one.name))
            .collect()
    }

    fn look(&self, folder: &Path) -> Option<Look> {
        let repo = Repo::of(folder)?;
        let head = match repo.head() {
            Some(head) => head,
            None if repo.has_table() => self.git().ok()?.head(&repo, &AtomicBool::new(false)).ok()?,
            None => return None,
        };
        let mut files = vec![
            repo.own.join("HEAD"),
            repo.own.join("index"),
            repo.own.join("COMMIT_EDITMSG"),
        ];
        files.extend(["FETCH_HEAD", "packed-refs", "config", "reftable"].map(|name| repo.shared.join(name)));
        if let Head::Branch(name) = &head {
            files.push(repo.shared.join("refs").join("heads").join(name));
            files.push(repo.shared.join("refs").join("remotes").join("origin").join(name));
        }
        let written = files
            .iter()
            .map(|file| std::fs::metadata(file).and_then(|data| data.modified()).ok());
        Some(Look {
            head,
            underway: repo.underway(),
            written: written.collect(),
            repo,
        })
    }

    fn current(&self, repo: &Repo) -> Result<Option<Branch>, Error> {
        self.git()?.current(repo, &AtomicBool::new(false))
    }

    fn branches(&self, repo: &Repo) -> Result<Vec<Branch>, Error> {
        self.git()?.branches(repo, &AtomicBool::new(false))
    }

    fn uncommitted(&self, repo: &Repo) -> Result<usize, Error> {
        self.git()?.uncommitted(repo, &AtomicBool::new(false))
    }

    fn act(&self, repo: &Repo, act: &Act, stop: &AtomicBool, told: &mut dyn FnMut(Progress)) -> Result<Moved, Error> {
        let git = self.git()?;
        match act {
            Act::Fetch => git.fetch(repo, stop, told),
            Act::Pull => git.pull(repo, stop, told),
            Act::Push => git.push(repo, stop, told),
            Act::Sync => git.sync(repo, stop, told),
            Act::CheckOut(branch, changes) => return git.check_out(repo, branch, *changes, told),
            Act::NewBranch { name, from, check_out } => git.new_branch(repo, name, from, *check_out),
            Act::Delete(name) => git.delete_branch(repo, name),
        }
        .map(|()| Moved::Whole)
    }

    fn init(&self, folder: &Path) -> Result<(), Error> {
        self.git()?.init(folder)
    }

    fn clone_repo(&self, clone: &Cloning, stop: &AtomicBool, told: &mut dyn FnMut(Progress)) -> Result<(), Error> {
        self.git()?.clone_repo(clone, stop, told)
    }
}
