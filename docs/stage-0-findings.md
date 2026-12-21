# Stage 0 findings

Stage 0 asked whether Glint's engine and views can carry Files' look: a spike app (`crates/fg-app`), Files' Fluent
colors on Glint's tokens (`crates/fg-theme`), two patches to Glint (`docs/glint-patches.md`), a measurement against
Glint (`scripts/compare.ps1`) and the parity table (`docs/feature-parity.md`). Built on Glint `main` at `63828060`
(v0.26.0 plus 20 commits), measured on one PC.

## 1. Can Glint's file list live outside glint-ui?

Yes. `fg-app` depends on `glint-views`, `glint-explorer`, `glint-kit` and `glint-core`, not on `glint-ui`, and its
shell builds the details list with `FileList::new(0, window, cx)` (`crates/fg-app/src/shell.rs`). The five headless
tests in `crates/fg-app/src/tests.rs` show rows, a folder that can't be read (Glint's own "Can't open this folder"
alert), a path of more than 260 characters with Arabic names, and a mirrored layout. By hand it lists
`C:\Windows\System32` (5,373 items). `FileGrid::new` and `ColumnsView::new` take the same arguments
(`file_grid/mod.rs:329`, `columns_view/mod.rs:176`); they were not tried.

What was missing, and had to be written in fg-app, is the start around the views: the service start order
(`glint-ui/src/lib.rs`), opening the window hidden and showing it after the first folder or 120 ms
(`glint-ui/src/startup.rs:262`), and the window handle for that. About 150 lines (`crates/fg-app/src/app.rs`), copied
in spirit, no patch needed. Left out on purpose in stage 0: single instance (`launch::begin`), saved state
(`persistence::init`), tray, updater, jump list.

Two things that are not visible in the code:

- **Glint's data folder is fixed in code.** Without patch 1, fg-app would have written into Glint's
  `%APPDATA%\com.shado.shadui-ripgrep` and handed its folders to a running Glint. With it, a run left Glint's folders
  untouched (newest file times unchanged) and wrote only `%LOCALAPPDATA%\dev.musiker15.files-glint\startup.json`.
- **Glint's exe is also its own worker process** (`glint_core::worker()`). Any app that embeds the engine has to
  answer that at the top of `main`, as `crates/fg-app/src/main.rs` does.

## 2. What Files' look needs that the tokens can't say

The colors fit: `fg-theme` sets 17 of Glint's tokens from WinUI's resources and leaves the accent, the loading sweep,
status colors and code colors to Glint (`crates/fg-theme/src/lib.rs`). Everything else that makes Files look like
Files is a constant in Glint's crates, not a token:

