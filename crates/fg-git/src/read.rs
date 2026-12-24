//! What a repository says of its branches and its files.

use crate::repo::Repo;
use crate::run::{Error, Git, lossy};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

/// The most branches listed of either kind, the latest first.
const MOST_BRANCHES: usize = 30;
/// What is asked of each branch ([`branch_of`]).
const FORMAT: &str = "--format=%(HEAD)%00%(refname)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(symref)";

/// A branch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    /// What it is called: `main`, and `origin/main` for one of a server.
    pub name: String,
    /// Whether it is a server's.
    pub remote: bool,
    /// Whether it is checked out.
    pub current: bool,
    /// The branch of a server it goes with.
    pub upstream: Option<String>,
    /// How many commits it has that its upstream lacks.
    pub ahead: u32,
    /// How many commits its upstream has that it lacks.
    pub behind: u32,
}

/// What became of a file since the last commit. A folder is [`Change::Modified`] when anything in it isn't as it was, and
/// new or ignored only as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Change {
    /// Both sides of a merge changed it.
    Conflict,
    Modified,
    Added,
    Renamed,
    Deleted,
    /// Git doesn't know it.
    Untracked,
    /// Git was told to leave it alone.
    Ignored,
}

/// A commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// Its number.
    pub id: String,
    pub author: String,
    /// When it was written.
    pub at: SystemTime,
    /// The first line of its message.
    pub subject: String,
}

impl Git {
    /// The branches of `repo`, the latest first, those of this PC before those of servers.
    ///
    /// # Errors
    ///
    /// Those of [`Git::reading`].
    pub fn branches(&self, repo: &Repo, stop: &AtomicBool) -> Result<Vec<Branch>, Error> {
        let count = format!("--count={MOST_BRANCHES}");
        let mut all = Vec::new();
        for (of, remote) in [("refs/heads/", false), ("refs/remotes/", true)] {
            let args = ["for-each-ref", "--sort=-committerdate", &count, FORMAT, of].map(OsStr::new);
            let said = lossy(&self.reading(repo, &repo.root, &args, stop)?);
            all.extend(said.lines().filter_map(|line| branch_of(line, of, remote)));
        }
        Ok(all)
    }

    /// The branch that is checked out, with how far it is from its upstream. `None` for a commit without a branch, and
    /// before the first commit.
    ///
    /// # Errors
    ///
    /// Those of [`Git::reading`].
    pub fn current(&self, repo: &Repo, stop: &AtomicBool) -> Result<Option<Branch>, Error> {
        let Some(crate::Head::Branch(name)) = repo.head() else {
            return Ok(None);
        };
        let whole = format!("refs/heads/{name}");
        let args = ["for-each-ref", FORMAT, &whole].map(OsStr::new);
        let said = lossy(&self.reading(repo, &repo.root, &args, stop)?);
        let found = said.lines().filter_map(|line| branch_of(line, "refs/heads/", false));
        Ok(found.into_iter().find(|branch| branch.name == name))
    }

    /// What became of the files and folders right in `folder`, by their names. What isn't named is as it was committed.
    ///
    /// # Errors
    ///
    /// Those of [`Git::reading`].
    pub fn changes(&self, repo: &Repo, folder: &Path, stop: &AtomicBool) -> Result<HashMap<String, Change>, Error> {
        let args = [
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=normal",
            "--ignored=matching",
            // Would run `git` in them, with settings of their own.
            "--ignore-submodules=dirty",
            "--",
            ".",
        ];
        let said = self.reading(repo, folder, &args.map(OsStr::new), stop)?;
        Ok(changes_in(&said, &below(repo, folder)))
    }

    /// The last commit of each of `names`, files and folders right in `folder`. One that no commit has is left out, and so
    /// is one whose commit is so far back that it isn't found in time.
    ///
    /// # Errors
    ///
    /// Those of [`Git::reading`].
    pub fn last_commits(
        &self,
        repo: &Repo,
        folder: &Path,
        names: &[String],
        stop: &AtomicBool,
    ) -> Result<HashMap<String, Commit>, Error> {
        /// How many commits one question goes back. Most folders have all their answers in the first.
        const STEPS: [usize; 3] = [200, 2_000, 20_000];
        let (below, mut found, mut skip) = (below(repo, folder), HashMap::new(), 0);
        for step in STEPS {
            let (most, skipped) = (format!("--max-count={step}"), format!("--skip={skip}"));
            let mut args = vec![
                "log",
                "-z",
                "--no-renames",
                "--name-only",
                "--no-show-signature",
                "--no-ext-diff",
                "--no-textconv",
                "--format=%x02%H%x02%an%x02%at%x02%s",
            ];
            args.extend([most.as_str(), skipped.as_str(), "--", "."]);
            let args: Vec<&OsStr> = args.into_iter().map(OsStr::new).collect();
            let said = match self.reading(repo, folder, &args, stop) {
                // There is no commit yet.
                Err(Error::Said(said)) if said.contains("does not have any commits yet") => return Ok(found),
                // What was found so far is better than nothing.
                Err(Error::Stopped) if skip > 0 => return Ok(found),
                said => said?,
            };
            let commits = commits_in(&said, &below, &mut found);
            if commits < step || names.iter().all(|name| found.contains_key(name)) {
                break;
            }
            skip += step;
        }
        found.retain(|name, _| names.contains(name));
        Ok(found)
    }
}

