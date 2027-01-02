# What was built, stage by stage

Every stage up to 6n is built. Each has a check page with what was tried, how you can try it yourself and which gaps are
known. What is still open is in the [roadmap](roadmap.md), and what GFiles does today is in [features.md](features.md).

## Stages 0 to 5

| Stage | What it brought | Version |
| :--- | :--- | :--- |
| 0 | Proof that Glint's engine can carry the look of Files, and a first measurement ([findings](stage-0-findings.md)) |  |
| 1a | The window and the home page ([check](stage-1a-check.md)) | 0.1.0 |
| 1b | Grid and columns views, two panes, context menus, copying and moving by menu and drag, info pane ([check](stage-1b-check.md)) | 0.1.0 |
| 1c | `Win+E` and folders, one running GFiles, the tray, the session and the window's place saved, an install script ([check](stage-1c-check.md)) | 0.1.0 |
| 1d | Import of tags and settings from Files ([check](stage-1d-check.md)) | 0.1.0 |
| 2a | The properties window ([check](stage-2a-check.md)) | 0.1.0 |
| 2b | Security, signatures, compatibility, libraries and album covers in the properties window ([check](stage-2b-check.md)) | 0.1.0 |
| 2c | More on the home page, a section for libraries in the sidebar, settings laid out like those of Files ([check](stage-2c-check.md)) | 0.1.0 |
| 2d | The settings of Files that change lists, clicks and menus: file extensions, dot and system files, opening with a single click, a double-click on empty space, check boxes, formats of dates and sizes, a warning when an extension changes, what the context menu shows, the language ([check](stage-2d-check.md)) | 0.1.0 |
| 3a | The List, Cards and Adaptive layouts, groups in every layout but the columns, sizes for each layout, a default layout ([check](stage-3a-check.md)) | 0.1.0 |
| 3b | All the columns of Files, sorting and grouping by them, groups by day, month or year, files before folders or among them, columns as wide as what is in them, the layouts of single folders in the import ([check](stage-3b-check.md)) | 0.1.0 |
| 3c | The rest of the [actions of Files](feature-parity.md) on files and folders, among them shortcuts, a folder made from the selection, redo and alternate data streams ([check](stage-3c-check.md)) | 0.1.0 |
| 3d | Git, with its columns and a settings page of its own ([check](stage-3d-check.md)) | 0.1.0 |
| 3e | Keys you can change, a toolbar you can arrange, a command for every switch, a bar that filters the list ([check](stage-3e-check.md)) | 0.1.0 |
| 3f | Up to six panes in a tab, menus for tabs, tabs that go into a window of their own, two panes in new tabs, a small window in front, the taskbar's list, `Win+E` while GFiles doesn't run ([check](stage-3f-check.md)) | 0.1.0 |
| 3g | The Shelf, folder aliases, a library's folders as one list, a sidebar you can rearrange, folders and groups of panes pinned to it ([check](stage-3g-check.md)) | 0.1.0 |
| 3h | Themes you can make and pass on, a picture behind the window, Mica, Mica Alt and acrylic ([check](stage-3h-check.md)) | 0.1.0 |
| 3i | GFiles in the Open and Save dialogs of other programs, quick search from any program, saved searches, a head and the README over a folder, the gallery's months, XYplorer's tags ([check](stage-3i-check.md)) | 0.1.0 |
| 3j | Small gaps from the check notes: exported settings with the look, a way back from an import at any time, decimals in every language, searches for text in libraries, an extension that is asked about, and more ([check](stage-3j-check.md)) | 0.1.0 |
| 4 | The first release: setup program, portable zip, updater, Scoop, private vulnerability reporting, pictures of GFiles in `screenshots/` ([check](stage-4-check.md)) | 0.1.0 |
| 5a to 5f | What neither Files nor Glint has: a tree layout, converting files, cloud and SFTP connections, folders with a password, profiles and extensions (checks: [5a](stage-5a-check.md), [5b](stage-5b-check.md), [5c](stage-5c-check.md), [5d](stage-5d-check.md), [5e](stage-5e-check.md), [5f](stage-5f-check.md)) | 0.2.0 |
| 5g | Tools for PDFs, as an option ([check](stage-5g-check.md)) | 0.3.0 |

