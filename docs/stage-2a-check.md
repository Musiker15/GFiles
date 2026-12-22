# Stage 2a: the properties window

Stage 2a brought a properties window of our own, laid out like the one in Files v4.4. The code is in the new crate
`fg-properties` (reading and writing), in `fg-views` (the pages) and in `fg-shell` (the windows). What changed in
Glint's own crates is listed in [glint-patches.md](glint-patches.md), rows 23 to 29.

`Alt+Enter` and "Properties" in the menus open it. `Alt+Shift+Enter` still opens Windows' dialog, and so does a button
in the window, because security and compatibility come with stage 2b.

| Page | What it shows | What can be changed |
|---|---|---|
| General | Name, type, place, sizes and dates of one or many items, counted in the background; a drive's space | Name, read-only, hidden, compressed, the block on downloaded files |
| Details | What Windows knows about a file, in groups | Whatever Windows can write in that file; clearing it all |
| Hashes | CRC32, MD5 and the SHA family, the ones you pick, all from one pass over the file | |
| Shortcut | Target, arguments, start folder, window, administrator; the address of a web link | All of it |
| Customization | The icons in a file | The icon of a folder or shortcut, also one made from a picture |

Nothing is written before "Save". The two exceptions ask or say so: clearing the details, and converting a picture to an
icon.

## 1. Speed

The properties window is measured inside GFiles' own measured run (`--bench-scroll`), from the key to the frame with
the first page: ten times, 26.5 ms in the middle and 29.8 ms at most. The limit was 150 ms.

The comparison with Glint was made on 22 December 2026 with `scripts/compare.ps1`, as in
[stage 1d](stage-1d-check.md#1-speed-against-glint): 10 starts per app, 5 window runs of GFiles and 3 of Glint in a
folder of 100,000 empty files. Times in ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 308.6 | | 286.4 | | −7.2 % |
| Start, warm (9 runs) | 307.0 | 326.5 | 304.2 | 314.8 | −0.9 % |
| Start, warm, GFiles with its info pane | 307.0 | 326.5 | 299.6 | 318.7 | −2.4 % |
| Start, warm, five tabs | 313.7 | 324.4 | 303.2 | 312.2 | −3.3 % |
| open: draw | 2.94 | 3.74 | 2.83 | 4.01 | −3.7 % |
| scroll: draw | 3.23 | 3.77 | 2.82 | 3.39 | −12.7 % |
| scroll: input to frame | 7.27 | 7.27 | 4.55 | 4.55 | −37.4 % |
| scroll: present | 1.63 | 2.25 | 2.06 | 2.64 | +26.5 % |
| change view: draw | 4.11 | 4.86 | 3.15 | 4.30 | −23.3 % |
| grid scroll: draw | 4.44 | 5.09 | 4.07 | 4.70 | −8.3 % |
| grid scroll: present | 0.38 | 1.67 | 0.79 | 2.00 | +109.3 % |
| grid zoom: draw | 3.51 | 4.50 | 3.05 | 4.24 | −12.9 % |

- GFiles is no more than 10 % behind Glint in any start or in drawing any view, which is the goal.
- `present` is 0.4 ms a frame slower than Glint's. It was 0.3 to 0.4 ms in stage 1d, and the cause is still open.
- The run was made on commit `c4bc280d`. The fixes from section 2 came after it and weren't measured again.

## 2. Looked at in the app

In a test build with a profile of its own, in German, dark and light, at 100 %, with made-up files: a text file, a
downloaded file, a photo, a shortcut, a web link, a folder that was given an icon, eight items at once and a drive.
Tab and Space were tried in the window itself.

Looking at it brought up six faults the tests hadn't found. All are fixed:

- A long path on the details page was cut off until the window was drawn again.
- Names stood a few pixels higher than the values in boxes beside them.
- A path broke after `C:` and left the rest of the line empty.
- Empty checkboxes and radio buttons could hardly be seen on the dark cards.
- Tab went on to controls below the edge of the page, and the page didn't scroll along.
- For several items, the folders among them were missing from the count of folders.

A review of the code found seven more, each fixed with a test:

- Editing a comment of several lines made one line of it.
- After the properties of a file were cleared or saved, the page with the hashes still showed the sums from before, and
  the first page the old size.
- While the sums of a file were made, its details couldn't be edited or saved.
- A folder couldn't be renamed while it was still counted.
- A new title and "Read-only" couldn't be saved together, because the file was protected first.
- Closing the main window could cut "Clear all properties" off in the middle.
- A window that was closed while it saved went away even if something couldn't be saved, and nobody was told.

"Save" also has the accent color now, as in Files, and so has the main button of every other dialog.

Not looked at:

- Files' own window beside it. Its properties can't be opened without taking over the screen. The measures come from
  its source.
- The window at 150 %, with a screen reader, and with a file that is only online. Tests cover the names and roles of
  the controls and the guard for online files.
- The keys that open the window. In the test build it was opened from the menus; `Alt+Enter` has a test.

## 3. Where it differs from Files on purpose

- The sizes, the hashes and the icons are read in the background, and the window is there before them. Files that are
  only online are never downloaded for a page; the page says so instead.
- What can't be saved is named, with the reason, and what was typed stays in its box.
- A window that is closed while it saves finishes saving first, also when GFiles quits.
- Properties of several files: where they differ, the box says "(multiple values)" and stays as it is unless you change
  it. Saving never makes different values the same by accident.
- "Compare file" compares SHA-256 sums. Files takes MD5.
- The start window of a shortcut is chosen with three buttons instead of a list.
- Loading another icon file drops an icon that was chosen but not saved. Files would save the default icon then.
- A folder with an icon of its own shows it in the list and the grid. Glint draws all folders alike, so this is new.
- Labels stand without a colon, as in the rest of GFiles.
- The accent color called "GFiles" is now the green of the logo. It was Glint's pink before.

## 4. Known gaps

- Security, signatures, compatibility, a library's folders and changing an album cover come with stage 2b. Until then the
  button to Windows' dialog leads there.
- The Recycle Bin, phones and other places without a path open Windows' dialog.
- An icon that was set for a folder isn't shown in the sidebar and the columns view, which draw folders their own way.
  Documents, Pictures and the like keep GFiles' own pictures.
- Icon files whose path is longer than 259 characters can't be read, a limit of Windows' function.
- Changing the ending of a name in the window doesn't ask first. `Ctrl+Z` takes it back.
- Windows writes a picture's title as its subject too.
- Rounded sizes have a point in German as well ("6.3 KB"), next to the exact number with German separators
  ("6.402 Bytes"). Glint writes sizes like this everywhere.
- On the details page a long path still breaks after `C:`. It can be copied there, so it must not have break marks in
  it.
