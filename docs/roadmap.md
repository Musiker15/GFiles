# Roadmap

As of 23 December 2026. Stages 1 and 2 are done.

## What works

- The window, laid out like Files v4.4: tabs in the title bar, the navigation toolbar with the address bar and search, the command bar, the
  sidebar with its folder tree and the status line.
- The home page: pinned folders, drives, network shares, tags with their files, and recent files. Each can be switched
  off.
- Details, grid and columns views, in the light and the dark theme.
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

The gaps we know of are listed in [stage-1d-check.md](stage-1d-check.md#4-known-gaps),
[stage-2a-check.md](stage-2a-check.md#4-known-gaps), [stage-2b-check.md](stage-2b-check.md#4-known-gaps),
[stage-2c-check.md](stage-2c-check.md#4-known-gaps) and [stage-2d-check.md](stage-2d-check.md#4-known-gaps). The biggest
ones:

- The List, Cards and Adaptive layouts of Files (stage 3a).
- More than two panes in a tab, and dragging a tab out into a window of its own (stage 3f).
- The Open and Save dialogs of other programs stay Windows' own (stage 3i).
- An updater and a proper installer (stage 4).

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
| 3a | The List, Cards and Adaptive layouts, groups in every layout but the columns, sizes for each layout, a default layout | next |
| 3b | All the columns of Files, sorting and grouping by them, groups by day, month or year, files before folders or among them, columns as wide as what is in them | planned |
| 3c | The rest of the [actions of Files](feature-parity.md) on files and folders, among them shortcuts, a folder made from the selection, redo and alternate data streams | planned |
| 3d | Git, with a settings page of its own | planned |
| 3e | Keys you can change, a toolbar you can arrange, a command for every switch | planned |
| 3f | More than two panes in a tab, tabs you can drag out into a window, two panes in every new tab, the buttons for tabs and running operations, a compact window | planned |
| 3g | The Shelf, a library's folders as one list, folder aliases, a sidebar you can rearrange | planned |
| 3h | Themes you can make and import, with the colors and the background picture of Files | planned |
| 3i | GFiles in the Open and Save dialogs of other programs, and what else Glint has and GFiles doesn't | planned |
| 3j | The smaller gaps from the check notes | planned |
| 4 | The first release: installer, updater, code signing, private vulnerability reporting, pictures of GFiles in `screenshots/` ([what has to be done](#before-the-first-release)) | planned |

Speed comes first throughout. A stage may make GFiles at most 10 % slower than Glint, measured with `scripts/compare.ps1`.

## Before the first release

- [ ] Replace all 31 pictures and recordings in `screenshots/`, which still show Glint, with ones of GFiles. The file
      names stay, because `docs/features.md` and `crates/glint/msix/listing.json` use them.
- [ ] An installer.
- [ ] An updater.
- [ ] Code signing.
- [ ] Private vulnerability reporting.
