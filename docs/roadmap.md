# Roadmap

As of 23 December 2026. Stages 1, 2 and 3a are done.

## What works

- The window, laid out like Files v4.4: tabs in the title bar, the navigation toolbar with the address bar and search, the command bar, the
  sidebar with its folder tree and the status line.
- The home page: pinned folders, drives, network shares, tags with their files, and recent files. Each can be switched
  off.
- The six layouts of Files: details, list, cards, columns, grid and adaptive, in the light and the dark theme. Each has
  sizes of its own, every one but the columns shows groups, and you choose in which one folders open
  ([check](stage-3a-check.md)).
- Two panes per tab, beside or over each other.
- Context menus on files, folders, the sidebar and the home page.
- Dragging files between panes, tabs, the sidebar and other apps.
- The info pane with a preview of pictures, PDFs, text and more.
- The command palette, the basket, hop mode, labels and tags.
- New folder, cut, copy, paste, rename and delete, with undo and an optional copy queue.
- Your tabs, split ones included, the window's place and the sidebar's width come back at the next start.
- One GFiles runs. Starting it again, `Win+E` and folders from other programs go to the window that is open.
- `Win+E`, opening folders by default and "Open in GFiles" in File Explorer's menu, each a switch in the settings
  ([how it works](explorer-integration.md)).
- Running on in the notification area when the window is closed, and starting with Windows.
- More windows with Ctrl+N. Each is a process of its own that ends with the first one, and only the first one's tabs
  and settings are kept.
- A script that installs GFiles for you and takes it off again.
- A properties window for one item or many, with details, hashes, shortcuts and icons ([check](stage-2a-check.md)), and
  with security, signatures, compatibility, libraries and album covers ([check](stage-2b-check.md)).
- The habits of Files, each a switch in the settings: opening with one click, check boxes, a double click on empty space
  to go up, extensions, files starting with a dot, formats of dates and sizes, what the context menu shows, and the
  language ([check](stage-2d-check.md)).
- Taking over tags and settings from Files, with a look at what changes first and an Undo
  ([what comes along](import-from-files.md)).

## What's missing

This is every gap we know of, checked against the code on 23 December 2026, under the stage that is to close it. If one of
the smaller gaps turns out to have no good fix, it moves to the last list with the reason.


### Stage 3b: columns, sorting and groups

- Columns for the date created, the path, where a deleted item was and when it was deleted, the sync status, and any
  other property Windows knows.
- Sorting and grouping by those, grouping by name, and turning the order of the groups around.
- Groups by day, month or year.
- Files before folders, or both mixed.
- Columns as wide as what is in them.

- The import leaves the layouts of single folders behind.

### Stage 3c: files and folders

- Making a shortcut, a folder with the selection in it, any new item from a dialog, and an alternate data stream.
- Moving everything out of the subfolders into one folder.
- Redo.
- Play all, open all items of a tag, a picture for the lock screen, and pictures as a slideshow on the desktop.
- Installing certificates, fonts and drivers.
- Running as another user or with PowerShell, and a terminal as administrator.
- Pinning to Start.
- Notepad, code editors, the log and the settings file as commands of their own.
- The switches for shortcuts, the folder with the selection and pinning to Start in the settings of the context menu.

### Stage 3d: Git

- Clone, init, fetch, pull, push, sync, branches and the status of files, with columns and a settings page.

### Stage 3e: keys, toolbar and commands

- Keys you can change and a toolbar you can arrange, and both in the import.
- Commands for the theme, extensions, files starting with a dot, the filter header, the details pane and clearing the
  selection.
- Hop mode doesn't mark the home page's tiles or the toolbars' buttons.
- F1 opens Glint's list of keys instead of help for GFiles.

### Stage 3f: tabs, panes and windows

- More than two panes in a tab, and groups of them pinned to the sidebar.
- Dragging a tab out into a window of its own.
- Two panes in every new tab, and opening the current folder in the other pane.
- The buttons for tab actions and for running operations as Files has them, and closing the tabs to the left or right.
- A compact window that stays on top.
- The taskbar button's list of places and its progress bar.
- The palette doesn't offer "Next tab" and "Previous tab" while the second pane is active. Their keys work.
- Only the tab in front is checked at the start.
- There is no tray icon until the first folder has answered, and a second start waits that long.
- A window started in the notification area isn't maximized when a second start brings it up.
- "Close all tabs" only hides the window while GFiles runs on.
- Some builds of Windows don't read the registry entry for `Win+E`, so the key opens GFiles only while it runs. Files
  writes the same entry and has the same gap. A small helper that starts with Windows and waits for nothing but that key
  would close it.

