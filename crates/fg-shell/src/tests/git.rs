//! Git in the window: what the status line says of a folder's repository, what is asked before a branch is switched or
//! deleted, and what is said when something doesn't work. A fake stands in for `git`.

use super::commands::choose_in_palette;
use super::pairs::act;
use super::*;
use crate::git::{Act, Backend, Look};
use fg_git::{Branch, Changes, Clone as Cloning, Error, Head, Moved, Progress, Repo};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// A PC where `C:\repo` is a repository.
struct Fake {
    installed: bool,
    head: Mutex<Head>,
    current: Mutex<Branch>,
    branches: Vec<Branch>,
    uncommitted: Mutex<usize>,
    /// What it was asked to do.
    acts: Mutex<Vec<Act>>,
    clones: Mutex<Vec<Cloning>>,
    inits: Mutex<Vec<PathBuf>>,
    /// How the next of them fails.
    fails: Mutex<Option<Error>>,
}

fn branch(name: &str) -> Branch {
    Branch {
        name: name.into(),
        remote: name.contains('/'),
        current: name == "main",
        ..Branch::default()
    }
}

impl Fake {
    fn new() -> Self {
        let main = Branch {
            upstream: Some("origin/main".into()),
            ahead: 2,
            behind: 1,
            ..branch("main")
        };
        Self {
            installed: true,
            head: Mutex::new(Head::Branch("main".into())),
            current: Mutex::new(main.clone()),
            branches: vec![main, branch("feature"), branch("origin/main"), branch("theirs/x")],
            uncommitted: Mutex::new(0),
            acts: Mutex::default(),
            clones: Mutex::default(),
            inits: Mutex::default(),
            fails: Mutex::default(),
        }
    }

    /// # Errors
    ///
    /// Once, with what `fails` has.
    fn done<T>(&self, answer: T) -> Result<T, Error> {
        self.fails.lock().unwrap().take().map_or(Ok(answer), Err)
    }
}

impl Backend for Fake {
    fn installed(&self) -> bool {
        self.installed
    }

    fn version(&self) -> Option<String> {
        self.installed.then(|| "2.56.1".into())
    }

    fn editors(&self) -> Vec<(&'static str, &'static str)> {
        vec![("vscode", "VS Code"), ("zed", "Zed")]
    }

    fn look(&self, folder: &Path) -> Option<Look> {
        let root = Path::new("C:\\repo");
        folder.starts_with(root).then(|| Look {
            repo: Repo {
                root: root.into(),
                own: root.join(".git"),
                shared: root.join(".git"),
            },
            head: self.head.lock().unwrap().clone(),
            underway: None,
            written: Vec::new(),
        })
    }

    fn current(&self, _: &Repo) -> Result<Option<Branch>, Error> {
        Ok(Some(self.current.lock().unwrap().clone()))
    }

    fn branches(&self, _: &Repo) -> Result<Vec<Branch>, Error> {
        Ok(self.branches.clone())
    }

    fn uncommitted(&self, _: &Repo) -> Result<usize, Error> {
        Ok(*self.uncommitted.lock().unwrap())
    }

    fn act(&self, _: &Repo, act: &Act, _: &AtomicBool, _: &mut dyn FnMut(Progress)) -> Result<Moved, Error> {
        self.acts.lock().unwrap().push(act.clone());
        self.done(Moved::Whole)
    }

    fn init(&self, folder: &Path) -> Result<(), Error> {
        self.inits.lock().unwrap().push(folder.into());
        self.done(())
    }

    fn clone_repo(&self, clone: &Cloning, _: &AtomicBool, _: &mut dyn FnMut(Progress)) -> Result<(), Error> {
        self.clones.lock().unwrap().push(clone.clone());
        self.done(())
    }
}

struct Rig {
    visual: VisualTestContext,
    fake: Arc<Fake>,
}

impl Rig {
    fn new(cx: &mut TestAppContext, fake: Fake, at: &str) -> Self {
        let disk = FakeDisk::new();
        disk.folder(
            "C:\\repo",
            vec![folder("C:\\repo", "src"), file("C:\\repo", "a.txt", 1, 1)],
        );
        disk.folder("C:\\repo\\src", Vec::new());
        disk.folder("C:\\x", vec![file("C:\\x", "b.txt", 1, 1)]);
        let fake = Arc::new(fake);
        GIT.set(Some(fake.clone()));
        let visual = open(cx, &disk, at);
        let mut rig = Self { visual, fake };
        rig.settle();
        rig
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            // `git` is asked on other threads.
            let round = |visual: &mut VisualTestContext| visual.run_until_parked();
            testing::until(&mut self.visual, "git has answered", round, |_| {
                !crate::git::under_way::any()
            });
            self.visual.executor().advance_clock(Duration::from_millis(300));
            frame(&mut self.visual);
        }
    }

    fn acts(&self) -> Vec<Act> {
        std::mem::take(&mut *self.fake.acts.lock().unwrap())
    }

    fn says(&mut self, id: &'static str) -> Option<String> {
        testing::has_id(&mut self.visual, id).then(|| {
            let node = testing::by_id(&mut self.visual, id);
            node.label().unwrap_or_default().to_owned()
        })
    }

    fn command(&mut self, words: &str) {
        choose_in_palette(&mut self.visual, words);
        self.settle();
    }

    /// Opens the menu of `id` and chooses the row that says `words`.
    fn pick(&mut self, id: &'static str, words: &[&str]) {
        testing::click(&mut self.visual, id);
        self.settle();
        for words in words {
            // Typed, as a menu takes it.
            for letter in words.chars() {
                self.visual
                    .update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
            }
            frame(&mut self.visual);
            press(&mut self.visual, "enter");
            self.settle();
        }
    }
}

