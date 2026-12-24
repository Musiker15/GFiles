# Stage 1d: taking over from Files

Stage 1d brought the import of tags and settings from Files. The code is in the new crate `fg-import` and in
`fg-shell`; what changed in Glint's own crates is listed in [glint-patches.md](glint-patches.md), rows 21 and 22. What
comes along and what stays behind is in [import-from-files.md](import-from-files.md).

## 1. Speed against Glint

Measured on 22 December 2026 with `scripts/compare.ps1`, as in [stage 1c](stage-1c-check.md): the same PC, both apps
with the `profiling` profile, both windows the same size, light theme, English. Start is `C:\Windows\System32`, 10
starts per app. The window figures come from a folder of 100,000 empty files, 5 runs of GFiles and 3 of Glint. Times in
ms.

| Measure | Glint median | Glint p95 | GFiles median | GFiles p95 | GFiles off by |
|---|---|---|---|---|---|
| Start, first measured run | 293.9 | | 262.5 | | −10.7 % |
| Start, warm (9 runs) | 283.1 | 309.5 | 267.9 | 285.3 | −5.4 % |
| Start, warm, GFiles with its info pane | 283.1 | 309.5 | 268.3 | 328.4 | −5.2 % |
| Start, warm, five tabs | 280.9 | 306.4 | 260.7 | 284.9 | −7.2 % |
| open: draw | 2.78 | 3.75 | 2.35 | 3.63 | −15.4 % |
| scroll: draw | 2.78 | 3.64 | 2.37 | 3.16 | −14.7 % |
| scroll: input to frame | 7.18 | 7.18 | 6.50 | 6.50 | −9.5 % |
| scroll: present | 2.09 | 2.31 | 2.52 | 2.70 | +20.6 % |
| change view: draw | 3.39 | 4.93 | 3.11 | 4.67 | −8.5 % |
| grid scroll: draw | 4.21 | 4.99 | 3.89 | 4.73 | −7.8 % |
| grid scroll: present | 0.61 | 1.60 | 0.95 | 2.01 | +53.7 % |
| grid zoom: draw | 3.12 | 4.59 | 2.99 | 4.29 | −4.0 % |

- **Goal 2 holds** (at most 10 % slower than Glint) for every start and for drawing in every view.
- `present` is still slower than Glint's, by 0.3 to 0.4 ms a frame. The cause is open since stage 1a.
- The search for Files at the start isn't in these figures: it is left out while GFiles is measured. It runs in the
  background after the first folder is shown.
- The run was made on commit `faea1c87`. The fixes after it are in the import and its dialog and weren't measured again.

## 2. Looked at in GFiles

GFiles.exe (`profiling` profile) on Windows 11 in German, on 22 December 2026, with test profiles of its own. Clicks
were sent to the window by a script.

- The offer after the first start, and the way over Settings, About.
- The dialog with a real Files v4.4: its tags with their colors, the tagged items, the settings that differ and the
  ones without a counterpart, in the light and the dark theme. Nothing was taken over from it.
- An export made up for the test: read, taken over, and both Undos. The labels were in the sidebar and on the files, a
  click on one found the file that has it as its label and the one that has it as a tag, and the tag Files had written
  was unchanged.
- An item that has another label already, which the dialog now says.

One thing turned up and is fixed with a test: the scrollbar of the dialog lay over the arrows and values at its right
edge and took the clicks there.

A review of the code found two more, fixed with a test each. A tagged file that was moved lost its tag if another file
had its old path by then. And a tag of a file that was gone could have landed on whatever was saved at that path later.

Not looked at yet: taking over into a profile in daily use, a tagged item on a drive that isn't connected, and a PC
where Windows refuses to read Files' list. Tests cover the last two.

## 3. Where it differs from Files on purpose

- Files gives an item any number of tags, all with a color. GFiles has labels with a color, one for each item, and tags
  without one. The first tag becomes the label, the others become tags of the same name.
- Glint's seven color labels stay, and the imported ones come after them.
- An item that is gone from a connected drive gets nothing. If it comes back, importing again brings its tag.
- The label chips on the home page can be pressed and search, as in Files.

## 4. Known gaps

- Settings can be taken back for as long as GFiles runs, since [stage 3j](stage-3j-check.md). After that they have to be changed
  by hand.
- With several editions of Files on a PC, GFiles reads the one used last. The others' settings come through an export.
- Reading Files' list was tried on one PC only. Where it doesn't work, the dialog names the way over an export.
- A GFiles that only ever starts in the notification area makes its offer once it is started with a window.
- A click on a label with a comma in its name finds the items that have it as their label, not those that have it as a
  tag.
- A moved item whose number Files didn't note is left out.
- Not imported yet: layouts of single folders, keyboard shortcuts, the buttons of the toolbar, colors and the
  background image. They belong to stages 2 and 3.
