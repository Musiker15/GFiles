# Stage 1c: standing in for File Explorer

Stage 1c brought one running GFiles that every later start goes to, tabs and the window that come back, the
notification area, `Win+E` and folders, and an install script. The code is in `fg-shell` and `fg-app`; what changed in
Glint's own crates is listed in [glint-patches.md](glint-patches.md), rows 15 to 20. What the switches write to the
registry is in [explorer-integration.md](explorer-integration.md).

## 1. Speed against Glint

Measured on 22 December 2026 with `scripts/compare.ps1`, as in [stage 1b](stage-1b-check.md): the same PC, both apps
with the `profiling` profile, both windows the same size, light theme, English. Start is `C:\Windows\System32`, 10
starts per app. New is the start with tabs: both bring back the same five, the second one split between two folders.
Times in ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 308.6 | | 285.4 | | −7.5 % |
| Start, warm (9 runs) | 297.4 | 313.9 | 276.0 | 285.4 | −7.2 % |
| Start, warm, GFiles with its info pane | 297.4 | 313.9 | 279.4 | 304.2 | −6.1 % |
| Start, warm, five tabs | 291.8 | 306.7 | 280.2 | 287.3 | −4.0 % |

- **Goal 2 holds** (at most 10 % slower than Glint) for every start. Bringing five tabs back costs GFiles about 4 ms.
- **Drawing was measured with [stage 1d](stage-1d-check.md#1-speed-against-glint)**, where it holds the goal as well.
  During this stage's run the screen had gone off by itself. Windows then shows a few frames only, 61 of Glint's and 16
  of ours where both draw about 690 with the screen on, and the times of such frames can't be compared. The script
  refuses these runs now.
- What was seen that night: the build that was measured in stage 1b and today's ran in turn, four times each with the screen
  off. Scrolling took 4.1 to 5.4 ms a frame in the old one and 3.5 to 5.2 ms in the new one, so this stage didn't make
  it slower.
- The starts were measured with the screen off as well, for both apps.

## 2. Looked at in GFiles

GFiles.exe on Windows 11 in German, on 22 December 2026, with test profiles of its own. Clicks were sent to the window
by a script.

- Five saved tabs come back, the second one split in two, in the light and the dark theme.
- The window comes back in its place and size. Closing it hides it, a plain second start shows it again with its tabs,
  and a second start with a folder opens that folder in a new tab.
- A start for the notification area shows no window. The folder asked for next does.
- The settings, with their Overview, Windows and About pages. They have the name GFiles.
- A profile of an earlier version runs on in the background from now on, once, and that can be turned off again.
- The install script with the release build: installed into a test folder, the Start menu entry checked, uninstalled.
  Installing over it, while it runs and beside foreign files was tried with a stand-in for GFiles.

Three things turned up and are fixed. The About page of the settings had been empty since stage 1a, because Glint keeps
it in its own app. Its thanks to Glint then named GFiles, as every text with Glint's name does. And a count of failed
starts was cleared before the first frame was drawn, so a folder that crashes GFiles would have done so every time.
A review of the code found the last one and four more, fixed with a test each.

Not looked at yet: `Win+E`, folders and starting with Windows in an installed GFiles, the menu of the tray icon, a
window kept on a second screen, and closing while files are being copied. Tests cover the last one.

## 3. Where it differs from Files on purpose

- Closing the window hides it and GFiles runs on, also from the last tab's cross. A switch in the settings turns that
  off.
- Every window opened with Ctrl+N is a process of its own, because Glint's engine keeps one explorer per process. These
  windows end with the first one, and their tabs aren't kept.
- After two starts that failed, the third opens the home page. The tabs of before are kept in a copy beside
  `state.json`.
- A narrow window shows the pane with the keyboard, and the other one comes back once there is room.
- Only an installed GFiles can start with Windows, and only an installed one says in a notification that it runs on.

## 4. Known gaps

- On Windows builds that don't read the registry entry for `Win+E`, the key opens GFiles only while it runs. The
  settings say so and offer to keep it running. If another app takes the key meanwhile, GFiles lets go of it only when
  it is started again.
- Of the tabs that come back, only the one in front is checked at the start. If its folder is gone, a notice says so and
  the tab is kept at the nearest folder there is.
- Until the first folder has answered, a second start waits, and there is no tray icon.
- A window started in the notification area isn't maximized when a plain second start brings it up, even if it was
  before.
- "Close all tabs" hides the window and leaves the tabs open while GFiles runs on.
- Installing to a second folder with `-Target` moves the one Start menu entry there. Uninstalling a second copy also
  clears the notification identity of the first.
- A copy that isn't installed says the switches need GFiles' setup program or Scoop. It means the install script.
- The About page speaks of updates, but there is no updater yet.
- Glint's tiles of more than two folders in a tab are limited to two here until stage 3.
- Still open from [stage 1b](stage-1b-check.md#4-known-gaps): the missing layouts, a tab can't be dragged out into a
  window of its own, hop mode doesn't mark the home page or the toolbars, and Settings and F1 come from Glint.
