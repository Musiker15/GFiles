# Stage 6d: small things

Small steps that took many before. The parts in Glint's crates are [patches 156 and 157](glint-patches.md).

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

## 5. Still to try

- [ ] Duplicate a big folder, one in OneDrive and one that needs an administrator.
- [ ] A list of folders pasted from Excel.
