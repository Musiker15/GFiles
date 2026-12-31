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
