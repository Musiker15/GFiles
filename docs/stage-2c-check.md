# Stage 2c: the home page, libraries, and settings laid out like those of Files

Stage 2c gave GFiles settings of its own in place of Glint's dialog, and what those settings switch. The code is in
`fg-views` (`settings/`, `home/`, `sidebar/`), `fg-shell` and `fg-import`. Glint's crates changed in
[patches 33 to 37](glint-patches.md).

| Where | What is new |
|---|---|
| Settings | A tab with nine pages, a search over all settings, and a list of every command with its keys |
| Home page | Each widget can be switched off, recent files have a menu and the list can be cleared, up to eight files under each tag |
| Sidebar | A section for Windows' libraries, and each section can be hidden |
| Drives | "Format…" and "Clean up" in a drive's menu and in the command palette |
| Start | Pages of your choice open in tabs |
| Import from Files | Takes over widgets, sections, the status bar and the start pages |

The pages are General, Appearance, Layout, Files and folders, Search, Actions, Tags, Advanced and About. That is the
order of Files, with a page for the search added. A setting takes effect and is saved as soon as it is changed.

## 1. Speed

Measured on December 23, 2026 with `scripts/compare.ps1`, in a folder of 100,000 files:

| Warm start, median of 9 | Glint | GFiles |
|---|---|---|
| Into a folder | 322 ms | 310 ms |
| With five tabs | 328 ms | 313 ms |

GFiles before and after this stage, 20 starts each in turn: 307 ms and 310 ms, which is within what the runs vary by.

The measured run now also opens the settings, goes through all nine pages and closes them, ten times. The private memory
was 428 MB after the first time and 423 MB after the tenth, so the pages don't pile up. A frame of the settings took
3.9 ms to draw (median).

Scrolling isn't measured for this stage. The screen was off during the runs, and Windows then shows too few frames to
compare (16 in place of about 690).

## 2. Checked

The tests press every switch and choose from every list of GFiles' own rows, and compare what is saved. They also go
through all sections of Glint's settings: each one is on exactly one page or on a list that says why it isn't. The
search is tried with the name of every setting, and for each of Glint's rows it finds, the row has to be on the page it
names.

No test clears the real list of recent files, makes a library, or opens Windows' format dialog or its settings.

A review of the whole stage found faults the tests had missed, and all of them are fixed:

- The switches for columns did nothing while each folder has its own view, which is how GFiles starts. They are greyed
  out then and say why.
- "Reset settings" left the widgets, the sections, the bars and the start pages as they were.
- A file that just got a tag was missing under it on the home page until the window was activated again.
- The files under a tag included folders that searches leave out, and could include deleted files.

Not looked at yet, because it takes the screen:

- All pages beside Files v4.4, in dark and light, at 100 % and 150 %, with the keyboard only and with a screen reader.
  Tests cover the names, roles and keys.
- Windows' format dialog and its storage settings, opened from the new menu entries.
- The section "Libraries" with real libraries, and the folder picker for start pages.

## 3. Where it differs from Files on purpose

- There is a page "Search" for instant search and quick search, which Files doesn't have. "Dev Tools" comes with Git in
  stage 3.
- What GFiles can't do yet isn't in its settings. There is no switch without an effect.
- The larger parts, such as the wallpaper, the tags, instant search and the tools, keep the inner layout they have in
  Glint, in the colors of Files.
- Clearing the recent files asks first. Files clears them at once. The files themselves stay in both.
- The tags are on the home page from the start. In Files they have to be switched on.
- After a restart, the tab with the settings comes back as the home page.
- "Reset settings" is under Advanced, with everything else that acts on the settings as a whole.

## 4. Known gaps

- Keys can be looked up under Actions, but not changed. That comes in stage 3.
- Settings that change how lists, clicks and menus behave are left for [stage 2d](roadmap.md#stages), such as file
  extensions or opening with a single click.
- The exported settings file doesn't have what the home page and the sidebar show, the bars, the row height and the
  start pages. The page says so.
- Default columns can be chosen only while all folders share one layout.
- The files under a tag need instant search. Without it the home page shows the tags alone, with a link to the setting.
- If the only widgets switched on have nothing to show, the home page is empty. A right-click brings the others back.
- A library renamed in GFiles keeps its old name in the sidebar until the window is activated again.
- A click on a library opens its default folder, or its first one. All of its folders in one list come in stage 3.
- The address bar says "This PC" while the settings are in front.
- In languages other than German, five hints still name a settings page of Glint's, such as "Settings → Find files".
