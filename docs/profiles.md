# Profiles

A profile is a GFiles of its own: its own settings and look, tabs, pinned folders, tags, saved searches, connections and history. Use one for work and one for home, or one for each customer. Each has its own window.

## Make one and switch

**New profile…** is in the command palette (`Ctrl+Shift+P`) and in **Settings → Advanced → Profiles**. Give it a name and choose whether it begins with the settings and the look you have now. Everything else begins empty.

Once there are two, the name of the open one is a button beside the tabs. Its menu has all of them:

- A click on a profile opens it in the place of this window. This one's tabs are kept for the next time.
- **Open beside this window** has both open at once.
- **Manage profiles…** renames and deletes them.

`Win+E`, a folder that another program opens and the icon of GFiles open the profile whose window you used last. A shortcut can name one: `GFiles.exe --profile=<id>`, with the name of the profile's folder as the id. `--profile=` alone is the first one.

## What is shared

| For each profile | For all of them |
| :--- | :--- |
| Settings, look, language, keys | GFiles itself and its updates |
| Tabs, history, folder views | The tools that GFiles installed, such as FFmpeg |
| Pinned folders | What File Explorer has of GFiles: `Win+E`, the default file manager, menu entries |
| The list of tags and labels, saved searches | Starting with Windows, which the first profile decides |
| Connections and their passwords | The index of instant search |
| | The recent files on the home page, which are Windows' own |
| | Imports of tags and labels, which can be taken back in any profile |

Some things follow from that:

- The first profile shares its pinned folders with File Explorer, as before. The pins of the others are only in GFiles.
- A tag is kept with the file, so a file you tagged in one profile has its tag in the others too. The names and colors of the tags belong to the profile.
- When several profiles run, the one that started first has the key for quick search. When it ends, the next one you use takes it.
- With several profiles, the list of GFiles' button in the taskbar has no folders, as all profiles share that button.
- When several profiles may answer the Open and Save dialogs of other programs, the one that sees a dialog first does.
- A profile isn't a lock. Anyone who uses your Windows account can open all of them. For files that others mustn't see there are [folders with a password](locked-folders.md).

## Delete one

**Manage profiles…** deletes a profile whose window is closed, with its settings, tabs, pins, connections and their passwords. Your files and their tags stay. If a connection has files that haven't gone to their server yet, the question says how many. The first one can't be deleted.

## Where they are

The first profile is in GFiles' data folder, where it always was. The others are in `profiles` in the same folder, and the list of them is `profiles.json`. The [portable GFiles](portable.md) has them in its own folder.