#[gpui_kit::test]
fn the_status_line_says_the_branch_and_how_far_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo\\src");
    assert_eq!(rig.says("fg-git-branch").as_deref(), Some("main"));
    assert_eq!(rig.says("fg-git-actions").as_deref(), Some("2 / 1"));
    // A commit on the console, and three seconds later.
    *rig.fake.head.lock().unwrap() = Head::Branch("other".into());
    *rig.fake.current.lock().unwrap() = branch("other");
    rig.visual.executor().advance_clock(Duration::from_secs(4));
    rig.settle();
    assert_eq!(rig.says("fg-git-branch").as_deref(), Some("other"));
    assert_eq!(
        rig.says("fg-git-actions").as_deref(),
        Some("Git"),
        "it isn't on a server"
    );
    act(&mut rig.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    rig.settle();
    assert_eq!(rig.says("fg-git-branch"), None);
}

#[gpui_kit::test]
fn commands_are_offered_where_they_fit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let offered = |rig: &mut Rig| {
        press(&mut rig.visual, "ctrl-shift-p");
        rig.visual
            .update(|window, cx| glint_views::components::palette::type_query("Git: ", window, cx));
        frame(&mut rig.visual);
        let found = [
            "Git: Pull",
            "Git: Create branch…",
            "Git: Initialize repository",
            "Git: Clone repository…",
        ]
        .map(|words| testing::has(&mut rig.visual, words));
        press(&mut rig.visual, "escape");
        found
    };
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    assert_eq!(offered(&mut rig), [true, true, false, false]);
    act(&mut rig.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    rig.settle();
    assert_eq!(offered(&mut rig), [false, false, true, true]);
}

#[gpui_kit::test]
fn each_command_does_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    for (words, act) in [
        ("Git: Fetch", Act::Fetch),
        ("Git: Pull", Act::Pull),
        ("Git: Push", Act::Push),
        ("Git: Sync", Act::Sync),
    ] {
        rig.command(words);
        assert_eq!(rig.acts(), [act], "{words}");
    }
    rig.pick("fg-git-actions", &["Pull"]);
    assert_eq!(rig.acts(), [Act::Pull]);
    assert_eq!(testing::notices(&mut rig.visual), 0, "what works needs no words");
}

#[gpui_kit::test]
fn a_failure_is_said_and_a_stop_is_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    *rig.fake.fails.lock().unwrap() = Some(Error::Stopped);
    rig.command("Git: Pull");
    assert_eq!(testing::notices(&mut rig.visual), 0);
    *rig.fake.fails.lock().unwrap() = Some(Error::SignIn("Authentication failed".into()));
    rig.command("Git: Pull");
    assert_eq!(testing::notices(&mut rig.visual), 1);
    // Where the changes are is said beside what went wrong.
    *rig.fake.fails.lock().unwrap() = Some(Error::InStash(Box::new(Error::Said("no".into()))));
    rig.pick("fg-git-branch", &["feature"]);
    assert_eq!(testing::notices(&mut rig.visual), 3);
}

#[gpui_kit::test]
fn the_editors_are_there_without_git(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\x");
    rig.visual.update(|_, cx| {
        choices::change(cx, |choices| (choices.git, choices.editor_everywhere) = (false, true));
    });
    rig.settle();
    assert_eq!(rig.says("fg-git-editor").as_deref(), Some("Open in VS Code"));
}

#[gpui_kit::test]
fn a_branch_is_switched_at_once_when_nothing_can_be_lost(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    rig.pick("fg-git-branch", &["feature"]);
    assert_eq!(rig.acts(), [Act::CheckOut(branch("feature"), Changes::Bring)]);
    rig.pick("fg-git-branch", &["Remote", "theirs/x"]);
    assert_eq!(rig.acts(), [Act::CheckOut(branch("theirs/x"), Changes::Bring)]);
}

