# Stage 0 findings

Stage 0 asked whether the engine and its views can carry the planned look. It made a spike app (`crates/fg-app`), Fluent
colors on the engine's tokens (`crates/fg-theme`), two patches to the taken-over crates (`docs/glint-patches.md`), a
measurement (`scripts/compare.ps1`) and the list of actions (`docs/feature-parity.md`). It was built on the engine's
`main` at `63828060` (v0.26.0 plus 20 commits) and measured on one PC.

## 1. Can the file list live outside glint-ui?

Yes. `fg-app` depends on `glint-views`, `glint-explorer`, `glint-kit` and `glint-core`, not on `glint-ui`, and its
shell builds the details list with `FileList::new(0, window, cx)` (`crates/fg-app/src/shell.rs`). The five headless
tests in `crates/fg-app/src/tests.rs` show rows, a folder that can't be read (the list's own "Can't open this folder"
alert), a path of more than 260 characters with Arabic names, and a mirrored layout. By hand it lists
`C:\Windows\System32` (5,373 items). `FileGrid::new` and `ColumnsView::new` take the same arguments
(`file_grid/mod.rs:329`, `columns_view/mod.rs:176`); they were not tried.

What was missing, and had to be written in fg-app, is the start around the views: the service start order
(`glint-ui/src/lib.rs`), opening the window hidden and showing it after the first folder or 120 ms
(`glint-ui/src/startup.rs:262`), and the window handle for that. It took about 150 lines (`crates/fg-app/src/app.rs`)
modeled on those, and no patch. Left out on purpose in stage 0: single instance (`launch::begin`), saved state
(`persistence::init`), tray, updater, jump list.

Two things that are not visible in the code:

- **The engine's identity is fixed in code, in more places than the data folder.** Without patch 1, fg-app would have
  written into `%APPDATA%\com.shado.shadui-ripgrep`, the folder of an installed Glint, and handed its folders to that
  app if it was running. With the patch, a run left that folder untouched (newest file times unchanged) and wrote only
  `%LOCALAPPDATA%\dev.musiker15.files-glint\startup.json`. The final review found the rest: the `%TEMP%\Glint`
  folder, which is swept at every start (what was extracted from archives and handed to other programs), and the app
  name that the registry verbs ("Open in Glint") and saved credentials are keyed by. Patch 3 names all of these after
  the instance too. Left as they are, because fg-app doesn't reach them yet: the tray's Run value, the message
  window classes, and the instant search service's pipe, which the two apps share on purpose.
- **The app's exe is also its own worker process** (`glint_core::worker()`). Any app that embeds the engine has to
  answer that at the top of `main`, as `crates/fg-app/src/main.rs` does.

- **Not explained yet:** the very first launch of the debug build closed by itself after a few seconds with exit
  code 0. The second stayed up. It hasn't happened since, but nobody looked for the cause.

## 2. What the look needs that the tokens can't say

The colors fit: `fg-theme` sets 17 of the engine's tokens from WinUI's resources and leaves the accent, the loading
sweep, status colors and code colors as they are (`crates/fg-theme/src/lib.rs`). The rest of the look is made of
constants in the engine's crates. The targets are the values of Files v4.4:

| What | Where in the engine | Target | Patch it takes |
|---|---|---|---|
| Row height | `glint-views/src/components/file_list/cells.rs:38`, `ROW_HEIGHT = 2rem` (32 px), one size | five sizes, 28 to 48 px, 36 by default (`Helpers/Layout/LayoutSizeKindHelper.cs:59`) | a row height the view reads from a setting, about 30 lines in glint-views |
| Corner radii | `glint-kit/src/theme/size.rs:13-24` (4, 6, 8, 12, sheet 10, row 6 px) | WinUI's `ControlCornerRadius` 4 px, `OverlayCornerRadius` 8 px | small: make the `size` constants a struct the hook can also set, about 40 lines |
| Text sizes | `glint-kit/src/theme/size.rs:7-11` (11, 12, 14 px in rems) | 12 and 14 px (Fluent's Caption and Body) | same struct |
| Selection pill at the row's start edge | none: selection is marked with a fill only | the accent pill of WinUI's `ListViewItem` | a row decoration in `file_list/cells.rs`, about 30 lines, behind a setting |
| Hover and selected fills | tokens `accent`, `selected` | `SubtleFillColorSecondary` for both, so without the pill a selected row looks hovered | comes with the pill |

So the colors need no further patch. The shapes need one more patch to glint-kit (sizes through the same hook) and
two to glint-views (row height, the pill). All are small enough to offer upstream.

## 3. Mica and tabs in the title bar

Both look possible with what the engine has. `TitleBar::new()` takes children, and fg-app puts its tab strip there: the
tab and the window's buttons are drawn side by side (seen by hand). Dragging the window by the strip and the
buttons themselves were not tried. Mica is set up by the engine already (`Backdrop::Mica` is the
default, `glint-model/src/store/settings.rs:580`, and `theme::window_background` asks for it). The spike painted it
over: its root fills `tokens.chrome` even when `theme::chrome_clear` says the material should show. That is a
one-line fix in `shell.rs`, made after the measurement (section 4 measured the opaque shell). Whether Mica now shows
was not checked on screen yet. Nothing has to change in the vendored GPUI for either.

## 4. Speed

The baseline is Glint, the app the engine comes from. Measured with `scripts/compare.ps1 -Runs 10` on one PC (Windows
11, display at 100 %), both apps built with the `profiling` profile, each with a profile of its own, light theme,
English, launched one after the other and never at once. Start: `C:\Windows\System32`, from process creation to the
first folder painted. Window: a folder of 100,000 empty files, the baseline's measured run against fg-app's
`--bench-scroll`, which share the steps `open` (the folder opened five times and left) and `scroll` (120 notches of
the wheel down, 60 up). Medians of the 10 runs' medians and p95s, in ms; frame figures are per frame.

| Measure | Baseline median | Baseline p95 | fg-app median | fg-app p95 | fg-app off by |
|---|---|---|---|---|---|
| Start, first measured run | 296.6 | | 284.3 | | −4.1 % |
| Start, warm (9 runs) | 289.1 | 306.7 | 264.1 | 285.4 | −8.6 % |
| open: draw | 3.08 | 4.31 | 1.87 | 2.48 | −39.4 % |
| open: input to frame | 4.68 | 4.88 | 4.74 | 4.94 | +1.3 % |
| scroll: draw | 3.35 | 4.17 | 1.29 | 1.80 | −61.6 % |
| scroll: input to frame | 5.16 | 5.16 | 3.08 | 3.08 | −40.2 % |
| scroll: present | 1.49 | 2.16 | 3.62 | 3.81 | +143.9 % |

- **Whether goal 2 (at most 10 % slower than the baseline) holds can't be decided yet.** fg-app draws far less (no
  preview pane, a plain sidebar), so its frames are cheaper, and that says nothing about the real shell. The
  measure that counts is this table again once the real shell stands, in stage 1.
