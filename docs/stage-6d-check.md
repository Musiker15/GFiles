# Stage 6d: small things

Small steps that took many before. The parts in Glint's crates are [patches 156 to 160](glint-patches.md).

## 1. Duplicate

`Ctrl+Alt+D` or **Duplicate** in the menu puts a copy of the selection beside it and selects the copies. Windows makes and
names them ("notes - Copy.txt"). In a search the copies are no results, so the selection stays as it is and GFiles says what
was copied. In a tree each copy is beside its own original. One **Undo** takes back the copies in one
folder. In archives, the Recycle Bin and folders without access GFiles says why it can't.

## 2. Folders from a list

**New folders from a list…** takes one folder for each line. A `\` or `/` makes a folder in a folder.

| A line with | What happens |
|---|---|
| A folder that is there | It stays as it is, and GFiles says so afterwards |
| The same name twice, in small letters or capitals | One folder |
| A name that Windows doesn't take | The dialog says in which line and why. Nothing can be made until it is right |
| `..`, `C:\` or `\\server` | The same. Only folders below the one shown can be made |

They go into the folder that was shown when the dialog opened, also when another tab has come to the front since. If one
folder can't be made, those made before it are removed again. **Undo** removes the new folders that are still empty, and says
so when some stay.

## 3. Groups

- The arrow before a group's title closes it. A click on the title of a closed group opens it.
- What is in a closed group isn't selected and leaves the selection when the group is closed. The title and the status bar
  still count it.
- Each tab remembers for each folder which groups are closed, until the tab is closed. Grouped another way, all are open.
- A group opens by itself when something in it is to be seen: a folder just made, a file just pasted.
- The parts of a search inside files ("Names", "Inside files") can't be closed.

## 4. Tabs

- `Ctrl+Shift+A` lists the tabs of the window, the ones used last first and the one shown last. Typing narrows them by name
  and by path.
- Tabs of the same name show the nearest folder that the others aren't in: `src · website`. The same folder opened twice
  shows nothing more, and neither does a tab with two panes. Where the folders themselves have one name, more of the path
  is shown.

## 5. The right mouse button

Files that are dragged with the right button and let go on a folder open a menu: **Copy here**, **Move here**, **Create
shortcut here**, **Cancel**. What the left button would do is in bold. It works for files from GFiles and from other
programs, in all views, in the sidebar and on tabs.

- Only what the other program allows is offered. Files that come out of an archive can only be copied.
- The Recycle Bin and folders in archives don't ask. They have only one way to take a file.
- The other program hears of a copy or of nothing, never of a move, as it would delete its files then. A program that
  removes its temporary files as soon as the button is up may have none left when the menu is answered.
- Files let go in the folder they are in ask nothing, unlike in File Explorer. `Ctrl+Alt+D` duplicates them.
- The right-click menu now opens when the button is let go.

## 6. Programs from the address bar

`cmd`, `wt` or `code .` in the address bar starts the program in the folder that is open.

- What the folder has comes first: with a folder called `code` in it, `code` goes there.
- Programs are looked for in `PATH` and in Windows' list of apps, never in the open folder. A `git.exe` in a downloaded folder
  doesn't start this way. Nor does a `node.exe` in that folder when a script from `PATH` calls `node`.
- Nothing starts as administrator, unless the program itself asks Windows for it.
- In archives and on servers nothing starts. The Command Prompt can't work in a network folder without a drive letter, and
  GFiles says so.
- Links in documents and the palette go to places only. They can't start a program.

## 7. Network drives

**Map network drive…** is in the menu of **Network** in the sidebar and in `Ctrl+K`. **Disconnect** is in the drive's menu.

- Windows asks for the name and the password in a window of its own. GFiles never has them.
- The letter offered first is the last free one. Letters that Windows keeps for a drive that isn't connected now aren't
  offered.
- A drive with open files stays connected, and GFiles says so. It is never forced.
- The drive of a connection that GFiles made itself is disconnected in the sidebar, as before.

## 8. Still to try

- [ ] Drag with the right button from GFiles to File Explorer and back, between two panes, and out of 7-Zip.
- [ ] Map a share of a NAS with another account, restart Windows, and disconnect it with a file open.
- [ ] `code .` and `wt` with the versions from the Microsoft Store.

- [ ] Duplicate a big folder, one in OneDrive and one that needs an administrator.
- [ ] A list of folders pasted from Excel.
