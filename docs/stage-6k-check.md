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
