# Stage 2d: how lists, clicks and menus behave

Stage 2d brought the settings of Files that change how GFiles behaves. The values are in `glint-model` (`habits.rs`),
the switches in `fg-views` (`settings/`), and the import in `fg-import`. Glint's crates changed in
[patches 38 to 49](glint-patches.md). Without an app that sets other habits, Glint behaves as before.

| Where | What is new |
|---|---|
| Lists | Files starting with a dot, protected system files and extensions can be hidden, and selected items have a check box |
| Clicks | One click can open files, folders or both. A double click on empty space goes up a folder. Resting the pointer on an item can select it |
| Tabs | Folders can open in a tab of their own, and a new tab can come to the front |
| Names | GFiles asks before a new name changes the extension |
| Formats | Dates as today and yesterday, relative, as Windows writes them or universal. Sizes as in Windows, binary or decimal |
| Status bar | One number for all items, or files and folders apart |
| Context menu | Nine entries can be switched off |
| Language | As Windows, or one of eight, after a restart that brings the tabs back |
| Import from Files | Takes over all of these but the language |

GFiles starts with the defaults of Files, except for dates and sizes, which stay as they were.

## 1. Speed

Measured on December 23, 2026 with `scripts/compare.ps1`:

| Warm start, median of 9 | Glint | GFiles |
|---|---|---|
| Into a folder | 331 ms | 311 ms |
| With the info pane | 331 ms | 327 ms |
| With five tabs | 323 ms | 332 ms |

GFiles before and after this stage, 20 starts each in turn: 308 ms and 306 ms, which is within what the runs vary by. The
private memory was 430 MB after going through all pages of the settings once and 404 MB after the tenth time.

Scrolling with and without check boxes isn't measured yet, because it takes the screen. A test counts how
often the list is drawn while the pointer moves from a name to its check box: as often as without check boxes.

## 2. Checked

Each rule has a test, and for the rules that decide what is shown, opened, moved or saved, the rule was broken on purpose
to see its test fail.

A review of the whole stage found two faults the tests had missed. Both are fixed:

- Resting on an item didn't select it when the pointer came from the row above.
- The command palette moved, copied and tagged selected items that a switch had hidden in the meantime. Glint has this
  too, with "Show hidden items".

One more came from the test run on GitHub, in the properties window of [stage 2b](stage-2b-check.md): when a title and
the permissions of a file were saved together, GFiles could take its own writing for that of another program and refuse
the permissions.

Not looked at yet, because it takes the screen:

- The check boxes, the settings and the question about extensions beside Files v4.4, in dark and light, at 100 % and
  150 %, and with a screen reader.
- The restart for another language, with the real app. The tests cover each step of it.

## 3. Where it differs from Files on purpose

- One click opens files or folders whatever is clicked with. Files tells a finger from a mouse, GFiles can't.
- The rename box always has the whole name, and so has the tooltip, also with extensions hidden.
- Searches find files that start with a dot only while hidden items are shown. Otherwise every search would go through
  folders such as `AppData`.
- Files' first date format is called "Application" there. Here it is "Relative".
- The context menu settings leave out what GFiles' menu doesn't have yet: a folder with the selection, a shortcut, and
  pinning to Start. They come in stage 3.

## 4. Known gaps

- What a switch hides stays selected and is selected again once it shows. Nothing acts on it, but the status bar still
  counts it.
- F2 does nothing you can see if the focused item is hidden.
- With one click for folders, a third fast click acts in the folder the first one opened.
- "Open in new tab" stays in the menu of a library in the sidebar when it is switched off.
- The columns view has no check boxes.
- A screen reader reads the check boxes, but may not offer to press them. Ctrl+Space ticks and unticks the
  focused item.
- A deep comparison of two folders can name a file that the lists leave out.
- If another program changes the permissions of a file in the moment GFiles saves its other properties, those changes
  are lost.
