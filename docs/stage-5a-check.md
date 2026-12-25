# Stage 5a: the tree

Stage 5a added a seventh layout: the rows and columns of the details, with folders that open in place. What is open and
how the levels become one list is in `glint-explorer` (`explorer/tree.rs`, `explorer/rows/tree.rs`), and the arrows and
the indent are drawn in `glint-views` (`file_list/branch.rs`). Glint's crates changed in
[patches 116 to 118](glint-patches.md). Glint itself doesn't offer the tree.

| Where | What is new |
|---|---|
| Layout menu, `Ctrl+Shift+8`, `Ctrl+K` | Tree |
| Arrow keys | `→` opens a folder, then goes to the first item in it. `←` closes it, or goes to the folder an item is in |
| Settings | The tree can be the layout that folders open in |

Each level is sorted by itself. A filter keeps the folders that lead to a match. An open folder is watched like the one
you are in, so changes show at once.

## 1. Speed

Measured on December 25, 2026 with `scripts/compare.ps1`, warm starts as the median of 7:

| | Glint | GFiles |
|---|---|---|
| Start into a folder | 289 ms | 272 ms |
| Start with the info pane | 289 ms | 287 ms |
| Start with five tabs | 287 ms | 286 ms |
| Drawing a frame while scrolling 100,000 files | 2.83 ms | 2.64 ms |
| Handing that frame to Windows | 2.04 ms | 2.25 ms |
| Drawing a frame while scrolling the grid | 3.63 ms | 3.70 ms |

Handing over a frame took 10.3 % longer. Drawing and handing over together took 4.87 ms in Glint and 4.89 ms in GFiles.
The windows were measured twice for GFiles and once for Glint, so single values here vary more than the starts do.

## 2. Checked

Each rule has a test. For the rules that decide what is selected, copied and deleted, the rule was broken on purpose to
see its test fail: an item in a selected folder isn't taken a second time, a folder that closes takes the selection out
of itself, and what is selected after deleting a folder isn't one of the items in it.

On the screen we opened and closed folders with the keys and the mouse, three levels deep, selected everything, renamed
a file on the third level and dragged a folder into one further down and back with `Ctrl+Z`. That found one fault, now
fixed: the tree had `Ctrl+Shift+7`, which on a German keyboard types `Ctrl+/` and opened the sheet of all
keys. It has `Ctrl+Shift+8` now.

Not checked yet:

- The tree in Arabic, which runs from right to left.
- The tree with a screen reader.

## 3. On purpose

- Which folders were open is remembered until GFiles is closed.
- Up to 32 open folders are watched. Those beyond that are read again when you refresh.

## 4. Known gaps

- A search shows its results as a plain list. The tree is back when the search ends.
- The tree isn't grouped.