| What | Where in Glint | Files v4.4 | Patch it takes |
|---|---|---|---|
| Row height | `glint-views/src/components/file_list/cells.rs:38`, `ROW_HEIGHT = 2rem` (32 px), one size | five sizes, 28 to 48 px, 36 by default (`Helpers/Layout/LayoutSizeKindHelper.cs:59`) | a row height the view reads from a setting, about 30 lines in glint-views |
| Corner radii | `glint-kit/src/theme/size.rs:13-24` (4, 6, 8, 12, sheet 10, row 6 px) | WinUI's `ControlCornerRadius` 4 px, `OverlayCornerRadius` 8 px | small: make the `size` constants a struct the hook can also set, about 40 lines |
| Text sizes | `glint-kit/src/theme/size.rs:7-11` (11, 12, 14 px in rems) | 12 and 14 px (Fluent's Caption and Body) | same struct |
| Selection pill at the row's start edge | none: Glint marks selection with a fill only | the accent pill of WinUI's `ListViewItem` | a row decoration in `file_list/cells.rs`, about 30 lines, behind a setting |
| Hover and selected fills | tokens `accent`, `selected` | `SubtleFillColorSecondary` for both, so without the pill a selected row looks hovered | comes with the pill |

So the colors need no further patch. The shapes need one more patch to glint-kit (sizes through the same hook) and
two to glint-views (row height, the pill). All are small enough to offer upstream.

## 3. Mica and tabs in the title bar

Both look possible with what Glint has. `TitleBar::new()` takes children, and fg-app puts its tab strip there: the
tab and the window's buttons are drawn side by side (seen by hand). Dragging the window by the strip and the
buttons themselves were not tried. Mica is set up by Glint already (`Backdrop::Mica` is the
default, `glint-model/src/store/settings.rs:580`, and `theme::window_background` asks for it). The spike painted it
over: its root fills `tokens.chrome` even when `theme::chrome_clear` says the material should show. That is a
one-line fix in `shell.rs`, made after the measurement (section 4 measured the opaque shell). Whether Mica now shows
was not checked on screen yet. Nothing has to change in the vendored GPUI for either.

## 4. Speed against Glint

Measured with `scripts/compare.ps1 -Runs 10` on one PC (Windows 11, display at 100 %), both apps built with the
`profiling` profile, each with a profile of its own, light theme, English, launched one after the other and never at
once. Start: `C:\Windows\System32`, from process creation to the first folder painted. Window: a folder of 100,000
empty files, Glint's measured run against fg-app's `--bench-scroll`, which share the steps `open` (the folder opened
five times and left) and `scroll` (120 notches of the wheel down, 60 up). Medians of the 10 runs' medians and p95s,
in ms; frame figures are per frame.

| Measure | Glint median | Glint p95 | fg-app median | fg-app p95 | fg-app off by |
|---|---|---|---|---|---|
| Start, first measured run | 296.6 | | 284.3 | | −4.1 % |
| Start, warm (9 runs) | 289.1 | 306.7 | 264.1 | 285.4 | −8.6 % |
| open: draw | 3.08 | 4.31 | 1.87 | 2.48 | −39.4 % |
| open: input to frame | 4.68 | 4.88 | 4.74 | 4.94 | +1.3 % |
| scroll: draw | 3.35 | 4.17 | 1.29 | 1.80 | −61.6 % |
| scroll: input to frame | 5.16 | 5.16 | 3.08 | 3.08 | −40.2 % |
| scroll: present | 1.49 | 2.16 | 3.62 | 3.81 | +143.9 % |

What it says:

- **Goal 2 (at most 10 % slower than Glint) holds today**, for the start and for the time from input to frame. It
  says little yet: fg-app draws far less than Glint (no preview pane, a plain sidebar), so drawing is cheaper. The
  measure that counts is this table again once the real Files shell stands, in stage 1.
- **Present is more than twice Glint's**, the one figure that is worse. Letting Mica show through (section 3) did not
  change it: three runs after that fix gave 3.57, 3.68 and 3.74 ms. The cause is open; the first thing to compare
  is the window options against Glint's (`glint-ui/src/workspace/mod.rs:735`).
- **The first measured start is not a cold start.** A real one needs a reboot, which the script can't do. The first
  run of the script gave fg-app no launch before the measured ones, and its first start came out at 1,451 ms against
  Glint's 499 ms: that was Windows reading and scanning a new exe, not fg-app. Both now get one launch first.
- Raw numbers: `%TEMP%\fg-bench\runs\compare.json` and the per-run reports next to it.

## 5. Files' actions in Glint

`docs/feature-parity.md` has one row for each of the 150 action classes of Files v4.4 (the estimate of about 175 in
the plan counted abstract base classes and interfaces too). Found in Glint by name and menu label: **74 present,
26 partial, 50 missing**. Missing are mostly whole areas: Git (6), compact overlay (3), formatting drives (3),
Storage Sense (3), installing certificates, fonts and drivers (3), Start menu pins (2), lock screen and slideshow
backgrounds, and the toggles for the toolbar, the sidebar, file extensions and dot files. Nothing in the table was
tried in the app yet.

## 6. What this means for stage 1

- **Keep Glint's list, grid and columns.** They embed without patches, and they are what makes Glint fast.
- **Patches for stage 1:** sizes through the token hook (glint-kit, about 40 lines), the row height and the
  selection pill (glint-views, about 30 lines each). Patches 1 and 2 stay. All of them go upstream as offers.
- **Build in fg-app:** the real Files shell (tabs with Glint's tab model, the Omnibar, toolbar, sidebar, status bar,
  home page), then the importer from Files' settings export (tags, settings), then the missing actions by area,
  Git last.
- **Watch:** Glint's own tests have two flaky spots on this PC that have nothing to do with us. One i18n test expects
  English number formatting on a German Windows, and the `file_dialog` tests drive real Windows dialogs and
  sometimes time out under load.
- **Licenses:** Files ships an MIT and an MPL-2.0 license file. Before any Files code is copied (not just its look),
  find out which one covers it.
