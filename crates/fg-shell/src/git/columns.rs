//! The columns of Files for a repository: what became of each item since the last commit, and that commit. They are
//! properties like those of Windows (`glint_core::props::also`), under the names Files gives them.
//!
//! A list asks for a hundred items at a time. `git` is asked once for a folder, and that answer is kept until something
//! happens in the repository.

use super::hub::there_is;
use fg_git::{Change, Commits, Git, Repo, Status};
use glint_core::props::{self, Known, Own, Said};
use glint_kit::kit::prelude::{App, SharedString};
use glint_kit::t;
use glint_model::props::{PropId, PropOrder, PropValue};
use glint_views::components::row_facts;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError, RwLock};
use std::time::SystemTime;

const PREFIX: &str = "Files.Git.";
const STATUS: &str = "Files.Git.Status";
const DATE: &str = "Files.Git.LastCommitDate";
const MESSAGE: &str = "Files.Git.LastCommitMessage";
const AUTHOR: &str = "Files.Git.CommitAuthor";
const ID: &str = "Files.Git.LastCommitSha";

/// The folders on screen that are in a repository.
static HERE: LazyLock<RwLock<HashSet<PathBuf>>> = LazyLock::new(RwLock::default);
/// Counts up when something happened in a repository: what was read before no longer counts.
static HAPPENED: AtomicU64 = AtomicU64::new(0);
/// What was read last.
static READ: Mutex<Option<Arc<Folder>>> = Mutex::new(None);

/// What `git` says of the items of a folder.
struct Folder {
    path: PathBuf,
    /// [`HAPPENED`] when it was read.
    at: u64,
    /// None where it couldn't be told, or not in time: asking again for each hundred items wouldn't be any quicker.
    said: Option<(Repo, Status)>,
    commits: Mutex<Commits>,
}

/// Adds the columns, once for the whole run.
pub(crate) fn init() {
    props::also(Own {
        prefix: PREFIX,
        known,
        here: says_something_in,
        everywhere: false,
        read,
    });
}

/// Whether the columns say something in `folder`: it is on screen and in a repository.
pub(crate) fn says_something_in(folder: &Path) -> bool {
    HERE.read().unwrap_or_else(PoisonError::into_inner).contains(folder)
}

/// Files' names and widths (`DetailsLayoutColumnDefinitions.cs:44-52`).
fn known() -> Vec<Known> {
    let column = |name: &str, label: SharedString, width: f32, time: bool| Known {
        name: name.into(),
        label: label.to_string(),
        width,
        time,
    };
    vec![
        column(STATUS, t!("Git status"), 90., false),
        column(DATE, t!("Date committed"), 140., true),
        column(MESSAGE, t!("Commit message"), 180., false),
        column(AUTHOR, t!("Author of the commit"), 140., false),
        column(ID, t!("Commit"), 80., false),
    ]
}

/// The folders on screen that are in a repository are `folders` now.
pub(super) fn shows(folders: HashSet<PathBuf>) {
    let mut here = HERE.write().unwrap_or_else(PoisonError::into_inner);
    if *here != folders {
        *here = folders;
    }
}

/// Something happened in a repository, or files in it were changed: what the columns say is read again.
pub(crate) fn refresh(cx: &mut App) {
    HAPPENED.fetch_add(1, Ordering::Relaxed);
    if there_is(cx).is_some_and(super::Hub::shows_any) {
        row_facts::shared(cx).update(cx, row_facts::RowFacts::refresh_own_props);
    }
}

/// What each of `paths` says for `wanted`.
fn read(paths: &[PathBuf], wanted: &[PropId], stop: &AtomicBool) -> Vec<Said> {
    let commits = wanted.iter().any(|id| id.name() != STATUS);
    let mut folder: Option<Arc<Folder>> = None;
    let mut said = Vec::with_capacity(paths.len());
    for path in paths {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let parent = path.parent().unwrap_or(path);
        if folder.as_ref().is_none_or(|folder| folder.path != parent) {
            folder = of(parent, stop);
            if let Some(folder) = folder.as_ref().filter(|_| commits) {
                folder.read_commits(paths, stop);
            }
        }
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let value = |id: &PropId| folder.as_ref()?.says(id.name(), name);
        said.push(wanted.iter().map(value).collect());
    }
    said
}

/// What is known of the folder at `path`, read now unless that is done.
fn of(path: &Path, stop: &AtomicBool) -> Option<Arc<Folder>> {
    let at = HAPPENED.load(Ordering::Relaxed);
    let mut last = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(folder) = last.as_ref().filter(|folder| folder.path == path && folder.at == at) {
        return Some(folder.clone());
    }
    let said = Repo::of(path).and_then(|repo| {
        let status = Git::find()?.status(&repo, path, stop).ok()?;
        Some((repo, status))
    });
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let folder = Arc::new(Folder {
        path: path.to_path_buf(),
        at,
        said,
        commits: Mutex::default(),
    });
    *last = Some(folder.clone());
    Some(folder)
}

