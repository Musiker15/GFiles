//! Git, as Files has it: the branch and its distance from the server's in the status line, fetching, pulling and
//! pushing, branches, and repositories made or cloned. What `git` itself does is in `fg-git`.

mod backend;
mod clone;
pub(crate) mod columns;
mod editors;
mod hub;
mod new_branch;
mod status;
mod switching;

#[cfg(not(test))]
use backend::Act;
#[cfg(test)]
pub(crate) use backend::{Act, Backend, Look};
pub(crate) use editors::ask_version;
pub(crate) use hub::{Hub, Shown, active, hub, there_is};
#[cfg(test)]
pub(crate) use hub::{init_with, under_way};
pub(crate) use status::GitLine;

use fg_git::{Branch, Changes, Error, Moved, Repo, Underway};
use fg_views::choices::choices;
use glint_explorer::explorer;
use glint_kit::kit::prelude::*;
use glint_kit::t;
use glint_views::dialogs::{self, Question};
use std::path::PathBuf;

/// What of Git the folder shown takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// Nothing: there is no Git, or it is busy.
    #[default]
    None,
    /// It can become a repository, or get one in it.
    Outside,
    /// It is in one.
    Inside,
}

/// What of Git the folder the active tab shows takes. `folder` is whether it is one that things can be made in.
pub(crate) fn place(folder: bool, cx: &App) -> Place {
    let Some(hub) = there_is(cx) else { return Place::None };
    if !folder || !choices(cx).git || hub.installed() == Some(false) || hub.running().is_some() {
        Place::None
    } else if active(cx).is_some() {
        Place::Inside
    } else {
        Place::Outside
    }
}

/// The commands that the palette and the keys have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Fetch,
    Pull,
    Push,
    Sync,
    NewBranch,
    Init,
    Clone,
    /// Opens the folder shown in the code editor.
    OpenInEditor,
    /// Opens the folder with the files of the repository there.
    OpenRepoInEditor,
}

/// Does `command` with the folder shown.
pub(crate) fn run(command: Command, window: &mut Window, cx: &mut App) {
    let shown = explorer::explorer(cx)
        .read(cx)
        .active_tab()
        .map(|tab| tab.location.to_path_buf());
    let repo = hub::active_repo(cx);
    let act = match (command, repo, shown) {
        (Command::Fetch, Some(repo), _) => (repo, Act::Fetch),
        (Command::Pull, Some(repo), _) => (repo, Act::Pull),
        (Command::Push, Some(repo), _) => (repo, Act::Push),
        (Command::Sync, Some(repo), _) => (repo, Act::Sync),
        (Command::NewBranch, Some(repo), _) => {
            let here = active(cx).map(Shown::name).unwrap_or_default();
            return new_branch::open(repo, here, window, cx);
        }
        (Command::OpenInEditor, _, Some(folder)) => return editors::open(folder, window, cx),
        (Command::OpenRepoInEditor, Some(repo), _) => return editors::open(repo.root, window, cx),
        (Command::Init, None, Some(folder)) => return init(folder, window, cx),
        (Command::Clone, None, Some(folder)) => return clone::open(folder, window, cx),
        _ => return,
    };
    do_it(act.0, act.1, window, cx);
}

/// What `act` is called.
fn name_of(act: &Act) -> SharedString {
    match act {
        Act::Fetch => t!("Fetch"),
        Act::Pull => t!("Pull"),
        Act::Push => t!("Push"),
        Act::Sync => t!("Sync"),
        Act::CheckOut(..) => t!("Switch branch"),
        Act::NewBranch { .. } => t!("Create branch"),
        Act::Delete(_) => t!("Delete branch"),
    }
}

/// Has `act` done with `repo`, and says what went wrong.
pub(crate) fn do_it(repo: Repo, act: Act, window: &mut Window, cx: &mut App) {
    let name = name_of(&act);
    let root = repo.root.clone();
    let doing = hub(cx).update(cx, |hub, cx| {
        hub.run(
            name.clone(),
            root,
            act.stops(),
            move |git, stop, told| git.act(&repo, &act, stop, told),
            cx,
        )
    });
    let Some(doing) = doing else {
        return busy(window, cx);
    };
    window
        .spawn(cx, async move |cx| {
            let done = doing.await;
            cx.update(|window, cx| match done {
                Ok(Moved::Whole) => {}
                Ok(moved) => {
                    let says = if moved == Moved::Conflict {
                        t!(
                            "The other branch changed the same lines as you. Both are in the files now: edit them and commit. Your changes are in Git's stash as well, until `git stash drop` removes them."
                        )
                    } else {
                        t!(
                            "Your changes don't fit on this branch. They aren't lost: they wait in Git's stash, and `git stash pop` brings them back."
                        )
                    };
                    window.push_notification(Notification::warning(says).title(name), cx);
                }
                Err(error) => tell(&name, &error, window, cx),
            })
            .ok();
        })
        .detach();
}