### Stage 3g: Shelf, libraries and sidebar

- The Shelf. Until then the basket takes its place.
- A library opens one of its folders, not all of them in one list, and keeps its old name in the sidebar after a rename.
- "Open in new tab" stays in a library's menu when it is switched off.
- Folder aliases.
- A sidebar you can rearrange, with names of your own for network shares.
- Dropping a folder on the "Pinned" title doesn't pin it, and the sidebar's menu has no "Copy".
- An open folder in the sidebar isn't read again when its subfolders change.
- The strip that resizes the sidebar has no role for screen readers and can't be moved with the keyboard.
- A folder's own icon isn't shown in the sidebar and the columns view.

### Stage 3h: themes

- Themes you can make and import, with the colors and the background picture of Files.
- A wallpaper behind the window. It can be set, but isn't drawn.
- The Recycle Bin's icon is hard to see in the dark theme.

### Stage 3i: other programs' dialogs, and the rest of Glint

- The Open and Save dialogs of other programs stay Windows' own.
- Saved searches, a bar over the results, and Quick search from any app.
- A head over each folder with filters by kind, and the folder's README over its files.
- The gallery's years and months at the side.
- Following XYplorer's tags as they change.

### Stage 3j: smaller gaps

- Reads of a drive that never answers pile up.
- A search inside files doesn't know labels you made yourself, and a click on a label with a comma in its name misses
  the items that have it as a tag.
- An import can be taken back for 20 seconds only.
- The exported settings leave out the home page, the sidebar, the bars, the row height, the start pages, the language
  and how lists behave.
- The home page is empty if the only widgets switched on have nothing to show.
- The address bar says "This PC" while the settings are in front, and five hints name a settings page of Glint's.
- Rounded sizes have a point in German as well ("6.3 KB").
- The properties window doesn't ask before it changes an extension, and a long path in it breaks after `C:`.
- Permissions: switching off inheritance, resetting subfolders, changes as administrator, a new owner for everything in
  a folder.
- Changing the owner fails on a mapped network drive, and nobody hears of a failure once the window is closed.
- A renamed program loses its compatibility settings.
- Album covers: none for WMA, MKV, WebM and MOV, a song with hard links gets its cover under one name only, and "Remove
  album cover" writes every song anew.
- A deep comparison of two folders can name a file that the lists leave out.
- Permissions that another program changes while GFiles saves the same file's properties are lost.

### Stage 4: before the first release

- An installer and an updater.
- A portable copy. Its code is there, but there is no package and nobody has tried it.
- A second copy installed with `-Target` takes over the Start menu entry, and uninstalling it clears the first one's
  notification identity.
- A copy that isn't installed says the switches need "GFiles' setup program or Scoop". It means the install script.

### Stage 5: beyond Files and Glint

Neither of the two has these. They come after the first release, each as a part of its own.

- 5a: a tree as a seventh layout, with folders that open in place.
- 5b: converting pictures, sound, videos and documents on your own PC, without uploading anything.
- 5c: connections to SFTP, FTP, WebDAV, Google Drive, OneDrive and Dropbox next to the Windows shares that work today,
  each opened like a folder or as a drive.
- 5d: folders with a password, whose files and names are encrypted on the disk.
- 5e: profiles, each with its own settings, tabs, pinned folders and tags, and a way to switch between them.
- 5f: extensions that add commands and previews. One is installed from a folder or a zip on the PC, or by the address of
  its GitHub repository, where GFiles finds the extension by itself. Before it is added, GFiles shows what it may do.
