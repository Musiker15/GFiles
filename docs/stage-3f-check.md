# Stage 3f: tabs, panes and windows

| Where | What is new |
|---|---|
| Panes | Up to six in a tab, beside or over each other, each with a seam to move |
| New tabs | Two panes in each, if you want that |
| Tabs | A menu on each, a button for tab actions before them, closing those to the left or right |
| Windows | A tab dragged out of the window gets one of its own. F12 makes a small one that stays in front |
| Taskbar | Back, Forward and Up under the preview, and a list of places |
| Start | The icon in the notification area and later starts no longer wait for the first folder |
| `Win+E` | A helper that opens GFiles while it isn't running, on versions of Windows that need one |
| Import from Files | The two buttons in the title bar, two panes in new tabs |

Glint's crates changed in [patches 79 to 83](glint-patches.md).

## 1. Panes

A pane is only made if every pane gets at least 160 by 140 pixels of the room beside the sidebar and under the toolbars. A window up to 750 pixels wide shows one pane, and the
others come back when it gets wider. With two panes, `Alt+Shift+V` and `Alt+Shift+H` turn them first, as in Files.

## 2. Windows

- A tab that is dragged out is closed here only after its window has started. Escape puts it back. The last tab stays, and
  so does one that would lose something: a search, the settings, or a tab with several panes.
- A window made this way belongs to the first one, like those of `Ctrl+N`. It closes with GFiles, after what it copies is
  done, and its tab doesn't come back at the next start.
- The place of the big window is saved before it shrinks, so a start never begins with the small one. Closed while GFiles
  runs on in the notification area, it comes back big as well.
- "Close all tabs" closes the tabs even if GFiles runs on in the notification area. The next window begins on the home
  page.
- What a later start asks for while the first folder is still being read is done once it is there.

## 3. The helper for `Win+E`

Newer builds of Windows 11 may start File Explorer without reading which program the key belongs to
([more](explorer-integration.md)). GFiles takes the key itself while it runs. The helper is `GFiles.exe --win-e-helper`.
It has no window, waits for the key and starts GFiles. It is off until you switch it on under Settings → Advanced, and it
ends within a few seconds when you switch it off, give `Win+E` back to File Explorer or uninstall GFiles. Given the key
again, GFiles starts it again. `scripts/install.ps1` ends it before an update and starts the new one.

## 4. Checked

Each rule has a test. The helper's registry entries are tested under a key of the test's own.

A review of the whole stage by someone who hadn't written it found twelve things, all fixed. The ones that mattered:

- With the helper on, `scripts/install.ps1` could neither update nor remove GFiles.
- The Recycle Bin and other places moved to a new window opened the home folder there, and a search, the settings and all
  but one of several panes were lost.
- The settings offered the helper only after GFiles had been quit once, and it didn't come back with the key.
- A window that closed with the first one stopped what it was copying, without asking.
- With an interface over 100 %, the small window stuck out of the screen.
- The least size of a pane was measured against the whole window.

On the screen we opened six panes, turned them, moved their edges and closed them, dragged a tab out to a window of its
own, and brought the small window up on two monitors and back. We also looked at the taskbar's list. That found two
faults, both fixed:

- A tab dragged to another monitor was lost. The new window was moved there while it was being made, and ended at once.
- In the taskbar's list, the heading and Windows' own folders were in English, and so were the names of the buttons under
  the preview.

Not checked yet:

- The buttons under the preview. It didn't come up for the tool we checked with.
- The small window with scaling.
- The helper on a PC with an installed copy.

## 5. Where it differs from Files on purpose

- `Ctrl+Alt+Up` and `Ctrl+Alt+Down` go to the pane there instead of switching the small window. F12 does that.
- The small window is 520 by 360 pixels, the least GFiles can be. Files has 400 by 350.
- A tab that comes back at the start is checked when you first show it, not before. A folder on a drive that doesn't
  answer then holds up nothing.