/// Where `folder` is in `repo`, as Git writes it: `""`, or `one/two/`.
fn below(repo: &Repo, folder: &Path) -> String {
    let parts = folder.strip_prefix(&repo.root).unwrap_or_else(|_| Path::new(""));
    parts.iter().fold(String::new(), |mut all, part| {
        all.push_str(&lossy(part.as_encoded_bytes()));
        all.push('/');
        all
    })
}

/// The file or folder right in the folder `below` that `path` is or is in.
fn child<'a>(path: &'a str, below: &str) -> Option<&'a str> {
    // Windows doesn't tell `A` from `a`, and the folder shown can be written either way.
    let start = path.get(..below.len())?;
    let rest = path.get(below.len()..)?;
    let same = start == below || start.to_lowercase() == below.to_lowercase();
    let name = rest.split('/').next()?;
    (same && !name.is_empty()).then_some(name)
}

fn branch_of(line: &str, of: &str, remote: bool) -> Option<Branch> {
    let mut parts = line.split('\0');
    let (head, name, upstream, track, leads) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    // `origin/HEAD` only says which one the server begins with.
    if !leads.is_empty() {
        return None;
    }
    let count = |word: &str| {
        let part = track.split(", ").find_map(|part| part.strip_prefix(word));
        part.and_then(|number| number.trim().parse().ok()).unwrap_or(0)
    };
    Some(Branch {
        name: name.strip_prefix(of)?.to_owned(),
        remote,
        current: head == "*",
        upstream: (!upstream.is_empty()).then(|| upstream.to_owned()),
        ahead: count("ahead"),
        behind: count("behind"),
    })
}

/// Reads `git status --porcelain=v2 -z`.
fn changes_in(said: &[u8], below: &str) -> HashMap<String, Change> {
    let said = lossy(said);
    let (mut entries, mut found) = (said.split('\0'), HashMap::<String, Change>::new());
    while let Some(entry) = entries.next() {
        let fields = |count: usize| entry.splitn(count, ' ').nth(count - 1);
        let state = entry.get(2..4).unwrap_or_default();
        let (path, change) = match entry.as_bytes().first() {
            Some(b'1') => (fields(9), of_state(state)),
            Some(b'2') => {
                // Where it was comes as an entry of its own.
                let from_path = entries.next().unwrap_or_default();
                if let Some(from) = child(from_path, below).filter(|_| state.contains('R')) {
                    // A file that isn't here any more has no row. A folder it was in is changed.
                    let gone = entry_is(from_path, from, below);
                    note(&mut found, from, if gone { Change::Deleted } else { Change::Modified });
                }
                (
                    fields(10),
                    if state.contains('R') {
                        Change::Renamed
                    } else {
                        Change::Added
                    },
                )
            }
            Some(b'u') => (fields(11), Change::Conflict),
            Some(b'?') => (entry.get(2..), Change::Untracked),
            Some(b'!') => (entry.get(2..), Change::Ignored),
            _ => continue,
        };
        let Some((path, name)) = path.and_then(|path| child(path, below).map(|name| (path, name))) else {
            continue;
        };
        let deeper = path.len() > below.len() + name.len() + 1;
        match change {
            // Something ignored in a folder says nothing of the folder.
            Change::Ignored if deeper => {}
            Change::Conflict => note(&mut found, name, change),
            // A folder in which Git knows nothing comes as a whole.
            _ => note(&mut found, name, if deeper { Change::Modified } else { change }),
        }
    }
    found
}

/// Whether `path` is the item called `name` right in the folder `below`, and not something in it.
fn entry_is(path: &str, name: &str, below: &str) -> bool {
    path.len() == below.len() + name.len()
}

fn note(found: &mut HashMap<String, Change>, name: &str, change: Change) {
    found
        .entry(name.to_owned())
        .and_modify(|had| {
            if *had != change {
                *had = if [*had, change].contains(&Change::Conflict) {
                    Change::Conflict
                } else {
                    Change::Modified
                };
            }
        })
        .or_insert(change);
}

/// The change of a file from its two letters: what is staged, and what isn't.
fn of_state(state: &str) -> Change {
    if state.starts_with('A') {
        Change::Added
    } else if state.contains('D') {
        Change::Deleted
    } else {
        Change::Modified
    }
}

/// Reads `git log -z --name-only` and notes the first commit of each file or folder. Returns how many commits there were.
fn commits_in(said: &[u8], below: &str, found: &mut HashMap<String, Commit>) -> usize {
    let (mut count, mut last) = (0, None);
    for part in said.split(|byte| *byte == 0) {
        let part = lossy(part);
        if let Some(commit) = part.trim_start_matches('\n').strip_prefix('\u{2}') {
            count += 1;
            last = commit_of(commit);
        } else if let (Some(commit), Some(name)) = (&last, child(part.trim_start_matches('\n'), below))
            && !found.contains_key(name)
        {
            found.insert(name.to_owned(), commit.clone());
        }
    }
    count
}

fn commit_of(text: &str) -> Option<Commit> {
    let mut parts = text.splitn(4, '\u{2}');
    let (id, author, at, subject) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let at = Duration::from_secs(at.parse().unwrap_or(0));
    Some(Commit {
        id: id.to_owned(),
        author: author.to_owned(),
        at: SystemTime::UNIX_EPOCH + at,
        subject: subject.to_owned(),
    })
}
