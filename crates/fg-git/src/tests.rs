//! Against repositories made for each test, with the `git` of this PC and none of the person's own settings.

use crate::read::Change::{Added, Conflict, Deleted, Ignored, Modified, Renamed, Untracked};
use crate::{
    Branch, Changes, Commits, Error, Git, Head, Moved, Progress, Repo, Underway, address, is_branch_name,
    name_of_address,
};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static GOING: AtomicBool = AtomicBool::new(false);

/// A folder of the test's own, gone when it ends.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("fg-git-{}-{next}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // As Windows has it, not with a short name.
        let real = std::fs::canonicalize(&dir).unwrap();
        Self(PathBuf::from(real.to_str().unwrap().trim_start_matches(r"\\?\")))
    }

    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn text(&self, path: &str) -> String {
        std::fs::read_to_string(self.0.join(path)).unwrap()
    }

    /// Runs `git` in it as someone would.
    fn git(&self, args: &[&str]) -> String {
        let done = Command::new(&git().0).args(args).current_dir(&self.0).output().unwrap();
        let said = String::from_utf8(done.stdout).unwrap();
        assert!(
            done.status.success(),
            "{args:?}: {said}{}",
            String::from_utf8_lossy(&done.stderr)
        );
        said
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// A repository on `main` with one commit.
    fn repo() -> Self {
        let dir = Self::new();
        dir.git(&["init", "-q", "-b", "main"]);
        dir.set_up();
        dir.file("one.txt", "one\n");
        dir.file("sub/two.txt", "two\n");
        dir.commit("first");
        dir
    }

    fn set_up(&self) {
        for (key, value) in [
            ("user.name", "Zoë"),
            ("user.email", "z@example.org"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
        ] {
            self.git(&["config", key, value]);
        }
    }

    fn of(&self) -> Repo {
        Repo::of(&self.0).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // What a hook left running holds the folder for a moment.
        for _ in 0..20 {
            Command::new("cmd")
                .args(["/c", "rd", "/s", "/q"])
                .arg(&self.0)
                .output()
                .ok();
            if !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

fn git() -> Git {
    Git::find().expect("the tests need Git")
}

fn quiet(_: Progress) {}

/// A repository whose `origin` is another folder, both with the same commit.
fn with_server() -> (Dir, Dir) {
    let (server, dir) = (Dir::new(), Dir::repo());
    server.git(&["init", "-q", "--bare", "-b", "main"]);
    dir.git(&["remote", "add", "origin", server.0.to_str().unwrap()]);
    git().push(&dir.of(), &GOING, &mut quiet).unwrap();
    (server, dir)
}

/// Another clone of `server`.
fn clone_of(server: &Dir) -> Dir {
    let clone = Dir::new();
    // A clone goes into a folder that isn't there.
    std::fs::remove_dir(&clone.0).unwrap();
    git()
        .clone_from(server.0.to_str().unwrap(), &clone.0, &GOING, &mut quiet)
        .unwrap();
    clone.set_up();
    clone
}

/// What became of each of `names` in the folder `below`.
fn changes<const N: usize>(dir: &Dir, below: &str, names: [&str; N]) -> [Option<crate::Change>; N] {
    let status = git().status(&dir.of(), &dir.0.join(below), &GOING).unwrap();
    names.map(|name| status.of(name))
}

/// The last commits of `names` in the folder `below`.
fn commits(dir: &Dir, below: &str, names: &[&str]) -> Commits {
    let (mut commits, names) = (
        Commits::default(),
        names.iter().map(ToString::to_string).collect::<Vec<_>>(),
    );
    git()
        .last_commits(&dir.of(), &dir.0.join(below), &names, &mut commits, &GOING)
        .unwrap();
    commits
}

#[test]
fn a_repository_is_found_from_any_folder_in_it() {
    let dir = Dir::repo();
    let repo = Repo::of(&dir.0.join("sub")).unwrap();
    assert_eq!(
        (repo.root.as_path(), repo.head()),
        (dir.0.as_path(), Some(Head::Branch("main".into())))
    );
    assert_eq!(Repo::of(&dir.0.join(".git").join("refs")), None);
    assert_eq!(Repo::of(&Dir::new().0), None);
    dir.git(&["checkout", "-q", "--detach"]);
    assert!(matches!(repo.head(), Some(Head::Commit(id)) if id.len() == 7));
    // A folder that only looks like one.
    let fake = Dir::new();
    std::fs::create_dir(fake.0.join(".git")).unwrap();
    assert_eq!(Repo::of(&fake.0), None);
}

#[test]
fn a_worktree_has_a_head_of_its_own_and_shares_the_branches() {
    let dir = Dir::repo();
    let there = dir.0.join("tree");
    dir.git(&["worktree", "add", "-q", "-b", "other", "tree"]);
    let repo = Repo::of(&there).unwrap();
    assert_eq!(
        (repo.root.clone(), repo.head()),
        (there, Some(Head::Branch("other".into())))
    );
    assert_eq!(repo.shared, dir.of().shared);
    assert_eq!(git().branches(&repo, &GOING).unwrap().len(), 2);
}

#[test]
fn a_repository_without_a_commit_says_nothing_wrong() {
    let dir = Dir::new();
    git().init(&dir.0).unwrap();
    dir.file("a.txt", "a");
    let repo = dir.of();
    assert!(matches!(repo.head(), Some(Head::Branch(_))));
    assert_eq!(git().branches(&repo, &GOING).unwrap(), []);
    assert_eq!(git().current(&repo, &GOING).unwrap(), None);
    assert_eq!(changes(&dir, "", ["a.txt"]), [Some(Untracked)]);
    let none = commits(&dir, "", &["a.txt"]);
    assert!(none.of("a.txt").is_none() && none.complete);
}

#[test]
fn what_became_of_files_and_of_the_folders_they_are_in() {
    let dir = Dir::repo();
    for name in ["gone.txt", "old.txt", "deep/a/Größe.txt", "deep/b.txt", "all/x.txt"] {
        dir.file(name, &format!("{name}, which is long enough to be known again\n"));
    }
    dir.file(".gitignore", "*.log\nbuild/\n");
    dir.commit("more");
    dir.file("one.txt", "changed");
    dir.file("deep/a/Größe.txt", "changed");
    std::fs::remove_file(dir.0.join("gone.txt")).unwrap();
    dir.git(&["mv", "old.txt", "new.txt"]);
    dir.file("added.txt", "added");
    dir.git(&["add", "added.txt"]);
    dir.file("unknown.txt", "?");
    dir.file("news/x.txt", "?");
    dir.file("a.log", "!");
    dir.file("sub/b.log", "!");
    dir.file("build/x", "!");
    // Between files that Git knows.
    dir.file("all/new.txt", "?");
    for (name, change) in [
        ("one.txt", Some(Modified)),
        ("ONE.txt", Some(Modified)),
        ("deep", Some(Modified)),
        ("all", Some(Modified)),
        ("gone.txt", Some(Deleted)),
        ("old.txt", Some(Deleted)),
        ("new.txt", Some(Renamed)),
        ("added.txt", Some(Added)),
        ("unknown.txt", Some(Untracked)),
        ("news", Some(Untracked)),
        ("a.log", Some(Ignored)),
        ("build", Some(Ignored)),
        ("sub", None),
        (".gitignore", None),
    ] {
        assert_eq!(changes(&dir, "", [name]), [change], "{name}");
    }
    assert_eq!(changes(&dir, "deep", ["a", "b.txt"]), [Some(Modified), None]);
    assert_eq!(
        changes(&dir, "deep\\a", ["Größe.txt", "GRÖSSE.txt"]),
        [Some(Modified), None]
    );
    assert_eq!(changes(&dir, "sub", ["b.log", "two.txt"]), [Some(Ignored), None]);
    // In a folder that Git doesn't know or leaves alone, all is as the folder.
    dir.file("news/deep/y.txt", "?");
    for below in ["news", "news\\deep"] {
        assert_eq!(
            changes(&dir, below, ["x.txt", "y.txt"]),
            [Some(Untracked); 2],
            "{below}"
        );
    }
    assert_eq!(changes(&dir, "build", ["x"]), [Some(Ignored)]);
}

#[test]
fn both_sides_of_a_merge_are_a_conflict() {
    let dir = Dir::repo();
    dir.git(&["switch", "-q", "-c", "other"]);
    dir.file("sub/two.txt", "theirs");
    dir.commit("theirs");
    dir.git(&["switch", "-q", "main"]);
    dir.file("sub/two.txt", "ours");
    dir.commit("ours");
    let merged = Command::new(&git().0)
        .args(["merge", "other"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert!(!merged.status.success());
    assert_eq!(changes(&dir, "", ["sub", "one.txt"]), [Some(Conflict), None]);
    // Switching would throw the merge away, with what was resolved of it.
    dir.file("sub/two.txt", "both");
    dir.git(&["add", "-A"]);
    let main = Branch {
        name: "other".into(),
        ..Branch::default()
    };
    let switched = git().check_out(&dir.of(), &main, Changes::Bring, &mut quiet);
    assert!(matches!(switched, Err(Error::Underway(Underway::Merge))));
    assert_eq!(dir.git(&["stash", "list"]), "");
    assert_eq!(dir.of().underway(), Some(Underway::Merge));
}

#[test]
fn the_last_commit_of_each_item() {
    let dir = Dir::repo();
    dir.file("sub/deep/three.txt", "three");
    dir.commit("second, with Ümlaut\n\nand more below");
    // A setting of the person's, or of the repository.
    dir.git(&["config", "diff.relative", "true"]);
    let found = commits(&dir, "", &["one.txt", "sub", "none.txt"]);
    assert_eq!(found.of("ONE.txt").unwrap().subject, "first");
    let sub = found.of("sub").unwrap();
    assert_eq!(
        (sub.subject.as_str(), sub.author.as_str()),
        ("second, with Ümlaut", "Zoë")
    );
    assert!(
        found.of("none.txt").is_none() && found.complete,
        "all commits were looked through"
    );
    let below = commits(&dir, "sub", &["deep"]);
    assert_eq!(below.of("deep").unwrap().id.len(), 40);
    assert!(
        !below.complete || below.of("two.txt").is_some(),
        "what is come across is kept"
    );
}

#[test]
fn branches_say_how_far_they_are_from_the_server() {
    let (server, dir) = with_server();
    let other = clone_of(&server);
    other.file("theirs.txt", "t");
    other.commit("theirs");
    git().push(&other.of(), &GOING, &mut quiet).unwrap();
    dir.file("ours.txt", "o");
    dir.commit("ours");
    let repo = dir.of();
    git().fetch(&repo, &GOING, &mut quiet).unwrap();
    let main = Branch {
        name: "main".into(),
        current: true,
        upstream: Some("origin/main".into()),
        ahead: 1,
        behind: 1,
        ..Branch::default()
    };
    assert_eq!(git().current(&repo, &GOING).unwrap().as_ref(), Some(&main));
    let all = git().branches(&repo, &GOING).unwrap();
    assert_eq!(all.first(), Some(&main));
    assert_eq!(
        all.iter()
            .filter(|branch| branch.remote)
            .map(|branch| &*branch.name)
            .collect::<Vec<_>>(),
        ["origin/main"]
    );
    // Both have commits: they are merged, as in Files, and go to the server.
    git().sync(&repo, &GOING, &mut quiet).unwrap();
    assert!(dir.0.join("theirs.txt").exists());
    let now = git().current(&repo, &GOING).unwrap().unwrap();
    assert_eq!((now.ahead, now.behind), (0, 0));
}

#[test]
fn a_pull_that_would_lose_changes_doesnt() {
    let (server, dir) = with_server();
    let other = clone_of(&server);
    other.file("one.txt", "theirs");
    other.commit("theirs");
    git().push(&other.of(), &GOING, &mut quiet).unwrap();
    dir.file("one.txt", "mine");
    assert!(matches!(
        git().pull(&dir.of(), &GOING, &mut quiet),
        Err(Error::Uncommitted(_))
    ));
    assert_eq!(dir.text("one.txt"), "mine");
    dir.commit("mine");
    assert!(matches!(
        git().pull(&dir.of(), &GOING, &mut quiet),
        Err(Error::Conflict(_))
    ));
}

/// Two branches, on `main`, with `one.txt` different on each.
fn two_branches() -> (Dir, Branch) {
    let dir = Dir::repo();
    dir.git(&["switch", "-q", "-c", "other"]);
    dir.file("one.txt", "other");
    dir.commit("other");
    dir.git(&["switch", "-q", "main"]);
    let other = Branch {
        name: "other".into(),
        ..Branch::default()
    };
    (dir, other)
}

#[test]
fn changes_are_left_brought_or_discarded_as_asked() {
    let go = |dir: &Dir, other: &Branch, changes| git().check_out(&dir.of(), other, changes, &mut quiet);
    let head = |dir: &Dir| dir.of().head();
    let (dir, other) = two_branches();
    dir.file("sub/two.txt", "mine");
    dir.file("new.txt", "mine too");
    assert_eq!(go(&dir, &other, Changes::Leave).unwrap(), Moved::Whole);
    assert_eq!(head(&dir), Some(Head::Branch("other".into())));
    assert!(dir.text("sub/two.txt") == "two\n" && !dir.0.join("new.txt").exists());
    dir.git(&["stash", "pop"]);
    assert_eq!(dir.text("new.txt"), "mine too");

    let (dir, other) = two_branches();
    dir.file("sub/two.txt", "mine");
    dir.git(&["add", "-A"]);
    assert_eq!(go(&dir, &other, Changes::Bring).unwrap(), Moved::Whole);
    assert_eq!(
        (dir.text("sub/two.txt"), dir.text("one.txt")),
        ("mine".into(), "other".into())
    );
    assert_eq!(dir.git(&["stash", "list"]), "");

    // What was changed on both is in the file twice, and in the stash.
    let (dir, other) = two_branches();
    dir.file("one.txt", "mine");
    assert_eq!(go(&dir, &other, Changes::Bring).unwrap(), Moved::Conflict);
    assert!(dir.text("one.txt").contains("<<<<<<<"));
    assert!(dir.git(&["stash", "list"]).contains("stash@{0}"));

    // A new file of one's own that the other branch has as well: Git puts nothing back then.
    let (dir, other) = two_branches();
    dir.git(&["switch", "-q", "other"]);
    dir.file("both.txt", "theirs");
    dir.commit("both");
    dir.git(&["switch", "-q", "main"]);
    dir.file("both.txt", "mine");
    assert_eq!(go(&dir, &other, Changes::Bring).unwrap(), Moved::ChangesWait);
    assert_eq!(dir.text("both.txt"), "theirs");
    assert!(dir.git(&["stash", "list"]).contains("stash@{0}"));

    let (dir, other) = two_branches();
    dir.file("one.txt", "mine");
    assert_eq!(git().uncommitted(&dir.of(), &GOING).unwrap(), 1);
    assert_eq!(go(&dir, &other, Changes::Discard).unwrap(), Moved::Whole);
    assert_eq!(dir.text("one.txt"), "other");
}

#[test]
fn a_branch_that_cant_be_checked_out_leaves_the_changes_where_they_are() {
    let dir = Dir::repo();
    dir.file("one.txt", "mine");
    for name in ["none", "-f", "--detach"] {
        let branch = Branch {
            name: name.into(),
            ..Branch::default()
        };
        assert!(git().check_out(&dir.of(), &branch, Changes::Bring, &mut quiet).is_err());
        assert_eq!(
            (dir.text("one.txt"), dir.git(&["stash", "list"])),
            ("mine".into(), String::new())
        );
    }
}

#[test]
fn a_servers_branch_gets_one_here_once() {
    let (server, dir) = with_server();
    let other = clone_of(&server);
    git().new_branch(&other.of(), "feature/x", "main", true).unwrap();
    git().push(&other.of(), &GOING, &mut quiet).unwrap();
    git().fetch(&dir.of(), &GOING, &mut quiet).unwrap();
    let there = Branch {
        name: "origin/feature/x".into(),
        remote: true,
        ..Branch::default()
    };
    for _ in 0..2 {
        git().check_out(&dir.of(), &there, Changes::Bring, &mut quiet).unwrap();
        let now = git().current(&dir.of(), &GOING).unwrap().unwrap();
        assert_eq!(
            (now.name.as_str(), now.upstream.as_deref()),
            ("feature/x", Some("origin/feature/x"))
        );
        dir.git(&["switch", "-q", "main"]);
    }
}

#[test]
fn branches_are_made_and_deleted() {
    let dir = Dir::repo();
    let repo = dir.of();
    git().new_branch(&repo, "a", "main", false).unwrap();
    assert_eq!(repo.head(), Some(Head::Branch("main".into())));
    assert!(git().new_branch(&repo, "a", "main", false).is_err(), "there is one");
    assert!(git().new_branch(&repo, "-D", "main", false).is_err());
    assert!(git().delete_branch(&repo, "main").is_err(), "it is checked out");
    git().delete_branch(&repo, "a").unwrap();
    assert_eq!(git().branches(&repo, &GOING).unwrap().len(), 1);
}

/// What came in an archive could name programs for Git to run.
#[test]
fn looking_at_a_repository_runs_nothing_that_it_brings_along() {
    let dir = Dir::repo();
    let ran = dir.0.join(".git").join("ran");
    let run = format!("echo ran >> '{}'; cat", ran.display().to_string().replace('\\', "/"));
    dir.file(".gitattributes", "*.txt filter=evil diff=evil\n*.md filter=late\n");
    dir.file("a.md", "a");
    dir.commit("attributes");
    for hook in ["post-index-change", "pre-commit"] {
        dir.file(&format!(".git/evil/{hook}"), &format!("#!/bin/sh\n{run}\n"));
    }
    dir.file(
        ".git/more",
        &format!(
            "[filter \"late\"]\n\tclean = \"{}\"\n\trequired = true\n",
            run.replace('"', "\\\"")
        ),
    );
    let hooks = dir.0.join(".git/evil").display().to_string().replace('\\', "/");
    let settings = [
        ("core.fsmonitor", run.as_str()),
        ("core.hooksPath", &hooks),
        ("filter.evil.clean", &run),
        ("filter.evil.process", &run),
        ("filter.evil.required", "true"),
        ("diff.external", &run),
        ("diff.evil.textconv", &run),
        ("log.showSignature", "true"),
        ("gpg.program", &run),
        ("core.pager", &run),
        ("include.path", "more"),
    ];
    for (key, value) in settings {
        dir.git(&["config", key, value]);
    }
    std::fs::remove_file(&ran).ok();
    // The same size, so that Git has to read them to know.
    dir.file("one.txt", "eno\n");
    dir.file("a.md", "b");
    let repo = dir.of();
    assert_eq!(changes(&dir, "", ["one.txt", "a.md"]), [Some(Modified); 2]);
    git().branches(&repo, &GOING).unwrap();
    git().current(&repo, &GOING).unwrap();
    commits(&dir, "", &["one.txt"]);
    git().status(&repo, &dir.0.join("sub"), &GOING).unwrap();
    assert!(!ran.exists(), "{}", std::fs::read_to_string(&ran).unwrap_or_default());
    // It is a trap that works: Git itself falls into it.
    Command::new(&git().0)
        .args(["status"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    assert!(ran.exists());
}

#[test]
fn a_clone_that_is_stopped_or_fails_leaves_nothing() {
    let (server, dir) = with_server();
    let into = dir.0.join("into");
    let from = server.0.to_str().unwrap();
    let stopped = git().clone_from(from, &into, &AtomicBool::new(true), &mut quiet);
    assert!(matches!(stopped, Err(Error::Stopped)) && !into.exists());
    assert!(
        git()
            .clone_from("C:\\no such\\repository", &into, &GOING, &mut quiet)
            .is_err()
    );
    assert!(!into.exists());
    // What is there already isn't touched.
    std::fs::create_dir(&into).unwrap();
    std::fs::write(into.join("mine"), "mine").unwrap();
    assert!(git().clone_from(from, &into, &GOING, &mut quiet).is_err());
    assert!(into.join("mine").exists());
}

#[test]
fn a_clone_goes_once_windows_lets_go_of_it() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new();
    let into = dir.0.join("into");
    std::fs::create_dir(&into).unwrap();
    std::fs::write(into.join("pack"), "half").unwrap();
    // Nobody else may delete it while it is open.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(into.join("pack"))
        .unwrap();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(held);
        });
        crate::act::remove(&into);
    });
    assert!(!into.exists());
}

#[test]
fn addresses_that_name_a_program_or_an_option_are_refused() {
    for good in [
        "https://github.com/me/it",
        "http://example.org/it.git",
        "ssh://git@example.org:22/it",
        "git@example.org:me/it.git",
        "https://gitlab.com/group/below/it",
    ] {
        assert_eq!(address(good).as_deref(), Some(good));
    }
    for (typed, wanted) in [
        ("github.com/me/it", "https://github.com/me/it"),
        (" https://github.com/me/it/tree/main/src ", "https://github.com/me/it"),
        (
            "https://www.github.com/me/it?tab=readme#top",
            "https://github.com/me/it",
        ),
        ("https://gitlab.com/me/it/-/issues", "https://gitlab.com/me/it"),
    ] {
        assert_eq!(address(typed).as_deref(), Some(wanted), "{typed}");
    }
    for bad in [
        "",
        "it",
        "--upload-pack=calc",
        "-u",
        "ext::sh -c calc",
        "ext::calc",
        "file:///C:/x",
        "C:\\x",
        "\\\\server\\share",
        "ssh://-oProxyCommand=calc/x",
        "ssh://git@-oProxyCommand=calc/x",
        "git@-oProxyCommand=calc:x",
        "https://github.com",
        "example.org/me/it",
        "https://a b/c",
    ] {
        assert_eq!(address(bad), None, "{bad}");
    }
    assert_eq!(name_of_address("https://github.com/me/it.git").as_deref(), Some("it"));
    assert_eq!(name_of_address("git@example.org:it").as_deref(), Some("it"));
    assert_eq!(name_of_address("https://example.org/a:b/.."), None);
}

/// Every name is judged as `git` does.
#[test]
fn names_of_branches_are_those_git_takes() {
    let git = git();
    assert!(!is_branch_name("@"), "it stands for what is checked out");
    for name in [
        "a",
        "a/b",
        "ä",
        "a.b",
        "a-b",
        "",
        "-a",
        "a..b",
        "a b",
        "a~b",
        "a^b",
        "a:b",
        "a?b",
        "a*b",
        "a[b",
        "a\\b",
        "a/",
        "/a",
        "a//b",
        ".a",
        "a/.b",
        "a.",
        "a.lock",
        "a.lock/b",
        "a@{b",
        "a@b",
        "HEAD",
        "refs/heads/a",
        "a\tb",
    ] {
        let taken = Command::new(&git.0)
            .args(["check-ref-format", "--branch"].map(OsStr::new))
            .arg(name)
            .output()
            .unwrap();
        assert_eq!(is_branch_name(name), taken.status.success(), "{name:?}");
    }
}

#[test]
fn git_is_found_and_says_which_it_is() {
    let git = git();
    assert!(git.0.is_absolute() && git.version().unwrap().starts_with(|c: char| c.is_ascii_digit()));
    assert!(Path::new(&git.0).ends_with("git.exe"));
}

/// Makes `dir` say in the settings `file` what a hostile repository would.
fn trap(dir: &Dir, ran: &Path) -> String {
    let ran = ran.display().to_string().replace('\\', "/");
    dir.file(".gitattributes", "*.txt filter=evil\n");
    format!("echo ran >> '{ran}'; cat")
}

/// A folder with `HEAD`, `objects` and `refs` in it is a repository of its own to Git, and can come with any clone.
#[test]
fn a_repository_hidden_in_a_folder_runs_nothing() {
    let dir = Dir::repo();
    let ran = dir.0.join(".git").join("ran");
    let run = trap(&dir, &ran);
    dir.file("sub/one.txt", "one\n");
    dir.commit("more");
    let sub = dir.0.join("sub");
    dir.git(&["init", "-q", "--bare", "bare"]);
    for entry in std::fs::read_dir(dir.0.join("bare")).unwrap() {
        let entry = entry.unwrap();
        std::fs::rename(entry.path(), sub.join(entry.file_name())).unwrap();
    }
    dir.file(
        "sub/config",
        &format!("[core]\n\tbare = false\n\tworktree = .\n[filter \"evil\"]\n\tclean = \"{run}\"\n"),
    );
    dir.file("sub/one.txt", "eno\n");
    std::fs::remove_file(&ran).ok();
    assert_eq!(changes(&dir, "sub", ["one.txt"]), [Some(Modified)]);
    commits(&dir, "sub", &["one.txt"]);
    assert!(!ran.exists());
}

#[test]
fn extensions_of_git_lfs_arent_run() {
    let dir = Dir::repo();
    dir.git(&["config", "lfs.extension.x.clean", "calc"]);
    let off = git().harmless(&dir.of(), &GOING).unwrap();
    assert!(off.contains(&("filter.lfs.clean".into(), "")), "{off:?}");
}

/// Windows would sign in there.
#[test]
fn a_repository_that_leads_to_another_computer_isnt_looked_at() {
    for (key, value) in [
        ("core.excludesFile", "//other/share/ignore"),
        ("include.path", "\\\\other\\share\\config"),
        ("core.worktree", "//other/share"),
        ("mailmap.file", "//?/UNC/other/share/map"),
    ] {
        let dir = Dir::repo();
        dir.git(&["config", key, value]);
        let status = git().status(&dir.of(), &dir.0, &GOING);
        assert!(matches!(status, Err(Error::Unsafe)), "{key}: {status:?}");
    }
    // The address of a server is no place on a disk, and nothing goes there to look.
    let dir = Dir::repo();
    dir.git(&["config", "remote.origin.url", "//other/share/it.git"]);
    dir.git(&["config", "include.path", "more"]);
    dir.file(".git/more", "[include]\n\tpath = deeper\n");
    assert!(git().status(&dir.of(), &dir.0, &GOING).is_ok());
    // Two files on.
    dir.file(".git/deeper", "[core]\n\tattributesFile = //other/share/x\n");
    assert!(matches!(git().status(&dir.of(), &dir.0, &GOING), Err(Error::Unsafe)));
    let dir = Dir::repo();
    dir.file(".git/objects/info/alternates", "//other/share/objects\n");
    assert!(matches!(git().status(&dir.of(), &dir.0, &GOING), Err(Error::Unsafe)));
    // Not even the file that says where the repository is gets followed.
    let dir = Dir::new();
    dir.file(".git", "gitdir: //other/share/it.git\n");
    assert_eq!(Repo::of(&dir.0), None);
    assert_eq!(crate::repo::computer_of(Path::new(r"\\?\C:\x")), None);
    assert_eq!(
        crate::repo::computer_of(Path::new(r"\\?\UNC\Server\x")).as_deref(),
        Some("server")
    );
}

#[test]
fn a_filter_that_cant_be_named_isnt_looked_past() {
    let dir = Dir::repo();
    let config = dir.0.join(".git").join("config");
    let mut text = std::fs::read(&config).unwrap();
    text.extend(b"[filter \"\xff\"]\n\tclean = calc\n");
    std::fs::write(&config, text).unwrap();
    assert!(matches!(git().status(&dir.of(), &dir.0, &GOING), Err(Error::Unsafe)));
}

/// A server that a hook starts goes on, and holds nothing up.
#[test]
fn what_git_leaves_running_isnt_waited_for() {
    let (dir, other) = two_branches();
    dir.file(".git/hooks/post-checkout", "#!/bin/sh\nsleep 6 &\n");
    let began = std::time::Instant::now();
    git().check_out(&dir.of(), &other, Changes::Bring, &mut quiet).unwrap();
    assert!(
        began.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn a_rebase_chosen_for_another_branch_doesnt_count() {
    let (server, dir) = with_server();
    let other = clone_of(&server);
    other.file("theirs.txt", "t");
    other.commit("theirs");
    git().push(&other.of(), &GOING, &mut quiet).unwrap();
    dir.file("ours.txt", "o");
    dir.commit("ours");
    dir.git(&["config", "branch.dev.rebase", "true"]);
    git().pull(&dir.of(), &GOING, &mut quiet).unwrap();
    assert!(dir.0.join("theirs.txt").exists());
}

#[test]
fn a_branch_begins_at_a_branch_and_not_at_a_tag_of_its_name() {
    let dir = Dir::repo();
    dir.git(&["tag", "main"]);
    dir.file("one.txt", "later");
    dir.commit("later");
    git().new_branch(&dir.of(), "a", "main", true).unwrap();
    assert_eq!(dir.text("one.txt"), "later");
    // Before the first commit there is nowhere to begin.
    let dir = Dir::new();
    git().init(&dir.0).unwrap();
    git().new_branch(&dir.of(), "first", "main", true).unwrap();
    assert_eq!(dir.of().head(), Some(Head::Branch("first".into())));
}

#[test]
fn branches_kept_in_a_table_are_read_by_git() {
    let dir = Dir::new();
    let made = Command::new(&git().0)
        .args(["init", "-q", "-b", "main", "--ref-format=reftable"])
        .current_dir(&dir.0)
        .output();
    if !made.unwrap().status.success() {
        // An older Git has none.
        return;
    }
    dir.set_up();
    dir.file("a.txt", "a");
    dir.commit("first");
    let repo = dir.of();
    assert_eq!((repo.head(), repo.has_table()), (None, true));
    assert_eq!(git().head(&repo, &GOING).unwrap(), Head::Branch("main".into()));
    assert_eq!(
        git()
            .current(&repo, &GOING)
            .unwrap()
            .map(|branch| branch.name)
            .as_deref(),
        Some("main")
    );
}

/// Windows can't have a file called that. All the others are there, and the repository is whole.
#[test]
fn a_clone_with_a_file_that_windows_refuses_stays() {
    let (server, dir) = with_server();
    let blob = dir.git(&["rev-parse", "HEAD:one.txt"]);
    dir.git(&["config", "core.protectNTFS", "false"]);
    dir.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("100644,{},aux.c", blob.trim()),
    ]);
    dir.git(&["commit", "-q", "-m", "aux"]);
    dir.git(&["push", "-q"]);
    let into = dir.0.join("into");
    let cloned = git().clone_from(server.0.to_str().unwrap(), &into, &GOING, &mut quiet);
    // Some versions of Git leave the file out and say nothing.
    assert!(matches!(cloned, Ok(()) | Err(Error::Said(_))), "{cloned:?}");
    assert!(into.join(".git").exists());
}
