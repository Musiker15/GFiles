# Stage 6e: views and tabs

The parts in Glint's crates are [patches 179 to 183](glint-patches.md).

## 1. Pinned tabs

**Pin tab** in a tab's menu makes it narrow and moves it to the left. It shows its icon, and its name if you gave it one.

- `Ctrl+W`, `Ctrl+F4`, the middle button and **Close other tabs** leave pinned tabs open. **Close tab** in their own menu
  closes them.
- Pinned tabs are dragged among themselves, the others among themselves. A pinned tab can't be pulled out into another
  window.
- They come back at every start, also when GFiles is set to begin with the home page or with pages of your choice. After
  two starts that failed no tab is opened, pinned ones included, and the window says where they are kept.
- Only the tabs of the window that was closed last are saved, as before. A tab pinned in another one goes with it.
- A workspace brings back the pinned tabs it was saved with.
- `Ctrl+K` has **Pin or unpin the tab**. It has no key of its own, but you can give it one in the settings.

## 2. Names for tabs

**Rename tab…** in the menu, or a double-click on the tab, gives it a name.

- The name stays when the tab goes to another folder. Resting on the tab shows the path.
- An empty name takes it back.
- `Ctrl+Shift+A` finds a tab by its name and by its path.
- A name given in a folder with a password, or with one in the other pane, is not written to disk. It stays when the tab
  goes elsewhere and is gone once the folder is locked.
- A tab that is pulled out into a new window is called by its folder again.

## 3. Sorting by several columns

`Shift`+click on a header in the list sorts by that column too, where the ones before find two items alike.

| `Shift`+click on | What happens |
|---|---|
| A column that isn't used | It becomes the last level, the newest or the biggest first as with a plain click |
| The same one again | It is turned round |
| The same one a third time | It is taken out, and the next one moves up |
| A fourth column | It takes the place of the third |

- The headers show 1, 2 and 3 beside their arrows.
- A click without `Shift` sorts by that column alone. So does choosing another column in the **Sort** menu. Turning the
  order round there keeps the other levels.
- Each folder keeps its levels, or all share them, as with the sort until now.
- Older versions of GFiles read the first level and leave out the others.
- With all levels alike, the names decide.
- Folders stay before the files, or wherever you put them.

## 4. Photos

**Layout → Photos** (`Ctrl+Shift+O`) puts pictures and videos side by side, each in its own shape. It comes from Glint 1.1.

- The rows are filled from edge to edge. Only the last one can end early.
- The shape comes from the file, or from its thumbnail. They are read as the folder is shown, so photos can still move a
  little then. The one you look at stays where it is.
- Folders, and files that have only an icon, are square tiles with their name. Folders and files don't share a row.
- Groups work as in the other layouts, with titles that stay in view and can be closed.
- `Ctrl` and the wheel change the size, which is the same as the grid's. One notch past the smallest is the
  details, and a notch back the photos again.
- **Settings → Layout → Show pictures and videos as photos in the adaptive layout** is off at first. Folders of music stay
  a grid.
- Older versions of GFiles show such a folder as details.

## 5. Still to try

- A folder with a few thousand photos from a camera, on a hard disk and on a network drive.
- Photos that are only online in OneDrive: they are never read for
  their shape, and stand there as square icons until Windows has a thumbnail.

- A window with many pinned tabs on a small screen.
- Pinned tabs with a screen reader: each says "Pinned".
