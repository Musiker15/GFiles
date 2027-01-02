# Stage 7a: lists

## 1. Moving columns

- Drag a column's header to put it somewhere else. A line shows where it lands. This worked before.
- New are **Move left** and **Move right** in the menu of a header. With a column that is scrolled out of sight or left out next
  to it, the column goes past that one too.
- The name stays the first column.
- The menu of the header can be used with the keyboard. The list behind it took the keys until now.

To look at by hand:

- [ ] Right-click **Type**, press `Enter` on **Move left**. The column moves and no file opens.
- [ ] Drag a header to both ends of the list.
- [ ] The same in Arabic or Hebrew, where the list begins on the right.

## 2. Scrolling sideways

- **Settings → Layout → Keep all columns**. It is off at first, and a narrow list leaves columns out as before.
- Switched on, the columns that don't fit scroll past the names: with `Shift` and the wheel, a swipe on the touchpad, `←` and
  `→`, or the bar at the foot of the list. In the **Tree** layout the arrow keys open and close folders, so it is `Ctrl` with
  the arrow keys there.
- The names stay in place and have a width of their own, which can be dragged.
- A column that is dragged to the edge has the others scroll along.
- The middle list of the **Columns** view never scrolls sideways.

To look at by hand:

- [ ] Ten columns in a small window, scrolled with each of the four ways.
- [ ] Rename a file, select with a drag over empty space and open a menu while the list is scrolled.
- [ ] Two panes side by side, each scrolled on its own.
- [ ] The smallest and the largest text size of Windows.

## 3. Size on disk

- A column of GFiles' own, next to **Size**. It is in the menu of the header under **More columns…**, and in every folder, in
  searches and in tabs with files from several folders.
- The list can be sorted and grouped by it. The first click puts the biggest first.
- Files say it at once. Folders are gone through, two at a time, and say "…" until then. They come last in the order
  meanwhile.
- A folder that is renamed, moved or deleted while it is measured is left at once, and so is a drive that is ejected. Windows
  would refuse otherwise.
- A folder stops being measured when nobody sees it any more. Those on screen now come before those you scrolled past. What was measured is kept while GFiles runs. It is
  measured again when something in the folder itself changed, when you come back to the folder it is in, and with `F5`.
- A folder in which something changes all the time rests for ten times as long as measuring it took, a minute at most.
- Links and folders on other computers say nothing.
- A file with several names in a folder is counted there once. The properties window does the same now, so both say the same.
- A tiny file says 0 bytes, as in Windows' own properties. NTFS keeps it in its table of files.

To look at by hand:

- [ ] Compare a few files and a big folder with Windows' properties.
- [ ] `C:\Windows`, where many files have several names. Windows counts each name, so its number is higher.
- [ ] Sort a folder with many folders by it while they are still measured.
- [ ] Rename and delete a big folder while its row says "…", and eject a USB stick while it is measured.
- [ ] Pull a USB stick out while it is measured.

## 4. Known gaps

- Something that changes deep inside a folder isn't noticed until you open the list again or press `F5`.
- What can't be read isn't in a folder's size, and the column doesn't say so. The properties window does.
- The grid and the disk usage map don't have the size on disk.
