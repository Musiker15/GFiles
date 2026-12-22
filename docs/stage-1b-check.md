# Stage 1b: views, two panes, menus and the info pane

Stage 1b brought the grid and columns views, two panes per tab, context menus, dragging within the window and to other
apps, the info pane, the command palette, the basket and hop mode. The code is in `fg-views` and `fg-shell`; what
changed in Glint's own crates is listed in [glint-patches.md](glint-patches.md), rows 8 to 14.

## 1. Speed against Glint

Measured on 22 December 2026 with `scripts/compare.ps1 -Runs 10 -WindowRuns 5`, as in [stage 1a](stage-1a-check.md):
the same PC, both apps with the `profiling` profile, both windows the same size, light theme, English. Start is
`C:\Windows\System32`, 10 starts per app. The window figures come from a folder of 100,000 empty files, 5 runs of
GFiles and 3 of Glint. Times in ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 337.5 | | 314.2 | | −6.9 % |
| Start, warm (9 runs) | 323.0 | 359.0 | 328.0 | 333.7 | +1.5 % |
| Start, warm, GFiles with its info pane | 323.0 | 359.0 | 313.5 | 343.0 | −2.9 % |
| open: draw | 3.25 | 3.79 | 3.02 | 3.95 | −7.0 % |
| scroll: draw | 3.24 | 3.75 | 2.82 | 3.44 | −12.9 % |
| scroll: input to frame | 3.32 | 3.32 | 7.85 | 7.85 | +136.1 % |
| scroll: present | 1.61 | 2.14 | 2.06 | 2.61 | +27.7 % |
| change view: draw | 3.82 | 4.94 | 3.36 | 4.25 | −12.0 % |
| grid scroll: draw | 4.46 | 5.09 | 4.11 | 4.72 | −7.8 % |
| grid scroll: present | 0.36 | 1.61 | 0.73 | 1.91 | +101.9 % |
| grid zoom: draw | 3.66 | 4.85 | 3.09 | 4.28 | −15.6 % |

- **Goal 2 holds** (at most 10 % slower than Glint) for the warm start and for drawing in every view. Nothing had to be
  toned down.
- Glint opens with its preview pane, GFiles without. The third row is therefore the fairer comparison. The two GFiles
  rows are closer to each other than single starts are, so the pane's own cost doesn't show.
- `present` is still slower than Glint's, by 0.4 ms a frame. The cause is open.
- `scroll: input to frame` is one frame per run, the pointer moving onto the list. It says little about scrolling.
- The run was made on commit `fc2ac1ef` with the longer benchmark. The fixes that came after it (section 2) were not
  measured again.

## 2. Looked at in the app

GFiles.exe (`profiling` profile) on Windows 11 in German, on 22 December 2026, with a test profile and a test folder:

- Details, grid and columns, two panes beside and over each other, the home page, the menus and the palette, in the
  light theme. In the dark one the grid, a menu, the info pane, the palette and the home page.
- Menus on a file, a folder, the empty part, a place in the sidebar and a tile of the home page. A right click in the
  other pane acts on that pane.
- The info pane with a picture, a PDF and a text file.
- Dragging a file into the other pane, and Ctrl+Z after it. Dragging a file from Files into a folder in GFiles, and one
  from GFiles into Files. File Explorer itself was not tried.
- At 700 px the second pane goes away and the toolbar moves buttons into its "More" menu. The pane is back when the
  window is wide again.
- Hop mode with two panes, and the basket with a file in it.

Two things turned up and are fixed: the palette offered Glint's tab commands, which only know the tabs of the pane with
the keyboard, and a first start drew in Glint's pink where Files takes the accent color from Windows.

A review of the code found five more, fixed with a test each: a click on a tab left the keyboard on the tab, a tab shown
in another way could leave it in the wrong pane, Ctrl+Shift+T brought back only the first pane of a split tab, a pair
could outlive a change of workspace, and comparing stayed on after its second pane had closed. These were not looked at
in the app again.

The copy queue's panel under its button was not looked at in the app. Tests cover it.

## 3. Where it differs from Files on purpose

- A menu starts with the file's name and has the labels as colored dots. Commands other programs add to Windows' menu
  are behind "Show more options"; Files lists them right away.
- Both panes keep their status line. Files shows only the active one's.
- The info pane is Glint's preview with the details below it, not two tabs. It starts closed, as in Files.
- The layout menu has the disk usage map where Files has List, Cards and Adaptive.
- Dragging the line between two panes stops at 100 px. Files closes the second pane there. The line can also be moved
  with the keyboard.
- A tab that is dragged shows a line where it will go. In Files the other tabs move aside.
- Alt+Shift+B adds to the basket, because Ctrl+Shift+B is the toolbar's key in Files. Clean up has no key.
- The copy queue's panel stays open until its button, Hide or Escape closes it.

## 4. Known gaps

- List, Cards and Adaptive layouts, and a row height to choose, are missing.
- Dropping a folder on the "Pinned" title doesn't pin it, and a tab can't be dragged out into a window of its own.
- "Recent files" on the home page have no menu until stage 2.
- A saved workspace keeps the second pane of the active tab only. Saving the session comes with stage 1c.
- "Duplicate tab" copies the first pane only.
- In a narrow window, files dropped on a tab in the background can go into its second pane, which is hidden. The label
  at the pointer names the folder.
- Folders opened one after another with the middle button in the second pane stand in the reverse order.
- Hop mode doesn't mark the home page's tiles or the toolbars' buttons.
- With the second pane active, the palette doesn't offer "Next tab" and "Previous tab". Their keys work.
- The Recycle Bin's icon is hard to see in the dark theme.
- Settings and F1 still come from Glint. "Edit sidebar" and the place of the preview pane are in there and do nothing
  here.
- Open from [stage 1a](stage-1a-check.md#4-known-gaps): reads of a drive that never answers pile up, an open folder in
  the sidebar isn't read again when its subfolders change, and the strip that resizes the sidebar can't be moved with
  the keyboard.
