# Development

A guide to the code for people who work on GFiles. [CONTRIBUTING.md](../CONTRIBUTING.md) says how to set up, build and send a change, and which checks every pull request needs.

GFiles is built on Glint: files, search and most views come from its crates, and the window is our own. What works so far is in [features.md](features.md).

## Where things are

The workspace (`Cargo.toml`) has thirty crates. Eighteen are GFiles' own. `crates/fg-app` is `GFiles.exe`: its start and end, its command line and its resources. `crates/fg-shell` is the window: it starts the services, places the views and answers the keys and menus. `crates/fg-views` is the parts it is made of (tab bar, navigation toolbar, command bar, sidebar, home page, settings, properties window), and `crates/fg-theme` is their colors. `crates/fg-properties` reads and changes what the properties window shows, `crates/fg-import` reads the tags and settings of Files, and `crates/fg-actions` has Windows do what Files can have it do with files (shortcuts, installing, running, pictures on the screen, data streams). `crates/fg-git` reads and changes Git repositories with the Git that is installed, and `crates/fg-convert` makes other kinds of files out of pictures, sound, videos and documents. `crates/fg-pdf` combines, splits, shrinks and locks PDFs, in a process of its own. `crates/fg-models` reads 3D models, also in a process of its own, and draws them. `crates/fg-remote` connects servers and clouds by rclone and WinFsp, and `crates/fg-locked` has the folders with a password and shows the open ones through WinFsp. `crates/fg-extensions` installs extensions, runs their JavaScript in a process of its own and decides what they may do. `crates/fg-rules` has the rules for the files of a folder: what a rule asks for, which files it leaves alone and where each one goes. `crates/fg-database` reads the SQLite databases that a window shows, a page of rows at a time and on threads of its own. `crates/fg-cli` is the command line: what it understands, what it prints and the pipe on which an open window answers it. `crates/fg-console` is `gfiles.exe`, the small console program that starts `GFiles.exe --cli` and passes on what that says. None of the fourteen has a window.