- 5g, optional: tools for PDFs, such as combining, splitting, making smaller and protecting. They would build on the
  engine of [PdfCraft](https://github.com/storytold/pdfcraft) (Rust, Apache-2.0 or MIT) and stay off until a setting
  turns them on.

### What stays as it is

- Icon files with a path longer than 259 characters can't be read, and a picture's title becomes its subject too. Both
  are how Windows does it.
- The Recycle Bin and phones open Windows' properties, because their items have no path.
- An item without any list of permissions gets no entries, because the first one would shut everyone else out.
- Compatibility settings "for all users" are Windows' own to change.
- The files under a tag need instant search. Without its index, GFiles would have to read every drive.
- GFiles and Glint share the service for instant search, so that no drive is indexed twice.
- The import reads the edition of Files used last, and the others through an export. It leaves out a moved item if Files
  didn't note its number.

## Stages

| Stage | What it brings | State |
| :--- | :--- | :--- |
| 0 | Proof that Glint's engine can carry the look of Files, and a first measurement ([findings](stage-0-findings.md)) | done |
| 1a | The window and the home page ([check](stage-1a-check.md)) | done |
| 1b | Grid and columns views, two panes, context menus, copying and moving by menu and drag, info pane ([check](stage-1b-check.md)) | done |
| 1c | `Win+E` and folders, one running GFiles, the tray, the session and the window's place saved, an install script ([check](stage-1c-check.md)) | done |
| 1d | Import of tags and settings from Files ([check](stage-1d-check.md)) | done |
| 2a | The properties window ([check](stage-2a-check.md)) | done |
| 2b | Security, signatures, compatibility, libraries and album covers in the properties window ([check](stage-2b-check.md)) | done |
| 2c | More on the home page, a section for libraries in the sidebar, settings laid out like those of Files ([check](stage-2c-check.md)) | done |
| 2d | The settings of Files that change lists, clicks and menus: file extensions, dot and system files, opening with a single click, a double-click on empty space, check boxes, formats of dates and sizes, a warning when an extension changes, what the context menu shows, the language ([check](stage-2d-check.md)) | done |
| 3a | The List, Cards and Adaptive layouts, groups in every layout but the columns, sizes for each layout, a default layout ([check](stage-3a-check.md)) | done |
| 3b | All the columns of Files, sorting and grouping by them, groups by day, month or year, files before folders or among them, columns as wide as what is in them | next |
| 3c | The rest of the [actions of Files](feature-parity.md) on files and folders, among them shortcuts, a folder made from the selection, redo and alternate data streams | planned |
| 3d | Git, with a settings page of its own | planned |
| 3e | Keys you can change, a toolbar you can arrange, a command for every switch | planned |
| 3f | More than two panes in a tab, tabs you can drag out into a window, two panes in every new tab, the buttons for tabs and running operations, a compact window | planned |
| 3g | The Shelf, a library's folders as one list, folder aliases, a sidebar you can rearrange | planned |
| 3h | Themes you can make and import, with the colors and the background picture of Files | planned |
| 3i | GFiles in the Open and Save dialogs of other programs, and what else Glint has and GFiles doesn't | planned |
| 3j | The smaller gaps from the check notes | planned |
| 4 | The first release: installer, updater, winget and Scoop, code signing, private vulnerability reporting, pictures of GFiles in `screenshots/` ([what has to be done](#before-the-first-release)) | planned |
| 5 | What neither Files nor Glint has: a tree layout, converting files, cloud and SFTP connections, folders with a password, profiles, extensions, and PDF tools as an option ([list](#stage-5-beyond-files-and-glint)) | planned |

Speed comes first throughout. A stage may make GFiles at most 10 % slower than Glint, measured with `scripts/compare.ps1`.

## Before the first release

- [ ] Replace all 31 pictures and recordings in `screenshots/`, which still show Glint, with ones of GFiles. The file
      names stay, because `docs/features.md` and `crates/glint/msix/listing.json` use them.
- [ ] An installer.
- [ ] An updater.
- [ ] GFiles in winget and Scoop. `.github/workflows/packages.yml` already gives each published release to both, but
      for Glint: the name of the installer, the package's id, the bucket `shadijhade/scoop-bucket` and
      `scripts/package-manifests.mjs` have to become those of GFiles. It needs a Scoop bucket of our own and the
      secrets `SCOOP_BUCKET_KEY` and `WINGET_TOKEN`. The installer comes first, because both packages install from it,
      and so does the updater, whose `latest.json` the workflow checks. `release.yml` still releases from `master`.
- [ ] Code signing.
- [ ] Private vulnerability reporting.
- [ ] A ruleset for `main` that refuses direct pushes, so that every change comes in by a pull request with green
      checks.
