# Stage 1a: the window and the home page

Stage 1a replaced Glint's window (`glint-ui`) with one laid out like Files v4.4: tabs in the title bar, the
navigation toolbar, the command bar, the sidebar tree, the home page and the status line. The code is in `fg-theme`,
`fg-views`, `fg-shell` and `fg-app`; what changed in Glint's own crates is listed in
[glint-patches.md](glint-patches.md).

## 1. Speed against Glint

Measured on 21 December 2026 with `scripts/compare.ps1 -Runs 10`, as in [stage 0](stage-0-findings.md): the same PC,
both apps with the `profiling` profile, both windows the same size, light theme, English. Start is
`C:\Windows\System32`, 10 starts per app. The window figures come from a folder of 100,000 empty files, 10 runs of
GFiles and 3 of Glint, whose run takes almost two minutes. Times in ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 470.4 | | 275.4 | | −41.5 % |
| Start, warm (9 runs) | 277.0 | 348.4 | 262.8 | 286.8 | −5.1 % |
| open: draw | 2.62 | 3.39 | 2.15 | 3.39 | −18.1 % |
| scroll: draw | 2.73 | 3.37 | 2.20 | 2.71 | −19.7 % |
| scroll: input to frame | 2.91 | 2.91 | 6.35 | 6.35 | +118.4 % |
| scroll: present | 2.13 | 2.34 | 2.70 | 2.84 | +27.1 % |

- **Goal 2 holds** (at most 10 % slower than Glint) for the warm start and for drawing, now with the whole window.
- GFiles still leaves things out that Glint has (the preview pane, the tray), so part of the lead will go.
- `present` is still slower than Glint's, by 27 % instead of stage 0's 144 %. The cause is open.
- `scroll: input to frame` is one frame per run, the pointer moving onto the list. It says little about scrolling.
- The run was made on commit `7b0543db`, before the fixes from the final review and the rename. Those took work out of
  each frame (the status line) and were not measured again.

## 2. Looked at in the app

GFiles.exe (`profiling` profile) on Windows 11 in German, on 21 December 2026, with test profiles and a test folder:

- The home page in the light theme and the details list in the dark one look as planned. They were not laid over
  screenshots of Files at the same size.
- The icon shows in the taskbar, the version info says GFiles.
- A second start opens a window of its own that keeps nothing. Settings there says that it opens in the first window.
- Copy, paste, delete to the Recycle Bin and Ctrl+Z work on real files.
- The copy queue shows up at the bottom with its progress when it is switched on. Notices cover part of it for a few
  seconds; both sit where Glint puts them.
- Closing the window during a 10 GB copy asks first. Cancel keeps it open and the copy goes on.

**Mica couldn't be judged.** Transparency effects are switched off in Windows on this PC, and Windows then draws a
plain colour in place of Mica.

## 3. Where it differs from Files on purpose

- The home page is called "Home page" in English. Glint's catalog already uses "Home" for the user's folder.
- The toolbar has no Shelf button (stage 3) and no Status Center button (stage 1b). The copy queue opens by itself.
- The tab strip has no tab actions button.
- The tags part of the home page shows Glint's labels as chips. The files under each tag come with stage 2.
- A new window is a process of its own. The window opened first keeps the settings and the session, the others read
  them and write nothing, so Settings opens in the first one only. That stays: Glint's engine keeps one explorer per process
  ([stage 1c](stage-1c-check.md)).
- The sidebar's width lasts until the app is closed (saved in stage 1c).
- A folder in the sidebar shows at most 500 subfolders. The rest are reached through the page.

## 4. Known gaps

- Reads of a drive that never answers pile up: each new try waits next to the old ones.
- An open folder in the sidebar isn't read again when its subfolders change.
- The strip that resizes the sidebar has no role for screen readers and can't be moved with the keyboard.
- Settings and F1 come from Glint. They say "Glint" and show things this window doesn't have yet. The switch for the
  instant search service there controls the same Windows service as an installed Glint.
- After a search by tag, Escape in the sidebar doesn't leave the results.
- The labels aren't handed to Glint's core, so a search inside it doesn't know them.
- Missing until stage 1b: grid and columns views, two panes, context menus, drops from other apps.