Ten more come from Glint, and GFiles is built on them. `crates/glint-views` is the views on screen (panes, lists, previews, Settings, dialogs and notices), `crates/glint-explorer` is the model under them (tabs, listings, settings, saved state, and the window's calls into Windows), `crates/glint-kit` is the layer under both (controls, theme, pictures, text and keys), `crates/glint-core` is the engine (files, search, archives, media… with no window), `crates/glint-model` is the logic that needs neither the window nor the engine (sorting, formatting, paths, settings, text), `crates/glint-query` is the search syntax that the window and the service both read, `crates/glint-num` is the number conversions that `From` can't make, which the other crates share, `crates/glint-win` is the calls into Windows behind safe types, `crates/glint-index` is the instant search service, and `crates/glint-updater` finds, downloads and installs updates.

The last two are Glint's as well, but GFiles doesn't use their code. They stay so that new versions of Glint merge cleanly: `crates/glint` is `Glint.exe` (a thin `main.rs`, its resources, [its installer](../crates/glint/installer/README.md) and [its Microsoft Store package](../crates/glint/msix/README.md)), and `crates/glint-ui` is that program's window. Building `crates/glint` also puts the bundled tools next to `GFiles.exe`.

How the interface is built, and the rules its views keep to, are in [architecture/ui.md](architecture/ui.md).

| Path | What it is |
| :--- | :--- |
| `crates/fg-shell/src/` | The main window: its layout (`window.rs`), the panes of a tab and what each shows (`pairs.rs`, `pane.rs`), what it hears (`events.rs`), actions and keys (`actions.rs`, `keys.rs`), the table of every command a key or a button can have (`commands.rs`), the actions of Files on files and folders with their dialogs (`file_actions/`), Git in the status bar, its dialogs and its columns (`git/`), menu commands (`menu.rs`), later launches (`launches.rs`), running on without a window (`background.rs`), the small window in front (`compact.rs`), the taskbar (`taskbar.rs`), the helper for Win+E (`win_e.rs`), the properties windows (`properties.rs`) and the import from Files (`from_files.rs`) |
| `crates/fg-views/src/` | The tab bar, the navigation toolbar, the command bar with its layout and sort menus, the buttons it has and the dialog for them (`toolbar/`), the keys someone changed (`keys/`), the filter bar, the panes of a tab with the seams between them (`split.rs`), the Shelf (`shelf.rs`), folder aliases (`aliases.rs`), what is pinned (`pins.rs`), the sidebar (`sidebar/`), the home page (`home/`), the settings (`settings/`) and the pages of the properties window (`properties/`) |
| `crates/glint-explorer/src/state.rs`, `crates/glint-explorer/src/persistence/` | Shared state; settings and the session saved to disk |
| `crates/glint-explorer/src/explorer/` | The explorer's state and actions: tabs and panes (`tabs.rs`, `tab.rs`), navigation (`nav.rs`), selection (`select.rs`), search (`find.rs`), file operations and their undo (`ops.rs`, `undo.rs`, `clipboard.rs`, `rename.rs`), archives and the Recycle Bin as places (`archive.rs`, `recycle.rs`), comparing panes (`compare.rs`) |
| `crates/glint-views/src/components/file_list/`, `crates/glint-views/src/components/file_grid/`, `crates/glint-views/src/components/columns_view/` | The list (details), the grid of tiles and thumbnails, and Miller columns |
| `crates/glint-views/src/components/` (`tab_strip`, `sidebar`, `address_bar`, `command_bar`, `status_bar`, `pane_bars`, `compare_bar`, `palette`, `menus`, `copy_queue`, `this_pc`, `frequent_folders`, `gallery_months`, `readme`) | The chrome around the files: tabs, the sidebar and its folder tree, the address bar, the command bar, the status bar, the compare bar, `Ctrl+K`, context menus, the copy queue, This PC, and a folder's README card. GFiles has a tab bar, a command bar, a sidebar and a home page of its own in `crates/fg-views` |
| `crates/glint-views/src/components/disk_usage/`, `crates/glint-model/src/usage.rs` | Disk-usage maps: the squarified treemap layout, painting, colors by type, age or growth |
| `crates/glint-explorer/src/explorer/inside.rs`, `crates/glint-model/src/text.rs` | Searching inside files as part of the one search (ripgrep, documents): the files found and their matching lines |
| `crates/glint-views/src/components/preview/`, `crates/glint-model/src/hex.rs`, `crates/glint-model/src/json_tree.rs`, `crates/glint-model/src/markdown.rs`, `crates/glint-model/src/file_types.rs` | The preview pane and Quick Look: pictures, the Media Foundation player, PDF pages, Markdown, JSON trees, tables and workbooks, and hex, with Windows' own preview handlers for the rest; and what kind of file is what |
| `crates/glint-model/src/find.rs`, `crates/glint-model/src/lines.rs`, `crates/glint-model/src/delimited.rs`, `crates/glint-model/src/page_text.rs`, `crates/glint-model/src/front_matter.rs` | What the previews work out without a window: the matches of a search, a text's lines and their endings, the fields of delimited text, the reading order of a page's words, and the properties a Markdown document begins with |
| `crates/glint-views/src/components/settings/` | Settings, one file per page |
| `crates/glint-views/src/dialogs/` | The dialogs: Clean up, X-Ray, Compare two files, Remote… (`timeline.rs` is the exemplar) |
| `crates/glint-explorer/src/core_bridge.rs`, `crates/glint-kit/src/actions.rs`, `crates/glint-kit/src/kit.rs`, `crates/glint-kit/src/theme.rs`, `crates/glint-kit/src/i18n.rs` | How a view calls `glint-core` without waiting; commands and their keys; the controls every view uses (the only place gpui-component is touched); colors and sizes as tokens; every string (`t!`), right to left |
| `locales/`, `crates/glint-model/src/i18n.rs`, `crates/glint-model/src/po.rs`, `crates/glint-model/build.rs`, `scripts/i18n.mjs` | The interface's languages: the gettext catalogs, compiling them into GFiles, picking Windows' language, and finding every text for the translators ([translating.md](translating.md)) |
| `crates/glint-explorer/src/platform/` | Windows-only code behind the window: one copy at a time and later launches (`launch.rs`), the tray, the window's place, drag and drop, file pickers, Windows' preview handlers (`preview_host.rs`), touchpad haptics |
| `crates/glint-updater/`, `crates/fg-shell/src/updates.rs` | The updater (latest.json, the signed installer), and whose updates it looks for: [architecture/updates.md](architecture/updates.md) |
| `crates/fg-app/installer/`, `scripts/gpui-installer.mjs`, `scripts/portable.mjs` | [The setup program](../crates/fg-app/installer/README.md) and [the portable zip](portable.md) |
| `crates/glint-model/src/store.rs`, `crates/glint-model/src/paths.rs`, `crates/glint-model/src/entries/`, `crates/glint-model/src/collate.rs`, `crates/glint-model/src/format.rs`, `crates/glint-model/src/rank.rs`, `crates/glint-model/src/plain.rs`, `crates/glint-model/src/grid.rs` | Pure logic: settings and saved things, paths and places (`shell:RecycleBinFolder`), listings, natural sort, how sizes and times read, ranking folders by how often and recently they're opened, plain words in the search box read as filters, the grid's tile sizes |
| `crates/glint-core/src/fsx.rs` | Folder listing (Win32 `FindFirstFileExW`), with cloud files' (OneDrive's) states |
| `crates/glint-core/src/queue.rs`, `crates/glint-views/src/components/copy_queue/` | The copy queue: jobs that share no drive side by side, with CopyFileEx on as many threads as suit the drives, paused in its progress routine, names taken asked about, each copy read back past the cache and compared (BLAKE3), moves that rename or copy and then delete |
| `crates/glint-core/src/gallery.rs` | Gallery, a place listed like a folder: the photos and videos below its folders (from the index, else walked), dated by when each was taken, kept in gallery-dates.json |
| `crates/glint-core/src/recent.rs` | Recent, a place listed like a folder: Windows' Recent Items, each shortcut's file at its own path |
| `crates/glint-core/src/newmenu.rs` | Windows' New menu: the kinds of file the PC's apps registered (`ShellNew`), made from their templates, bytes or commands |
| `crates/glint-core/src/archive/` | Archives opened like folders (zip, 7z, RAR, cabinets, installer packages, tar, compressed files): reading their list of entries, the folder tree, extracting on demand and into staging folders, safety limits ([archives.md](archives.md)) |
| `crates/glint-core/src/find.rs`, `crates/glint-core/src/sizes.rs`, `crates/glint-core/src/usage.rs` | fd name search, folder sizes and disk-usage maps with pdu's engine in a worker copy of GFiles (or the index when it's on) |
| `crates/glint-core/src/shell/` | Copy, move, delete, rename (`IFileOperation`), clipboard, drag and drop (with its drag picture), Properties, and Windows' own Share, Eject and Mount, turning pictures and the desktop background, OneDrive's keep and free up |
| `crates/glint-explorer/src/platform/window_state.rs` | The window's place, kept and put back; the taskbar button's Jump List (tasks, pinned and most-used folders), its progress bar, and Back, Forward and Up under its preview |
| `crates/glint-core/src/recycle.rs` | The Recycle Bin as a place: its items from the shell and their `$I` records, and emptying it ([recycle-bin.md](recycle-bin.md)) |
| `crates/glint-core/src/compare.rs`, `crates/glint-views/src/components/compare_bar/` | Compare panes down through subfolders and by contents, and what Sync copies |
| `crates/glint-core/src/filediff.rs`, `crates/glint-views/src/dialogs/compare_files/` | Compare two files: text side by side (Difftastic's structural diff, or line by line), pictures, and bytes |
| `crates/glint-core/src/jq.rs`, `crates/glint-core/src/sheet.rs`, `crates/glint-core/src/data_lens.rs`, `crates/glint-core/src/media.rs` | What is behind GFiles' own previews: JSON, YAML and TOML as a tree with jq filters (jaq, in a process of its own), Excel and OpenDocument tables (and a sheet saved as CSV, `sheet/csv.rs`), CSV, TSV and JSON lines, and photo, video and music details |
| `crates/glint-core/src/doctext.rs`, `crates/glint-core/src/ocr.rs` | The search inside files: documents (PDF, Office, OpenDocument, EPUB, read in worker processes) and text in pictures (Windows' OCR) |
| `crates/glint-core/src/cleanup.rs`, `crates/glint-core/src/batch_rename.rs` | Clean up and batch rename |
| `crates/glint-core/src/media_tools.rs` | A copy that plays of a video the preview can't play, and the sound that Windows has no codec for (FFmpeg) |
| `crates/glint-core/src/postscript.rs`, `crates/glint-views/src/components/preview/picture/stet.rs` | EPS drawings: the small picture saved in one, and the drawing itself by stet, in a process of its own with limits; the offer to install it |
| `crates/glint-core/src/xray.rs`, `crates/glint-core/src/sign.rs`, `crates/glint-core/src/locks.rs`, `crates/glint-core/src/timeline.rs` | The File X-Ray's checksums and the download mark, a program's signature, the programs holding a file open (Restart Manager) and recent changes |
| `crates/glint-core/src/remote/` | Windows shares (SMB) as connections, their passwords in Credential Manager ([remote.md](remote.md)) |
| `crates/glint-views/src/components/quick_search/`, `crates/glint-explorer/src/platform/tray.rs` | Quick search from anywhere: the shortcut and its window (`crates/fg-shell/src/quick.rs` starts it here). The tray, and starting with Windows |
| `crates/glint-core/src/thumbs.rs` | Thumbnails from Windows' thumbnail cache (`IShellItemImageFactory`, `IThumbnailCache`) on worker threads, in a queue per tab |
| `crates/glint-core/src/watch.rs` | Live folders: notify watches the folders on screen |
| `crates/glint-core/src/verbs.rs`, `crates/glint-core/src/access.rs`, `crates/glint-explorer/src/platform/launch.rs` | Folders from the command line and later launches (one copy runs at a time), File Explorer's *Open in GFiles* entries and Win+E ([explorer-integration.md](explorer-integration.md)), and Get access for folders Windows keeps you out of |
| `crates/glint-core/src/shellmenu.rs`, `crates/glint-core/src/shellmenu/side.rs`, `crates/glint-win/src/menu.rs` | Windows' own context menu (Show more options): the shell's `IContextMenu`, with the messages its submenus need while it's open, alone or on a thread of its own beside GFiles' menu |
| `crates/glint-model/src/custom.rs`, `crates/glint-core/src/shell/imp/command.rs`, `crates/glint-views/src/components/settings/custom_menu.rs` | The commands a person adds to the right-click menus: what one can be and how its line is read, starting it, and its boxes in Settings |
| `crates/glint-kit/src/theme.rs`, `crates/glint-model/src/color.rs` | Windows 11's Mica and the accent color; colors as the theme's tokens |
| `crates/glint-core/src/openers.rs` | Open in… (the editors and terminals found) |
| `crates/glint-index/`, `crates/glint-core/src/index.rs` | The opt-in instant-search service (NTFS MFT + USN journal): names, folder sizes, maps, what grew and what moved ([instant-search.md](instant-search.md)); turning it on and off from GFiles |
| `crates/glint/binaries/` | `pinned.json`: the versions and SHA-256 digests of the bundled `rg` and `fd`. `node scripts/fetch-tools.mjs` downloads the programs here; they are not in git |
| `crates/glint-core/src/tools.rs`, `crates/glint-core/src/proc.rs`, `crates/glint-views/src/components/settings/tools.rs` | Every program GFiles runs: the bundled ones, and optional ones installed on demand with winget or from their GitHub release (pinned by SHA-256) ([tools.md](tools.md)); finding and running them, a lane per tab; Settings → Tools, and the install card a feature shows when its tool is missing |
| `vendor/` | The patched GPUI crates ([gpui/VENDOR.md](gpui/VENDOR.md)) |
| `tests/e2e/` | End-to-end checks that drive the real debug `Glint.exe` with clicks and keys ([tests/e2e/README.md](../tests/e2e/README.md)). There are none for `GFiles.exe` |
| `.github/workflows/`, `scripts/` | CI and [the release workflows](#releases), and the scripts they run. Also `install.ps1` (installs GFiles or takes it off again), `compare.ps1` (measures GFiles against `Glint.exe`) and `npm run licenses` (`THIRD_PARTY_CRATES.md`, by cargo-about) |

## Principles

-   **Speed is the feature.** Measure before and after, and keep the timings the status bar shows honest.
-   **Wrap the best tools.** Fast Rust CLIs run as sidecars, and their arguments are always built in Rust from typed options, never passed through from the UI.
-   **Behave like Windows.** File operations go through the shell, so Recycle Bin, conflicts and permissions work the way people expect.
-   **Nothing elevated by default.** Anything that needs administrator rights is opt-in and documented.

## Code style

-   **Formatting and lints.** `cargo fmt --all` formats everything (`rustfmt.toml` at the root sets the width, 120). Clippy is clean with `-D warnings`. Where a lint is wrong for a case, say so with `#[expect(clippy::…, reason = "…")]`, not `#[allow]`: the reason stays next to the code, and clippy says when the lint no longer fires there.
-   **Never panic on input.** No `unwrap()`, `expect()`, indexing that can go out of bounds, or `as` cast that can truncate, on anything that comes from outside: what a person typed, file names, file contents, settings files, the index service. Return `Option` or `Result`, or clamp. `expect("…")` is for an invariant that is local and obvious, with a message saying why it holds; clippy refuses `unwrap()` everywhere but in tests.
-   **`unsafe` is for Win32 calls.** Every `unsafe` block gets a `// SAFETY:` note that says why it is sound: what it relies on (the buffer is as long as the call is told, the handle is still open, the callback only runs during the call), not what the code does. Every `unsafe fn` gets a `# Safety` section saying what its caller owes it. Clippy refuses either without one.
-   **Where code goes.** `glint-model` is logic: no GPUI, no window, and no I/O beyond reading what it's given and the user's locale (`collate` and `format`, through glint-win), so it builds and tests fast. `glint-core` is the engine and has no window. The window is several crates, and each names only those below it: `glint-kit` (controls, theme, text and keys), `glint-explorer` (the window's model and its calls into Windows), `glint-views` (the views), then `fg-views` over `fg-theme`, `fg-shell` and `fg-app`. `fg-properties` and `fg-import` have no window. `glint-query` parses search text and has no Windows code and no I/O. `glint-num` holds the number conversions that `From` can't make and depends on no other crate of the workspace. `glint-win` wraps calls into Windows in safe types and, of the workspace's crates, depends only on `glint-num`. The service in `glint-index` runs as LocalSystem and keeps few dependencies.
-   **Comments** are plain sentences about what something is for and why, written for a newcomer. They don't restate the code. A public item gets a `///` line, and anything surprising (a Windows quirk, "Explorer sorts this way, so we do too") keeps its note.
-   **Tests** live in `#[cfg(test)] mod tests` at the bottom of the file (or a `tests.rs` beside a big module), in plain `#[test]` functions named for what they check.
-   **No `todo!()`, `unimplemented!()` or placeholder logic** in what you send.

## The interface

[architecture/ui.md](architecture/ui.md) is the full guide: the window's parts, depth, states, motion, and what the menus and the marks keep to. The rules that matter most:

-   **Use the kit.** Views build from `glint_kit::kit` and never import `gpui_component`; colors and sizes come from `glint_kit::theme`, never literals.
-   **Every string goes through `t!`**, with English as the key ([translating.md](translating.md)).
-   **Accessibility is required.** Every control has a role and a name, and everything works from the keyboard.
-   **Right to left works.** Use the kit's start/end helpers, never left and right, and try a new view with `GLINT_LANGUAGE=ar` and an Arabic file name.
-   **The UI thread never waits.** Disk, the index service, processes and hashing run on background tasks, and a modal Win32 loop never runs inside a GPUI callback (`core_bridge::post_to_ui`).
-   **File operations go through the explorer** (`crates/glint-explorer/src/explorer/`), which offers Undo and words the result, never straight to `glint-core` from a view.

## Testing

-   **Logic** in `glint-model` and `glint-core` is tested with plain unit tests.
-   **Views** are tested headless on GPUI's test platform: `testing::init(cx)`, `testing::open_window(cx, …)`, `let _guard = testing::lock();` in every test that renders (language and direction are process-wide), and `window.render_frame(cx)` before querying. A model takes its data from a `Source` the test replaces, so no test touches the real engine ([architecture/ui.md](architecture/ui.md#building-a-view)).
-   **The index's parsers** (file records, the change journal, snapshots: whatever the service reads that it did not write) each have a fuzz target, and an input that once broke one is kept as a test: [fuzzing.md](fuzzing.md).
-   **The engine in a real app** is tested by `tests\e2e\run.ps1`, which drives `Glint.exe` with real clicks and keys ([tests/e2e/README.md](../tests/e2e/README.md)).
-   **A change made for speed is measured** before and after, in the real app where it can be (`GLINT_FRAME_LOG=1`, `GLINT_BENCH_START`, `scripts/compare.ps1`, or `npm run bench`, which measures `Glint.exe`), and the numbers go in its commit.

Risky changes also get [one more review](../CONTRIBUTING.md#risky-changes) before they are merged.

## Checks

Beside the checks in [CONTRIBUTING.md](../CONTRIBUTING.md#checks) there are these. CI runs most of them, but not the end-to-end checks:

```bash
cargo test --workspace                     # the tests of every crate
cargo clippy --workspace -- -D warnings   # the code as it ships, without the tests' test-support features
cargo rustc -p glint-index --lib --profile check -- --cfg fuzzing -D warnings   # the index as the fuzz targets build it
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items   # the docs, as CI builds them
npm run test:signing                       # if you touched scripts/lib/minisign.mjs
npm run test:store                         # if you touched scripts/store.mjs or scripts/lib/store-submission.mjs
npm run test:i18n                          # if you touched scripts/i18n.mjs or scripts/lib/i18n.mjs
npm run test:bench                         # if you touched scripts/lib/bench-report.mjs
node scripts/i18n.mjs status               # if you touched locales/: the translations that can't be used
powershell -STA -File tests\e2e\run.ps1    # Glint.exe, driven by real clicks: leave the mouse and keyboard alone while it runs
```

Try UI changes in GFiles with `cargo run -p fg-app`, and add a screenshot or GIF to the pull request. Release builds all share one instance name, so a release build of GFiles hands its folders to a GFiles that's already running. A debug build has a name of its own and starts beside it, and `GLINT_INSTANCE` gives it another one, so that it also runs beside a debug build that is already open.

## Commits

[CONTRIBUTING.md](../CONTRIBUTING.md#checks) says how to word the subject. The message below it says why, what you measured and what you couldn't try.

What someone who uses GFiles notices goes into [CHANGELOG.md](../CHANGELOG.md), under the version that comes next. What's planned is in the [roadmap](roadmap.md), and how something works is in `docs/` or beside the code.

## Adding or updating a crate

Prefer crates that are light and pure Rust, and say what one adds to `GFiles.exe`'s size. After changing crates, run `npm run licenses` and commit `THIRD_PARTY_CRATES.md` with them, and run `cargo deny check` (both tools: `cargo install --locked cargo-deny cargo-about`). A crate under a license that `deny.toml` doesn't list needs an issue first. So does a new crate in the workspace itself.

On Mondays Dependabot opens pull requests with newer crates and actions ([dependabot.yml](../.github/dependabot.yml)). In those, `licenses.yml` updates `THIRD_PARTY_CRATES.md` and starts CI again. It leaves out GPUI, which is in `vendor/` with our patches.

How much of the code the tests run is on the page of the Coverage workflow's run, for every pull request. It is there to look at and isn't required for a merge.

## Updating a bundled tool

In `crates/glint/binaries/pinned.json`, set the tool's `version` and, for x64 (`x86_64-pc-windows-msvc`) and ARM (`aarch64-pc-windows-msvc`), the `url` of the archive in its official GitHub release, `archiveSha256` (the digest GitHub shows for that asset) and `member` (the program's path inside the archive). Run `node scripts/fetch-tools.mjs --pin`, once as it is and once with `GFILES_ARCH=arm64`: it downloads the archive, verifies it against `archiveSha256`, and writes the program's own digest to `sha256`. Then update the version in `THIRD_PARTY_LICENSES.md`, and run `npm run check-imports -- crates/glint/binaries/<tool>-x86_64-pc-windows-msvc.exe` to see whether the new build imports anything Windows 10 might not have ([why](#calling-a-windows-function)).

### Windows on ARM

The same code builds for `aarch64-pc-windows-msvc`, on a PC with an ARM processor. Two places know the processor: `wipe_stack` in `crates/glint-win/src/memory.rs`, which is assembly, and the lists of downloads (`tools.rs`, `winfsp.rs`, `pinned.json`). CI runs all tests on GitHub's ARM machine after each merge, once a week and before a release, but not for pull requests. If yours could behave otherwise there, start the CI workflow by hand for its branch.

### What CI runs when

[ci.yml](../.github/workflows/ci.yml) says at its top what each job does. For a pull request:

- One that changes only texts skips the long jobs. GitHub counts a skipped job as passed.
- Three machines share the window tests. `window tests` is the check that a merge needs, and it passes when all three did.
- The installer is built without the optimization across crates, which saves about a quarter of an hour. After the merge, `installer as released` builds it on `main` as a release has it.

## Calling a Windows function

Windows refuses to start a program that imports a DLL or function it doesn't have, so GFiles may import only what Windows 10 1809 has in every edition. CI checks `GFiles.exe`, the instant search service and the bundled tools for that (`scripts/lib/windows-imports.mjs`), on pull requests without the optimization across crates, so there can be more imports than in a release, and `npm run check-imports` does it here after a release build. Before using a function from the `windows` crate, check its Microsoft Learn page's Minimum supported client. One from Windows 11 (or later than Windows 10 1809) is looked up at run time with `GetProcAddress`, as `crates/glint-win/src/files/ring.rs` does, and Media Foundation's functions go through `crates/glint-win/src/media.rs` (Windows' N editions have none). A new import that Windows 10 does have goes into `scripts/windows10-imports.json` with `npm run check-imports -- target/ui/release/GFiles.exe --update`.

## Releases

How one is made, what it needs and what it carries: [releasing.md](releasing.md). There is none yet.