/// Says that something else is being done.
fn busy(window: &mut Window, cx: &mut App) {
    let running = there_is(cx).and_then(Hub::running).map(|running| running.name.clone());
    let says = t!("Git is still busy: {what}", what = running.unwrap_or_default());
    window.push_notification(Notification::info(says), cx);
}

/// Says why `name` didn't work, unless someone stopped it.
fn tell(name: &SharedString, error: &Error, window: &mut Window, cx: &mut App) {
    let says: SharedString = match error {
        Error::Stopped => return,
        Error::InStash(why) => {
            tell(name, why, window, cx);
            t!(
                "Your changes couldn't be put back after that. They aren't lost: they wait in Git's stash, and `git stash pop` brings them back."
            )
        }
        Error::TimedOut => t!("Git took too long to answer."),
        Error::Unsafe => t!(
            "The settings of this repository lead to another computer or can't be read, so GFiles doesn't have Git look at it."
        ),
        Error::Underway(what) => t!(
            "{what}: switching the branch would lose that. Finish or abort it first.",
            what = underway(*what)
        ),
        Error::SignIn(why) => t!(
            "The server doesn't let you in. Git signs in with what it is set up with, such as Git Credential Manager or an SSH key. {why}",
            why = why
        ),
        Error::Uncommitted(_) => t!(
            "Your changes that aren't committed would be overwritten. Commit them, put them into Git's stash, or discard them first."
        ),
        Error::Conflict(_) => t!(
            "Both sides changed the same lines. Git left both in the files: edit them, then commit, or take the merge back with `git merge --abort`."
        ),
        Error::NotOurs(_) => t!(
            "This folder belongs to another user, so Git doesn't touch it. If you trust it, `git config --global --add safe.directory` with its path allows it."
        ),
        Error::Start(why) if why.kind() == std::io::ErrorKind::NotFound => t!("Git isn't installed."),
        Error::Said(_) | Error::Start(_) => error.to_string().into(),
    };
    window.push_notification(Notification::error(says).title(t!("Git: {what}", what = name)), cx);
}

fn init(folder: PathBuf, window: &mut Window, cx: &mut App) {
    let name = t!("Initialize repository");
    let at = folder.clone();
    let doing = hub(cx).update(cx, |hub, cx| {
        hub.run(name.clone(), folder, false, move |git, _, _| git.init(&at), cx)
    });
    let Some(doing) = doing else {
        return busy(window, cx);
    };
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = doing.await {
                cx.update(|window, cx| tell(&name, &error, window, cx)).ok();
            }
        })
        .detach();
}

/// Checks `branch` out, and asks first what becomes of changes that aren't committed.
pub(crate) fn check_out(repo: Repo, from: SharedString, branch: Branch, window: &mut Window, cx: &mut App) {
    let backend = hub(cx).read(cx).backend();
    let at = repo.clone();
    let asking = hub::off_the_window(move || backend.uncommitted(&at), cx);
    window
        .spawn(cx, async move |cx| {
            let changes = asking.await.unwrap_or(Err(Error::Stopped));
            cx.update(|window, cx| match changes {
                Ok(0) => do_it(repo, Act::CheckOut(branch, Changes::Bring), window, cx),
                Ok(count) => switching::ask(count, repo, from, branch, window, cx),
                Err(error) => tell(&t!("Switch branch"), &error, window, cx),
            })
            .ok();
        })
        .detach();
}

/// Asks before the branch `name` is deleted (`GitDeleteBranchSubtitle`).
pub(crate) fn ask_to_delete(repo: Repo, name: String, window: &mut Window, cx: &mut App) {
    dialogs::confirm(
        window,
        cx,
        t!("Delete branch"),
        t!(
            "“{branch}” is deleted for good, with the commits that no other branch has.",
            branch = name
        ),
        t!("Delete"),
        Question::Danger,
        move |window, cx| do_it(repo.clone(), Act::Delete(name.clone()), window, cx),
    );
}

/// What Git is in the middle of, to be read by people.
fn underway(what: Underway) -> SharedString {
    match what {
        Underway::Merge => t!("Merging"),
        Underway::Rebase => t!("Rebasing"),
        Underway::CherryPick => t!("Picking a commit"),
        Underway::Revert => t!("Reverting"),
        Underway::Bisect => t!("Bisecting"),
    }
}