- **The start figures above came from unequal windows.** In the start runs fg-app opened at 1240 × 780 while the
  baseline restored 1600 × 1000, and the time between "first folders open" and "first folder painted" is where window
  size counts. fg-app now opens at 1600 × 1000 in start runs too; the re-measured starts are in the next table.
- **`scroll: input to frame` is one frame per run**, the pointer moving onto the list, not scrolling (its report
  counts one item, which is why median and p95 are equal). `open: input to frame` counts different events in the
  two apps. Neither row compares anything yet.
- **Present is more than twice the baseline's**, the one figure that is plainly worse. Letting Mica show through
  (section 3) did not change it: three runs after that fix gave 3.57, 3.68 and 3.74 ms. The cause is open; the
  first thing to compare is the window options against those in `glint-ui/src/workspace/mod.rs:735`.
- **The first measured start is not a cold start.** A real one needs a reboot, which the script can't do. The first
  run of the script gave fg-app no launch before the measured ones, and its first start came out at 1,451 ms against
  the baseline's 499 ms: that was Windows reading and scanning a new exe, not fg-app. Both now get one launch first.

Starts again with both windows at 1600 × 1000, after patch 3 (both apps rebuilt from the same commit), 10 runs each:

| Measure | Baseline median | Baseline p95 | fg-app median | fg-app p95 | fg-app off by |
|---|---|---|---|---|---|
| Start, first measured run | 466.5 | | 271.6 | | −41.8 % |
| Start, warm (9 runs) | 298.5 | 313.6 | 274.6 | 291.9 | −8.0 % |

The warm start barely moved with the window size (−8.6 % before, −8.0 % now), so the start gap is not the window.
It is what fg-app leaves out (single instance, saved state, the tray and the rest of glint-ui's start). A single
first run, as the baseline's 466 ms here shows, is too noisy to read anything from.

- Raw numbers: the per-run frame reports in `%TEMP%\fg-bench\runs\window-*.json`. The start times are kept only
  as the table in `compare.json`.

## 5. Actions

`docs/feature-parity.md` has one row for each of the 150 action classes of Files v4.4 (the estimate of about 175 in
the plan counted abstract base classes and interfaces too). Found in the engine by name and menu label: **74 present,
25 partial, 51 missing**. Missing are mostly whole areas: Git (6), compact overlay (3), formatting drives (3),
Storage Sense (3), installing certificates, fonts and drivers (3), Start menu pins (2), lock screen and slideshow
backgrounds, and the toggles for the toolbar, the sidebar, file extensions and dot files. Nothing in the table was
tried in the app yet.

## 6. What this means for stage 1

- **Keep the engine's list.** It embeds without patches, and the engine's speed comes from it. The grid and the columns
  view take the same arguments but were not tried yet: that is the first thing to do in stage 1.
- **Patches for stage 1:** sizes through the token hook (glint-kit, about 40 lines), the row height and the
  selection pill (glint-views, about 30 lines each). Patches 1 to 3 stay. All of them go upstream as offers.
- **Build in fg-app:** the real shell (tabs with the engine's tab model, the Omnibar, toolbar, sidebar, status bar,
  home page), then the importer from Files' settings export (tags, settings), then the missing actions by area,
  Git last.
- **Watch:** the engine's own tests have two flaky spots on this PC that have nothing to do with us. One i18n test
  expects English number formatting on a German Windows, and the `file_dialog` tests drive real Windows dialogs and
  sometimes time out under load.
- **Licenses:** Files ships an MIT and an MPL-2.0 license file. Before any Files code is copied (not just its look),
  find out which one covers it.
