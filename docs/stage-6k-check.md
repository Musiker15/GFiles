# Stage 6k: from a look at other file managers

What is in Glint's crates is in [the patches](glint-patches.md): from 230 the fixes from Glint 1.2, from 234 what is new.

## 1. Menus and tabs

- **The path.** A right click on a part of it opens that folder's menu. With two panes the address bar shows the path of the
  pane you are in, so there is no second path to click on.
- **Windows' own menu** for the empty space in a folder and for folders in the sidebar. Folders on phones, in archives and on
  a server's list of shares have none.
- **New tabs** open the home page, the same folder or another one. GFiles' This PC is its home page, so it isn't offered as a
  place of its own. If the folder you picked is gone, the home page opens.
- **A second click on a name** renames. It waits for the time that Windows takes for a double click. A key, another press,
  scrolling or another window in between calls it off, and a click that only brings GFiles to the front doesn't count. Where
  resting on an item selects it, a click never renames, because each one finds the item selected already.
- **Ctrl+Tab by use.** The order changes when `Ctrl` is let go.

To look at by hand:

- [ ] Right click on a part of the path, and on empty space with `Shift`: **New** there makes a folder that can be named at
      once.
- [ ] Click a selected item's name slowly, in the list and among the tiles. Bring GFiles to the front with a click on that
      name: nothing is renamed. On a touch screen, do that with a finger too.
- [ ] Switch on Ctrl+Tab by use, hold `Ctrl` and press `Tab` three times.

## 2. Archives, and files that a program has open

- **Dropped with the right button**, archives are extracted right there or each to a folder of its own. The rows are missing
  when anything else is among them, and when they are dropped on an archive.
- **To the Recycle Bin after extracting** is off at first. All parts go together, or none. The archive stays when something in
  it was left out, when the bin can't take it, when a program has it open and when a tab shows what is in it. "Left out" is
  also what an archive has but Windows can't: a second name that differs only in case, a device in a tar, or the missing end
  of a RAR. A tab in another GFiles window isn't noticed.
- **A program that has a file open** is found by Windows' Restart Manager before the file is deleted, moved or renamed. That
  has 300 milliseconds. If Windows takes longer the operation starts as before and says itself what stops it. Files on phones,
  servers and network drives aren't looked up. Windows names every program that has the file open, not which of them is in
  the way.
- **Closing** posts to the program's windows what the X on them does. Before that, and before it is ended by force, GFiles
  checks that it is still the same program and not another one with its number.

To look at by hand:

- [ ] Open a document in Word, type something, and delete the file in GFiles: **Close program…**, answer Word's question,
      and the file goes.
- [ ] The same with **Cancel** in Word: after ten seconds GFiles offers to end it by force. Leave the dialog: nothing happened.
- [ ] **Who has it open?** for a folder with an open document in it. For a folder that only a terminal is in, Windows names
      nobody, and the dialog says that this can be.
- [ ] The same for a file that a program without a window has open: ending it by force is offered with its warning, and the
      button works only after a moment.
- [ ] Drag a zip and a split archive with the right button into another folder.
- [ ] Switch on the Recycle Bin for extracted archives, extract one, and press `Ctrl+Z` twice.

## 3. Desktops, dialogs, the sidebar and the settings

- **Virtual desktops.** This is for folders that another program, a shortcut or `Win+E` opens. Windows is asked which desktop
  is in front only by whether GFiles' windows are on it, which is all it tells a program. A window that is on every desktop
  counts as here. If Windows doesn't answer, the first window gets the folder as before. With the first window in the tray, a
  window on this desktop gets the folder, and without one the first comes out of the tray here. Starting GFiles again without
  a folder still brings the first window forward, wherever it is.
- **Ctrl+G** is held only while an Open or Save dialog is in front, so programs keep the key otherwise. It goes to the folder
  last in front in GFiles, whose window may be hidden in the tray. A dialog of a program that runs as administrator can't be
  reached. `Ctrl+Alt+G`, which was there before, works beside `Ctrl+G`, but not beside other keys, and not on a keyboard that
  types a character with it.
- **Groups of pinned folders** are GFiles' own. A folder is in one group at most, and one that is unpinned in GFiles leaves it. A
  group without folders is gone. When a folder is moved or renamed in GFiles, its group keeps it. A folder that is unpinned
  in File Explorer isn't shown in its group, and comes back there when it is pinned again. A group that only has such folders
  isn't shown, and gives its name away when another one is to have it. Every window has the same groups: a further one tells
  the first, which keeps them.
- **Changed settings** compares each setting with the one of a first start. Its text for a report says "one of my own" where a
  path, a name or something typed would be.

To look at by hand:

- [ ] Open a second virtual desktop and a folder there from another program, or with `Win+E`: a new window comes, and Windows
      stays on that desktop. Once more: it gets a tab in that window.
- [ ] In Notepad, Word and a browser, choose Save as, type a name and press `Ctrl+G`. Then close GFiles to the tray and do it
      again.
- [ ] `Ctrl+G` still does what it did in programs without a dialog open.
- [ ] Make a group of three pinned folders, fold it, open all in tabs, and look at the same pins in File Explorer.
- [ ] Change that group in a second window, close that window, and look at the first. Rename one of the pinned folders in
      GFiles and look whether it is still pinned and in its group.
- [ ] Change a few settings and reset one of them on the new page. Copy the text and look that nothing of yours is in it.

## 4. More previews

- **AVIF** is read by a crate of its own ([heifer](https://crates.io/crates/heifer)), built without what reads HEVC. HEIC still
  needs Microsoft's extension. Where Windows has a codec for AVIF its thumbnails are used, but not for pictures with more than
  8 bits to a color or see-through ones, which it gets wrong.
- **Sound by FFmpeg.** It decodes while the video plays, and jumps with it. Without FFmpeg the preview says that Windows can't
  play the sound, and has the button that installs it.
- **Books** become text with chapters and pictures, as documents do. The first 256 KB of that are shown, which is about a
  novel's first third. A copy protection isn't looked at any further than to see that it is there. A `.prc` that is a Palm
  program is none, and says so.
- **3D models** are read by a process that may use 4 GB of memory and two minutes, and drawn on the processor. While one is
  turned the picture is coarser, and it gets smooth edges when it stands still. A `.gltf` or `.obj` may only name files in its
  own folder or below it. Models packed with Draco or meshopt aren't read, and the preview says which it is. A compiled `.obj`
  is no model and goes to the other views.
- **Not done yet:** a model can only be turned with the mouse, not with the keyboard. A figure with a skeleton is shown as its
  corners stand in the file. A `.gltf` or `.obj` that is still in an archive has nothing beside it: unpack it first.

To look at by hand:

- [ ] Your own models: an STL for the 3D printer, a 3MF with colors, a GLB. Turn, zoom at the pointer, reset.
- [ ] A large one with some hundred thousand triangles: it should follow the mouse.
- [ ] Your own books: an EPUB, a MOBI and an AZW3, and one that was bought at Amazon.
- [ ] An AVIF from the web and one of an iPhone or Android phone, in the preview and among the tiles.
- [ ] A film with AC-3 or DTS sound: play, pause, jump, change the volume. First without FFmpeg, for the hint and its button.
