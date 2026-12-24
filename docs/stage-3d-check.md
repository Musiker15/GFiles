# Stage 3d: Git

Stage 3d brought what Files has for Git. Reading and changing repositories is in the new crate `fg-git`, which runs the
`git` that is installed. The status bar, the dialogs and the columns are in `fg-shell/src/git/`. Glint's crates changed in
[patch 74](glint-patches.md).

| Where | What is new |
|---|---|
| Status bar | The branch, how far it is from the server's, what Git is doing and a way to stop it, a button for the code editor |
| Commands | Fetch, pull, push, sync, make a branch, initialize, clone, open in the code editor |
| Dialogs | Clone, new branch, and what becomes of changes when a branch is switched |
| Columns | Status, date, message, author and number of the last commit |
| Settings | A page "Dev tools" with Git and the code editor |
| Import from Files | The columns of Git, the code editor and where its button is |

## 1. Speed

The branch comes from Git's own files, without starting `git`. How far it is from the server's, the status and the
commits are read behind the window, once for a folder and again only when something happened. A list with 100,000 files
asks `git` once for all of them.

A start isn't measured again: nothing of this runs before a folder is shown.

## 2. Safety

A repository that came in an archive can name programs in its settings: filters, hooks, a program that watches files.
GFiles looks at repositories without being asked to, so it switches all of these off when it only reads. A test makes a
repository with ten such traps, looks at everything GFiles looks at and sees that none was run. It then runs `git status`
to see that the trap works. What you ask for yourself, such as a pull, runs as in a console.

Addresses to clone and names of branches are checked before they get to a command line. Addresses that name a program or
begin with a dash are refused.

## 3. Checked

Each rule has a test, and `fg-git` is tested against real repositories, with a folder as the server. For the rules that
decide what is run, lost or deleted, the rule was broken on purpose to see its test fail.

A review of the whole stage found nine faults the tests had missed, and tried most of them in repositories made for it.
All are fixed:

- A folder in a repository can be a repository of its own to Git, with traps of its own. So can the extensions of Git
  LFS, and a filter whose name isn't readable text.
- A repository could lead Windows to sign in on another computer, by a file that names its place or by a setting. Such a
  repository isn't looked at.
- Stopping a branch switch left the changes in the stash and the repository locked, without a word. A switch can't be
  stopped any more, and what waits in the stash is always said.
- Switching during a merge threw the merge away.
- Changes brought to a branch that changed the same lines came with the wrong advice.
- The columns could keep old values when something happened while they were read, asked again and again in a slow
  repository, and were empty in a folder that Git doesn't know.
- The button for the code editor was missing when Git was switched off.

On the screen we made a branch and switched to it, with changes and without, and looked at the status bar, its menu, the
columns and the page in the settings. The dialog for cloning took the name of the folder from the address and refused a
`file://` one. We cloned nothing there.

Not checked yet:

- A server that asks for a sign-in, with Git Credential Manager and with an SSH key that has a password.
- A very large repository. Reading its status ends after ten seconds, and the columns stay empty then.

## 4. Where it differs from Files on purpose

- Files signs in to GitHub itself and keeps a token. GFiles leaves that to Git, so it works with every server.
- Files clones from GitHub and GitLab only. GFiles takes any address by HTTPS, HTTP, SSH or the Git protocol.
- Fetching doesn't happen by itself.
- Switching with changes asks once more before it discards them, and says so when they don't fit on the other branch.
- What Git does is shown in the status bar, not in the list of running copies.