## Stage 6: faster copying, and more

What a comparison with [RustyFiles](https://github.com/gelenmedya/rustyfiles) showed to be missing or slower here.

### 6a, copying

Came with 0.3.0 ([check](stage-6a-check.md)).

- Many small files take the fast way whatever their number, from all folders in turn. A hard disk, a stick, a network drive
  and an SSD each get the number of threads that suits them.
- A speed limit, **Replace if newer**, and a PC that stays awake while something is copied or packed.

### 6b, archives

Came with 0.3.0 ([check](stage-6b-check.md)).

- Zip, 7z and tar.gz files are packed on all cores, and many small files are unpacked at once.
- Delete, rename, make folders and paste inside zip, 7z and tar files.
- Archives in parts, a choice of how hard to pack, and tar.gz.

### 6c, drives

Came with 0.3.0 ([check](stage-6c-check.md)).

- Copying goes on where it stopped after a crash or a restart.
- USB hard disks can be ejected while GFiles shows them.

### 6d, small things

Came with 0.3.0 ([check](stage-6d-check.md)).

- Duplicate with one key, a menu after dragging with the right button, and folders made from a list of names.
- All groups opened or closed at once.
- A search for open tabs, and the folder above in the name of tabs that are called the same.
- Programs started from the address bar, such as `cmd` or `code .`.
- Network drives connected and disconnected in GFiles.
- Photos opens a picture together with the others of its folder, so that you can go to the next one there.

### 6e, views and tabs

Came with 0.4.0 ([check](stage-6e-check.md)).

- A photo layout with pictures in their own shape.
- Sorting by several columns.
- Tabs that can be pinned and named.

### 6f, tidying up

Came with 0.4.0 ([check](stage-6f-check.md)).

- Find files with the same content under a folder.
- Rules that sort a folder by name, kind, size or age, with a preview and Undo.

### 6g, dragging

Came with 0.4.0 ([check](stage-6g-check.md)).

- Drop attachments from Outlook and pictures from a browser into a folder.
- Drag items out of the Recycle Bin to another folder.
- Phones and cameras in the sidebar and in This PC, with copying in both directions.

### 6h, search and preview

Came with 0.4.0 ([check](stage-6h-check.md)).

- GFiles in the dialogs with the older look too: Browse For Folder, and Open and Save As from before Windows Vista.
- Quick search finds programs, Windows' settings and the browser's bookmarks too, and it calculates.
- Previews of mails, SQLite databases and Jupyter notebooks.
- Instant search without an administrator, for the portable GFiles.
- Start OneDrive from the sidebar when it is off, as File Explorer does.

### 6i, platform

Came with 0.5.0 ([check](stage-6i-check.md)).

- RAR files read by a library in Rust, in the same closed-off process as before.
- [A command line](command-line.md), `gfiles`.
- [GFiles for Windows on ARM](releasing.md#x64-and-arm).
- [French, Italian, Portuguese (Brazil) and Hebrew](translating.md), and GFiles' own texts in every language.

### 6j, SQLite editor

Came with 0.6.0 ([check](stage-6j-check.md)).

- Edit SQLite databases, not only look at them, in a window of their own: every row instead of the first 1,000, cells and
  rows to change, your own SQL, and tables, columns and indexes to change.
- What you change in the rows is written when you save, all of it or nothing. Before the first change, GFiles makes a copy of
  the database to go back to.
- A database that another program has open can be changed too. GFiles waits for that program's locks, and doesn't write over a
  row that the program has changed in the meantime.
- New databases, and tables from and to CSV.

### 6k, from a look at other file managers

Came with 0.6.0 ([check](stage-6k-check.md)).

We looked at twelve of them at the end of 2026.

Fixes taken over from Glint 1.2:

- A PDF can be deleted and replaced while its preview is open.
- The search in files finds text files too when documents are switched on.
- Another program's preview waits when that program is busy, and doesn't give up.
- Names with special characters are sorted as Windows does it for your region.

New in lists, tabs and windows:

- A right click on a part of the path opens the menu of that folder.
- Windows' own menu for the empty space in a folder, and for folders in the sidebar.
- New tabs open a folder you choose.
- A slow second click on a name renames it. This can be switched off.
- Ctrl+Tab goes through the tabs in the order you last used them, as a setting.
- Windows open on the virtual desktop you are on.
- Pinned folders in groups.

New for files:

- Drag an archive with the right button to extract it where you drop it.
- An archive goes to the Recycle Bin once it is extracted, as a setting.
- Close the program that holds a file, after a question.
- AVIF pictures without Microsoft's extension, and the sound of videos with AC-3 or DTS through FFmpeg.
- Previews of Kindle books, EPUBs and 3D models.

And two more:

- Ctrl+G in Windows' own Open and Save dialogs goes to the folder that is open in GFiles.
- A list of all the settings you have changed.

### 6l, what had no date yet

Came with 0.6.0 ([check](stage-6l-check.md)).

- Install, repair and uninstall MSI packages from the menu.
- Locked BitLocker drives are marked as such and can be unlocked.
- Tabs at the side, as a setting.
- Previews in windows of their own, several at once.

### 6m, the properties window

Comes with the next version ([check](stage-6m-check.md)).

- Compatibility settings for all users.
- Switch the inheritance of permissions off and on.

### 6n, the network

Comes with the next version ([check](stage-6n-check.md)).

- A page with the computers and devices on the network, in groups as in File Explorer.
- The Linux system of Docker Desktop beside the other WSL distributions.

## Stage 7

### 7a, lists

Comes with the next version ([check](stage-7a-check.md)).

- Columns move with **Move left** and **Move right** in the menu of their header, besides dragging.
- A list can keep all of its columns and scroll sideways.
- A column for the space that files and folders take on the disk.

### 7b, previews

Comes with the next version ([check](stage-7b-check.md)).

- **Copy picture** in the right-click menu, under the preview and in the corner of the picture.
- Text can be changed in the preview, once that is switched on.

### 7c, folders

Comes with the next version ([check](stage-7c-check.md)).

- A color and a sign of its own for a folder, which File Explorer shows too.

### 7d, search

Comes with the next version ([check](stage-7d-check.md)).

- A search without accents finds names with them.
- The search goes through external drives that aren't connected, and says how old their index is.
- Names and folder sizes from Everything, if that is running.

### 7e, Vietnamese

Comes with the next version ([check](stage-7e-check.md)).

- GFiles speaks [Vietnamese](translating.md), its thirteenth language with English.

## What the first release needed

- Pictures and recordings of GFiles in `screenshots/`, where Glint's were. Four are gone, because they showed Glint's
  photo map and color wheel, which GFiles doesn't have.
- A setup program ([README](../crates/fg-app/installer/README.md)) and a [portable zip](portable.md).
- An updater ([how it works](architecture/updates.md)).
- The update key ([how it was made](releasing.md#the-update-key)).
- A public repository. Nobody can download an update, a winget package or a Scoop package from a private one.
- GFiles in the [Scoop bucket](https://github.com/Musiker15/scoop-bucket), which every release updates
  ([how](releasing.md#the-keys-for-scoop-and-winget)).
- Private vulnerability reporting ([how to report something](../SECURITY.md)).
- The setup program tried for real, by CI ([what is left](stage-4-check.md#2-not-checked-yet)).
- A ruleset for `main` that refuses direct pushes, so that every change comes in by a pull request with green
  checks.
