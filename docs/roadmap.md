# Roadmap

As of 1 January 2027. Stages 1 to 4 came with 0.1.0, and stage 5 with 0.2.0. Its PDF tools and the parts 6a to 6d of
[stage 6](#stage-6-faster-copying-and-more) came with 0.3.0. The parts 6e to 6h came with 0.4.0, and 6i came with
0.5.0. The parts 6j to 6l came with 0.6.0. 6m and 6n come with the next version.

## What works

- The window, laid out like Files v4.4: tabs in the title bar, the navigation toolbar with the address bar and search, the command bar, the
  sidebar with its folder tree and the status line.
- The home page: pinned folders, drives, network shares, tags with their files, and recent files. Each can be switched
  off.
- The six layouts of Files: details, list, cards, columns, grid and adaptive, in the light and the dark theme. Each has
  sizes of its own, every one but the columns shows groups, and you choose in which one folders open
  ([check](stage-3a-check.md)).
- A tree as a seventh layout, with folders that open in place ([check](stage-5a-check.md)).
- Pictures, sound, videos and documents become other kinds of files on your own PC, and nothing is uploaded
  ([check](stage-5b-check.md)).
- SFTP, FTP and WebDAV servers, Google Drive, OneDrive and Dropbox open like a drive or a folder
  ([how](remote.md#servers-and-clouds), [check](stage-5c-check.md)).
- Folders with a password, whose files and names are encrypted (post-quantum-encryption) on the disk
  ([how](locked-folders.md), [check](stage-5d-check.md)).
- Profiles, each with its own settings, tabs, pinned folders, tags and connections, and a button to switch between them
  ([how](profiles.md), [check](stage-5e-check.md)).
- Extensions, which add commands and previews and may only do what they said before they were installed
  ([how](extensions.md), [check](stage-5f-check.md)).
- Tools for PDFs, once a setting turns them on: combine, split, turn and move pages, make smaller, set or remove a password
  ([check](stage-5g-check.md)).
- Every column of Files and every property Windows knows, in any order. A list can be sorted and grouped by each of
  them, by day, month or year for dates, with folders first, files first or both mixed
  ([check](stage-3b-check.md)).
- Up to six panes per tab, beside or over each other.
- Tabs that go into a window of their own when you drag them out, and a small window that stays in front
  ([check](stage-3f-check.md)).
- Context menus on files, folders, the sidebar and the home page.
- Dragging files between panes, tabs, the sidebar and other apps.
- The info pane with a preview of pictures, PDFs, text and more.
- The command palette, the Shelf, hop mode, labels and tags.
- Short names for folders, libraries that open as one folder, and a sidebar you can rearrange
  ([check](stage-3g-check.md)).
- Themes you can make and pass on, a picture behind the window, and Windows 11's materials
  ([check](stage-3h-check.md)).
- Saved searches, quick search from any program, and GFiles in the Open and Save dialogs of other programs, the last two
  once you switch them on ([check](stage-3i-check.md)).
- Keys and buttons of the toolbar that you can change, and a bar that filters the list ([check](stage-3e-check.md)).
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

This is every gap we know of, checked against the code on 24 December 2026, under the stage that is to close it.

### Stage 4: the first release

- What is left of it is [below](#before-the-first-release).

### Stage 6: faster copying, and more

What a comparison with [RustyFiles](https://github.com/gelenmedya/rustyfiles) showed to be missing or slower here. The
parts come in this order. Before each one, we check in the code what GFiles already does.
Risky parts get [one more review](../CONTRIBUTING.md#risky-changes) before they are merged.

**6a, copying** ✅ ([checklist](stage-6a-check.md))

- Many small files take the fast way whatever their number, from all folders in turn. A hard disk, a stick, a network drive
  and an SSD each get the number of threads that suits them.
- A speed limit, **Replace if newer**, and a PC that stays awake while something is copied or packed.

**6b, archives** ✅ ([checklist](stage-6b-check.md))

- Zip, 7z and tar.gz files are packed on all cores, and many small files are unpacked at once.
- Delete, rename, make folders and paste inside zip, 7z and tar files.
- Archives in parts, a choice of how hard to pack, and tar.gz.

**6c, drives** ✅ ([checklist](stage-6c-check.md))

- Copying goes on where it stopped after a crash or a restart.
- USB hard disks can be ejected while GFiles shows them.

**6d, small things** ✅ ([checklist](stage-6d-check.md))

- Duplicate with one key, a menu after dragging with the right button, and folders made from a list of names.
- All groups opened or closed at once.
- A search for open tabs, and the folder above in the name of tabs that are called the same.
- Programs started from the address bar, such as `cmd` or `code .`.
- Network drives connected and disconnected in GFiles.
- Photos opens a picture together with the others of its folder, so that you can go to the next one there.

**6e, views and tabs** ✅ ([checklist](stage-6e-check.md))

- A photo layout with pictures in their own shape.
- Sorting by several columns.
- Tabs that can be pinned and named.

**6f, tidying up** ✅ ([checklist](stage-6f-check.md))

- Find files with the same content under a folder.
- Rules that sort a folder by name, kind, size or age, with a preview and Undo.

**6g, dragging** ✅ ([checklist](stage-6g-check.md))

- Drop attachments from Outlook and pictures from a browser into a folder.
- Drag items out of the Recycle Bin to another folder.
- Phones and cameras in the sidebar and in This PC, with copying in both directions.

**6h, search and preview** ✅ ([checklist](stage-6h-check.md))

- GFiles in the dialogs with the older look too: Browse For Folder, and Open and Save As from before Windows Vista.
- Quick search finds programs, Windows' settings and the browser's bookmarks too, and it calculates.
- Previews of mails, SQLite databases and Jupyter notebooks.
- Instant search without an administrator, for the portable GFiles.
- Start OneDrive from the sidebar when it is off, as File Explorer does.

**6i, platform** ✅ ([checklist](stage-6i-check.md))

- RAR files read by a library in Rust, in the same closed-off process as before. ✅
- [A command line](command-line.md), `gfiles`. ✅
- [GFiles for Windows on ARM](releasing.md#x64-and-arm). ✅
- [French, Italian, Portuguese (Brazil) and Hebrew](translating.md), and GFiles' own texts in every language. ✅

**6j, SQLite editor** ✅ ([checklist](stage-6j-check.md))

- Edit SQLite databases, not only look at them, in a window of their own: every row instead of the first 1,000, cells and
  rows to change, your own SQL, and tables, columns and indexes to change. ✅
- What you change in the rows is written when you save, all of it or nothing. Before the first change, GFiles makes a copy of
  the database to go back to. ✅
- A database that another program has open can be changed too. GFiles waits for that program's locks, and doesn't write over a
  row that the program has changed in the meantime. ✅
- New databases, and tables from and to CSV. ✅

**6k, from a look at other file managers** ✅ ([checklist](stage-6k-check.md))

Twelve of them, at the end of 2026. This comes after 6j.

Fixes taken over from Glint 1.2:

- A PDF can be deleted and replaced while its preview is open. ✅
- The search in files finds text files too when documents are switched on. ✅
- Another program's preview waits when that program is busy, and doesn't give up. ✅
- Names with special characters are sorted as Windows does it for your region. ✅

New in lists, tabs and windows:

- A right click on a part of the path opens the menu of that folder. ✅
- Windows' own menu for the empty space in a folder, and for folders in the sidebar. ✅
- New tabs open a folder you choose. ✅
- A slow second click on a name renames it. This can be switched off. ✅
- Ctrl+Tab goes through the tabs in the order you last used them, as a setting. ✅
- Windows open on the virtual desktop you are on. ✅
- Pinned folders in groups. ✅

New for files:

- Drag an archive with the right button to extract it where you drop it. ✅
- An archive goes to the Recycle Bin once it is extracted, as a setting. ✅
- Close the program that holds a file, after a question. ✅
- AVIF pictures without Microsoft's extension, and the sound of videos with AC-3 or DTS through FFmpeg. ✅
- Previews of Kindle books, EPUBs and 3D models. ✅

And two more:

- Ctrl+G in Windows' own Open and Save dialogs goes to the folder that is open in GFiles. ✅
- A list of all the settings you have changed. ✅

Showing the copies and deletes of other programs in GFiles depends on
[how many want it](https://github.com/Musiker15/GFiles/issues/96).

**6l, what had no date yet** ✅ ([checklist](stage-6l-check.md))

- Install, repair and uninstall MSI packages from the menu. ✅
- Locked BitLocker drives are marked as such and can be unlocked. ✅
- Tabs at the side, as a setting. ✅
- Previews in windows of their own, several at once. ✅

**6m, the properties window** ([checklist](stage-6m-check.md))

- Compatibility settings for all users. ✅
- Switch the inheritance of permissions off and on. ✅

**6n, the network** ([checklist](stage-6n-check.md))

- A page with the computers and devices on the network, in groups as in File Explorer. ✅
- The Linux system of Docker Desktop beside the other WSL distributions. ✅

### What stays as it is

We went through this list on 1 January 2027. Each entry says why it stays.

- **Icon files with a path longer than 259 characters can't be read.** GFiles could read them by itself. But Windows has to find
  the icon again whenever it draws the folder or shortcut, and the call it has for that stops at this length.
- **A picture's title becomes its subject too.** Windows writes both when it is given one. To keep them apart, GFiles would need
  its own writer for every picture format.
- **The Recycle Bin and phones open Windows' properties.** Nearly every page of our window reads a file by its path, and these
  items have none. Little more than name, size and date would be left, and Windows shows those.
- **An item without any list of permissions gets no entries.** Everyone may do everything with it, and the first entry would shut
  all others out. Windows hardly ever makes such items.
- **The inherited permissions can't be thrown away when inheritance is switched off.** GFiles always keeps them as the item's own.
  Without them, one wrong click could lock you out of a whole tree of folders. You can still remove them one by one.
- **The permissions of subfolders can't be reset.** That would wipe what was set by hand in every folder below, and there is no way
  back. Windows' own dialog does it, and the properties window opens that.
- **Only the owner can be changed as an administrator, and only for one item at a time.** A new owner for everything in a folder
  can't be undone either. Once the item is yours, you can change its permissions without an administrator.
- **WMA, MKV, WebM and MOV files get no album cover.** The library that writes our tags doesn't know WMA, MKV and WebM. Each
  format would need a writer of its own, and a mistake in one costs the file.
- **A song with several names on the drive (hard links) gets a new cover under one of them.** GFiles writes a copy and puts it in
  the song's place, so nothing is ever half written. The other names often belong to another program, such as one that still
  shares the song as a torrent, and that needs the file as it was.
- **A click on a label with a comma in its name finds the items that have it as their label, not those that have it as a tag.**
  The service for instant search takes the comma for the end of the name. Glint uses the same service and may have installed
  its own version of it, so a change here would work on some PCs and not on others.
- **The files under a tag need instant search.** Without its index, GFiles would have to read every drive.
- **GFiles and Glint share the service for instant search.** Otherwise every drive would be indexed twice.
- **The import reads the edition of Files used last.** You can still bring in the others through an
  export, and you need that only once.
- **The import leaves out a moved item if Files didn't note its number.** Only the number says which file it was. GFiles would
  have to guess by the name, and could put a tag on the wrong file.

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
| 3b | All the columns of Files, sorting and grouping by them, groups by day, month or year, files before folders or among them, columns as wide as what is in them, the layouts of single folders in the import ([check](stage-3b-check.md)) | done |
| 3c | The rest of the [actions of Files](feature-parity.md) on files and folders, among them shortcuts, a folder made from the selection, redo and alternate data streams ([check](stage-3c-check.md)) | done |
| 3d | Git, with its columns and a settings page of its own ([check](stage-3d-check.md)) | done |
| 3e | Keys you can change, a toolbar you can arrange, a command for every switch, a bar that filters the list ([check](stage-3e-check.md)) | done |
| 3f | Up to six panes in a tab, menus for tabs, tabs that go into a window of their own, two panes in new tabs, a small window in front, the taskbar's list, `Win+E` while GFiles doesn't run ([check](stage-3f-check.md)) | done |
| 3g | The Shelf, folder aliases, a library's folders as one list, a sidebar you can rearrange, folders and groups of panes pinned to it ([check](stage-3g-check.md)) | done |
| 3h | Themes you can make and pass on, a picture behind the window, Mica, Mica Alt and acrylic ([check](stage-3h-check.md)) | done |
| 3i | GFiles in the Open and Save dialogs of other programs, quick search from any program, saved searches, a head and the README over a folder, the gallery's months, XYplorer's tags ([check](stage-3i-check.md)) | done |
| 3j | Small gaps from the check notes: exported settings with the look, a way back from an import at any time, decimals in every language, searches for text in libraries, an extension that is asked about, and more ([check](stage-3j-check.md)) | done |
| 4 | The first release: setup program, portable zip, updater, winget and Scoop, code signing, private vulnerability reporting, pictures of GFiles in `screenshots/` ([check](stage-4-check.md), [what has to be done](#before-the-first-release)) | done, but for signing and winget |
| 5a to 5f | What neither Files nor Glint has: a tree layout, converting files, cloud and SFTP connections, folders with a password, profiles and extensions | done |
| 5g | Tools for PDFs, as an option ([check](stage-5g-check.md)) | done |
| 6 | Faster copying and packing, work inside archives, duplicates, rules for folders, more views, previews and languages, ARM ([list](#stage-6-faster-copying-and-more)) | done |

Speed comes first throughout. A stage may make GFiles at most 10 % slower than Glint, measured with `scripts/compare.ps1`.

## Before the first release

- [x] Pictures and recordings of GFiles in `screenshots/`, where Glint's were. Four are gone, because they showed Glint's
      photo map and color wheel, which GFiles doesn't have.
- [x] A setup program ([README](../crates/fg-app/installer/README.md)) and a [portable zip](portable.md).
- [x] An updater ([how it works](architecture/updates.md)).
- [x] The update key ([how it was made](releasing.md#the-update-key)).
- [x] A public repository. Nobody can download an update, a winget package or a Scoop package from a private one.
- [x] GFiles in the [Scoop bucket](https://github.com/Musiker15/scoop-bucket), which every release updates
      ([how](releasing.md#the-keys-for-scoop-and-winget)).
- [ ] GFiles in winget. Every release opens a pull request there, and Microsoft has to accept the first one.
- [ ] GFiles in the Microsoft Store. The [package](../crates/fg-app/msix/README.md) is ready and tried on every pull request.
      The name is reserved. The first submission is made by hand, and Microsoft has to accept it.
- [ ] Code signing. The first release goes out unsigned, so SmartScreen warns about the setup. SignPath's program for open
      source wants a project that is better known first; we can apply again later. The workflow signs with SignPath once
      its two secrets are set.
- [x] Private vulnerability reporting ([how to report something](../SECURITY.md)).
- [x] The setup program tried for real, by CI ([what is left](stage-4-check.md#2-not-checked-yet)).
- [x] A ruleset for `main` that refuses direct pushes, so that every change comes in by a pull request with green
      checks.
