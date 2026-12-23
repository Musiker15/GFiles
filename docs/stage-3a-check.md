# Stage 3a: the layouts

Stage 3a brought the six layouts of Files, with groups and sizes. Where the tiles lie is worked out in `glint-model`
(`tiles.rs`), and the list and the cards are drawn by the grid of `glint-views` (`file_grid/`). Glint's crates changed in
[patches 50 to 60](glint-patches.md). Without an app that offers every layout, Glint behaves as before.

| Where | What is new |
|---|---|
| Layouts | List, Cards and Adaptive, beside Details, Grid and Columns |
| Groups | In every layout but the columns. A click on a group's title selects what is in it |
| Sizes | Five for the rows and the list, four for the cards, seven for the grid, with `Ctrl+=`, `Ctrl+-` and `Ctrl+0` |
| Settings | The layout that folders open in, and default columns that can be chosen at any time |
| Tags | A tag's symbol and its name behind the name of the item |
| Import from Files | Takes over the default layout and the sizes |

A folder opens in the Adaptive layout until you choose another one, as in Files.

## 1. Speed

Measured on December 23, 2026 with `scripts/compare.ps1`:

| Warm start, median of 9 | Glint | GFiles |
|---|---|---|
| Into a folder | 353 ms | 333 ms |
| With the info pane | 353 ms | 330 ms |
| With five tabs | 344 ms | 340 ms |

GFiles before and after this stage, 15 starts each in turn: 330 ms and 333 ms, which is within what the runs vary by.

Scrolling through 100,000 files, the time to draw a frame. The median of four runs' medians, both versions in turn:

| | Before this stage | After |
|---|---|---|
| Details | 2.5 ms | 2.5 ms |
| Grid | 3.3 ms | 3.2 ms |
| Resizing the grid | 2.7 ms | 2.7 ms |
| List | new | 4.7 ms |
| Cards | new | 3.1 ms |

The slowest frame of the list took 8.6 ms, that of the cards 6.3 ms. In one run of the four everything was slower, the
details by a millisecond. Three runs before that varied by as much in both versions, on a PC that was busy with other
things. Tests check that only the tiles in view are built, however many there are.

## 2. Checked

Each rule has a test, and for the rules that decide what is shown, selected, opened or saved, the rule was broken on
purpose to see its test fail.

A review of the whole stage found three faults the tests had missed. All are fixed:

- F2 on an item that was scrolled out of sight opened the box for the new name where nobody could see it. Glint has this
  too.
- Going from the grid to the list or the cards jumped back to the start of the folder.
- In the list, the title of a group wider than the window scrolled away, and a click on the empty strip it left selected
  the whole group and jumped to its start.

On the screen we looked at the layouts with groups, sizes, labels, renaming and the arrow keys, in dark and light, and at
150 % also mirrored in Arabic. That found one fault, now fixed: in Arabic the headings and check boxes of the layout menu
stood on the left. The check boxes of the properties window and of the import had the same fault.

Not checked yet:

- The layouts beside a running Files v4.4. They were built from its source code.
- `Ctrl` and the plus key pressed by hand on a German keyboard. The tool we checked with can't press that key. `Ctrl+-`
  works.
- The check boxes with a screen reader.

## 3. Where it differs from Files on purpose

- A folder counts as one of pictures, videos or music from five files on, when at least 60 % are of that kind. Files also
  counts folders and takes two pictures seriously.
- The grid has seven sizes, Files has twelve.
- Details and columns share one row height.
- The list shows tags by symbol and name, Files shows a colored dot.
- The mouse wheel with `Ctrl` resizes only the grid. The list and the cards have the keys and the menu.
- A click on a group's title selects the group.

## 4. Known gaps

- Tiles don't glide to their new places while they are in groups.
- At 150 % in a small window, the last names in the strip "Sort by" are cut off. The sort menu in the command bar has them
  all.
- In a pane that has only shown the details so far, the very first frame of the list has a single row of names.
- With the same folder in both panes, choosing Adaptive in one of them changes the other as well.
