# Stage 3b: columns, sorting and groups

Stage 3b brought the columns of Files, and sorting and grouping by all of them. What a list can be sorted and grouped
by is in `glint-model` (`columns.rs`, `groups.rs`), and what files say of themselves is read by `glint-core`
(`props.rs`). Glint's crates changed in [patches 61 to 70](glint-patches.md). Without an app that offers every column,
Glint behaves as before.

| Where | What is new |
|---|---|
| Columns | Date created, path, status in the cloud, original location and date deleted, and every property Windows knows, over a thousand |
| Order | A column's head can be dragged to another place |
| Width | A double click on an edge fits the column to what is in it. The menu of the head does it for all of them, and a setting does it each time a folder opens |
| Choosing | "More columns…" in the menu of the head opens a dialog with a search, by the name you read or the one programs use |
| Sorting | By every column, with folders first, files first or both mixed |
| Groups | By name and by every column but the comment. Dates by year, month or day. In either direction |
| Recycle Bin, search | Columns, sorting and groups of their own |
| Import from Files | The layouts of single folders, and the settings for all of this |

## 1. Speed

Measured on December 24, 2026 with `scripts/compare.ps1`:

| Warm start, median of 8 | Glint | GFiles |
|---|---|---|
| Into a folder | 288 ms | 282 ms |
| With the info pane | 288 ms | 282 ms |
| With five tabs | 285 ms | 276 ms |

A start into a folder of 100,000 files took 342 ms against Glint's 313 ms, over six runs that varied a lot. Against
GFiles before this stage, eleven starts each in turn, it is 400 ms now and was 406 ms. Those runs came right after each
other, and all of them were slower.

A search in the catalog of properties, the dialog with all of them and fitting a column look at a fixed number of rows
at most, which tests check with 100,000 files. Scrolling is still to be measured, see below.

## 2. Checked

Each rule has a test. For the rules that decide what is shown, sorted, saved or imported, the rule was broken on
purpose to see its test fail.

A review of the whole stage found five faults the tests had missed. All are fixed:

- Groups by date came from Files the wrong way round, because Files begins with the oldest date and GFiles with the
  newest.
- Fitting a column with long text could make it so wide that it had no room and vanished.
- The layout of a whole drive was taken over, but `D:` was kept instead of `D:\`, so it never showed.
- After a click on a head that was quicker than a frame, the head stayed held and moved with the pointer.
- Sorting the Recycle Bin by the original location, or search results by path, changed the sorting of other folders.

On the screen we dragged a head to another place, searched the dialog for columns and added some, and looked at the menus
for sorting and groups, the columns of the Recycle Bin and the status icons in a OneDrive folder. That found one fault,
now fixed: in the menu of the heads the kind of folder was named in English.

Not checked yet:

- What a double click on an edge does. We tried it on a column that had its best width already.
- Deleted files in the columns of the Recycle Bin. It was empty.
- Scrolling with three and with ten columns, measured.
- The two lists of the dialog with a screen reader.
- An import from a real Files that has layouts of single folders. The registry and the export were built from its source
  code.

## 3. Where it differs from Files on purpose

- A column has one width for all folders.
- Where there isn't room for every column, the last ones go. The list doesn't scroll sideways.
- The name stays the first column.
- Groups by date begin with the newest until you choose another order.
- Files has columns for Git. They come with [stage 3d](roadmap.md#stages).

## 4. Known gaps

- While a property is read for sorting, the list stands by name. It is sorted once everything is read.
- Leaving a slow network folder doesn't stop the files that are being read for the rows in view, up to a hundred. The
  columns of the next folder wait for them.
- An older version of GFiles that finds a column it doesn't know in the settings begins again with the usual columns.