impl Folder {
    /// Reads the last commits of those of `paths` that aren't known.
    fn read_commits(&self, paths: &[PathBuf], stop: &AtomicBool) {
        let Some((repo, status)) = &self.said else { return };
        let mut commits = self.commits.lock().unwrap_or_else(PoisonError::into_inner);
        if commits.complete {
            return;
        }
        let names = paths.iter().filter(|path| path.parent() == Some(&self.path));
        let names = names.filter_map(|path| path.file_name()?.to_str());
        // What Git doesn't know has none, and looking for it would go through all commits there are.
        let names = names.filter(|name| status.has_a_commit(name) && *name != ".git");
        let names: Vec<String> = names.map(String::from).collect();
        let Some(git) = Git::find() else { return };
        let read = git.last_commits(repo, &self.path, &names, &mut commits, stop);
        if read.is_err() && !stop.load(Ordering::Relaxed) {
            // It took too long: what was found is what there is.
            commits.complete = true;
        }
    }

    fn says(&self, column: &str, name: &str) -> Option<PropValue> {
        let text = |text: String| PropValue {
            text: text.into(),
            order: PropOrder::Text,
        };
        if column == STATUS {
            let (_, status) = self.said.as_ref()?;
            return status.of(name).and_then(words).map(text);
        }
        let commits = self.commits.lock().unwrap_or_else(PoisonError::into_inner);
        let commit = commits.of(name)?;
        Some(match column {
            DATE => {
                let since = commit.at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
                PropValue {
                    text: "".into(),
                    order: PropOrder::Time(i64::try_from(since.as_millis()).unwrap_or(i64::MAX)),
                }
            }
            MESSAGE => text(commit.subject.clone()),
            AUTHOR => text(commit.author.clone()),
            ID => text(commit.id.chars().take(7).collect()),
            _ => return None,
        })
    }
}

/// What became of a file, to be read by people. Files says nothing of what Git was told to leave alone.
fn words(change: Change) -> Option<String> {
    let words = match change {
        Change::Conflict => t!("Conflict"),
        Change::Modified => t!("Modified"),
        Change::Added => t!("Added"),
        Change::Renamed => t!("Renamed"),
        Change::Deleted => t!("Deleted"),
        Change::Untracked => t!("Untracked"),
        Change::Ignored => return None,
    };
    Some(words.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::Duration;

    /// Against a repository of its own, with the `git` of this PC.
    #[test]
    fn each_column_says_its_part_and_reads_again_once_something_happened() {
        let _guard = glint_views::testing::lock();
        let root = std::env::temp_dir().join(format!("fg-git-columns-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let git = |args: &[&str]| {
            let settings = [
                "-c",
                "user.name=Zoë",
                "-c",
                "user.email=z@example.org",
                "-c",
                "commit.gpgsign=false",
            ];
            let done = Command::new("git")
                .args(settings)
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}");
        };
        for name in ["a.txt", "b.txt", "sub/c.txt"] {
            std::fs::write(root.join(name), "one").unwrap();
        }
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "first\n\nmore"]);
        std::fs::write(root.join("a.txt"), "another").unwrap();
        std::fs::write(root.join("sub").join("new.txt"), "new").unwrap();
        std::fs::write(root.join("new.txt"), "new").unwrap();
        let props = [STATUS, MESSAGE, AUTHOR, DATE, ID].map(|name| PropId::new(name).unwrap());
        let paths = ["a.txt", "b.txt", "sub", "new.txt"].map(|name| root.join(name));
        let said = || -> Vec<Vec<Option<String>>> {
            let all = read(&paths, &props, &AtomicBool::new(false));
            let texts = |said: &Said| {
                said.iter()
                    .take(3)
                    .map(|value| value.as_ref().map(|value| value.text.to_string()))
                    .collect()
            };
            all.iter().map(texts).collect()
        };
        let row = |status: Option<&str>| vec![status.map(String::from), Some("first".into()), Some("Zoë".into())];
        assert_eq!(
            said(),
            [
                row(Some("Modified")),
                row(None),
                row(Some("Modified")),
                vec![Some("Untracked".into()), None, None]
            ]
        );
        let whole = read(&paths[..1], &props, &AtomicBool::new(false));
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap();
        let recent = i64::try_from(now.saturating_sub(Duration::from_hours(1)).as_millis()).unwrap();
        assert!(matches!(&whole[0][3], Some(value) if matches!(value.order, PropOrder::Time(at) if at > recent)));
        assert_eq!(whole[0][4].as_ref().map(|value| value.text.len()), Some(7));
        // A second look at the same rows asks nobody.
        git(&["commit", "-q", "-a", "-m", "second"]);
        assert_eq!(said()[0], row(Some("Modified")));
        HAPPENED.fetch_add(1, Ordering::Relaxed);
        assert_eq!(said()[0], [None, Some("second".into()), Some("Zoë".into())]);
        Command::new("cmd")
            .args(["/c", "rd", "/s", "/q"])
            .arg(&root)
            .output()
            .ok();
    }
}
