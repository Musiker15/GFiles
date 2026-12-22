# Roadmap

As of 22 December 2026. Stage 1b is done, stage 1c is next.

## What works

- The window, laid out like Files v4.4: tabs in the title bar, the navigation toolbar with the address bar and search,
  the command bar, the sidebar with its folder tree and the status line.
- The home page: pinned folders, drives, network shares, tags and recent files.
- Details, grid and columns views, in the light and the dark theme.
- Two panes per tab, beside or over each other.
- Context menus on files, folders, the sidebar and the home page.
- Dragging files between panes, tabs, the sidebar and other apps.
- The info pane with a preview of pictures, PDFs, text and more.
- The command palette, the basket, hop mode, labels and tags.
- New folder, cut, copy, paste, rename and delete, with undo and an optional copy queue.
- Several windows. The one opened first keeps the settings, the others only read them.

## What's missing

The gaps we know of are listed in [stage-1b-check.md](stage-1b-check.md#4-known-gaps). The biggest ones:

- Files' List, Cards and Adaptive layouts.
- The session and the window's place aren't kept.
- `Win+E`, the tray and an updater.
- Settings still come from Glint. They say "Glint" and offer things this window doesn't have yet.

## Stages

| Stage | What it brings | State |
| :--- | :--- | :--- |
| 0 | Proof that Glint's engine can carry Files' look, and a first measurement ([findings](stage-0-findings.md)) | done |
| 1a | The window and the home page ([check](stage-1a-check.md)) | done |
| 1b | Grid and columns views, two panes, context menus, copying and moving by menu and drag, info pane ([check](stage-1b-check.md)) | done |
| 1c | `Win+E`, one process for all windows, the session and the window's place saved | next |
| 1d | Import of tags, pins and settings from Files | planned |
| 2 | More on the home page, the properties dialog, settings laid out like Files' | planned |
| 3 | Git, the Shelf, a toolbar you can arrange, themes you can make and import, and the rest of the [parity list](feature-parity.md) | planned |
| 4 | The first release: installer, code signing, private vulnerability reporting | planned |

Speed comes first throughout. A stage may make GFiles at most 10 % slower than Glint, measured with
`scripts/compare.ps1`.