#[gpui_kit::test]
fn what_becomes_of_changes_is_asked_and_losing_them_twice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    *rig.fake.uncommitted.lock().unwrap() = 3;
    let go = |rig: &mut Rig, buttons: &[&'static str]| {
        rig.pick("fg-git-branch", &["feature"]);
        assert_eq!(rig.acts(), [], "it asks first");
        for button in buttons {
            testing::click(&mut rig.visual, *button);
            rig.settle();
        }
        rig.acts()
    };
    let switched = |changes| [Act::CheckOut(branch("feature"), changes)];
    assert_eq!(go(&mut rig, &["git-bring"]), switched(Changes::Bring));
    assert_eq!(go(&mut rig, &["git-leave"]), switched(Changes::Leave));
    assert_eq!(go(&mut rig, &["git-cancel"]), []);
    assert_eq!(go(&mut rig, &["git-discard", "confirm-cancel"]), []);
    assert_eq!(go(&mut rig, &["git-discard", "confirm-ok"]), switched(Changes::Discard));
}

#[gpui_kit::test]
fn a_branch_is_deleted_only_when_that_is_meant(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    rig.pick("fg-git-branch", &["Delete branch", "feature"]);
    assert_eq!(rig.acts(), []);
    testing::click(&mut rig.visual, "confirm-ok");
    rig.settle();
    assert_eq!(rig.acts(), [Act::Delete("feature".into())]);
}

fn type_in(rig: &mut Rig, words: &str) {
    for letter in words.chars() {
        rig.visual
            .update(|window, cx| TestWindowExt::input(window, &letter.to_string(), cx));
    }
    rig.settle();
}

#[gpui_kit::test]
fn a_new_branch_has_a_name_git_takes_and_nobody_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    rig.command("Git: Create branch");
    for bad in ["Feature", "a..b"] {
        press(&mut rig.visual, "ctrl-a");
        type_in(&mut rig, bad);
        assert!(testing::has_id(&mut rig.visual, "fg-new-branch-says"), "{bad}");
        press(&mut rig.visual, "enter");
        rig.settle();
        assert_eq!(rig.acts(), []);
    }
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "my work");
    press(&mut rig.visual, "enter");
    rig.settle();
    let wanted = Act::NewBranch {
        name: "my-work".into(),
        from: "main".into(),
        check_out: true,
    };
    assert_eq!(rig.acts(), [wanted]);
}

#[gpui_kit::test]
fn a_clone_goes_into_a_folder_called_like_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\x");
    rig.command("Git: Clone repository");
    type_in(&mut rig, "ext::sh -c calc");
    assert!(testing::has_id(&mut rig.visual, "fg-clone-says"));
    press(&mut rig.visual, "enter");
    rig.settle();
    assert!(rig.fake.clones.lock().unwrap().is_empty());
    press(&mut rig.visual, "ctrl-a");
    type_in(&mut rig, "github.com/me/it/issues");
    press(&mut rig.visual, "enter");
    rig.settle();
    let wanted = Cloning {
        from: "https://github.com/me/it".into(),
        into: "C:\\x\\it".into(),
    };
    assert_eq!(*rig.fake.clones.lock().unwrap(), [wanted]);
    rig.command("Git: Initialize repository");
    assert_eq!(*rig.fake.inits.lock().unwrap(), [PathBuf::from("C:\\x")]);
}

#[gpui_kit::test]
fn without_git_nothing_of_it_is_offered_and_the_branch_still_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Fake {
        installed: false,
        ..Fake::new()
    };
    let mut rig = Rig::new(cx, fake, "C:\\repo");
    assert_eq!(rig.says("fg-git-branch").as_deref(), Some("main"));
    press(&mut rig.visual, "ctrl-shift-p");
    rig.visual
        .update(|window, cx| glint_views::components::palette::type_query("Git: ", window, cx));
    frame(&mut rig.visual);
    assert!(!testing::has(&mut rig.visual, "Git: Pull"));
}

#[gpui_kit::test]
fn the_switch_in_the_settings_takes_git_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo");
    for on in [false, true] {
        rig.visual
            .update(|_, cx| choices::change(cx, |choices| choices.git = on));
        rig.settle();
        assert_eq!(rig.says("fg-git-branch").is_some(), on);
        let repo = crate::git::columns::says_something_in(Path::new("C:\\repo"));
        assert_eq!(repo, on, "nor do the columns say anything");
    }
}

#[gpui_kit::test]
fn the_button_for_the_editor_is_where_it_is_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::new(cx, Fake::new(), "C:\\repo\\src");
    assert_eq!(rig.says("fg-git-editor").as_deref(), Some("Open in VS Code"));
    let change = |rig: &mut Rig, change: fn(&mut choices::Choices)| {
        rig.visual.update(|_, cx| choices::change(cx, change));
        rig.settle();
        rig.says("fg-git-editor")
    };
    assert_eq!(
        change(&mut rig, |c| c.editor = Some("zed".into())).as_deref(),
        Some("Open in Zed")
    );
    assert_eq!(change(&mut rig, |c| c.editor = Some(String::new())), None);
    act(&mut rig.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x"), NavOptions::default(), cx);
    });
    assert_eq!(change(&mut rig, |c| c.editor = None), None, "that is no repository");
    assert_eq!(
        change(&mut rig, |c| c.editor_everywhere = true).as_deref(),
        Some("Open in VS Code")
    );
}
