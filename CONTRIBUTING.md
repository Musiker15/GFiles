# Contributing

GFiles is young and still changing a lot, so please open an issue before you start on anything bigger than a small fix.
Questions and loose ideas fit better in the [discussions](https://github.com/Musiker15/GFiles/discussions).

## Set up

You need Windows 10 or 11, [Rust](https://www.rust-lang.org/tools/install) (stable, MSVC toolchain, with the Visual
Studio C++ build tools) and [Node.js](https://nodejs.org/) 22 or newer for the scripts. There is no `npm install`.

```powershell
git clone https://github.com/Musiker15/GFiles.git
cd GFiles
node scripts/fetch-tools.mjs   # downloads the rg and fd that search uses, once
cargo build -p glint           # its build script puts them next to GFiles.exe, once per profile
cargo run -p fg-app
```

The first build takes several minutes. GFiles then opens on its home page; `cargo run -p fg-app -- C:\Windows` opens a
folder instead.

To keep what you built, install it with [PowerShell 7](https://learn.microsoft.com/powershell/). It needs no administrator
rights:

```powershell
pwsh scripts/install.ps1             # builds it, then adds it to the Start menu
pwsh scripts/install.ps1 -Uninstall  # takes it off again, and keeps your settings
```

Builds go to `target\ui`. For timings, build with `cargo build -p fg-app --profile profiling`; debug builds are slow.

## Where things are

| Path | What it is |
| :--- | :--- |
| `crates/fg-app/` | `GFiles.exe`: the start, the identifier, the icon |
| `crates/fg-shell/` | The window: it places the views and connects them to `glint-explorer` |
| `crates/fg-views/` | Tabs, toolbars, sidebar, home page and the properties window |
| `crates/fg-properties/` | Reads and writes what the properties window shows, without a window of its own |
| `crates/fg-import/` | Reads the tags and settings of Files |
| `crates/fg-theme/` | Files' colors on Glint's color tokens |
| `crates/glint-*/` | Glint. [docs/development.md](docs/development.md#where-things-are) has the map |
| `vendor/` | Glint's patched copy of GPUI ([docs/gpui/VENDOR.md](docs/gpui/VENDOR.md)) |
| `scripts/compare.ps1` | Measures GFiles against Glint |
| `site/`, `screenshots/`, `crates/glint/`, `crates/glint-ui/` | Glint's website, pictures, app and window. We keep them so its updates merge cleanly |

## Changing Glint's crates

We merge new versions of [Glint](https://github.com/shadijhade/glint), and every change to its files makes that harder.
Put new code in the `fg-*` crates where you can. When a change to a `glint-*` crate or to `vendor/` can't be avoided,
keep it small, give it a commit of its own and add a row to [docs/glint-patches.md](docs/glint-patches.md).

When merging a new Glint version, keep our `README.md`, `CONTRIBUTING.md`, `SECURITY.md` and the `.md` files in `docs/`.
Glint's versions of them aren't kept here, so write what is new in them and holds for GFiles into our page in `docs/`.

## Code

The rules for [code style](docs/development.md#code-style) and [the interface](docs/development.md#the-interface) apply
to every crate, the `fg-*` ones too. Three more for those:

- Files v4.4 is the model for layout and behavior. If something differs on purpose, say so in the stage's check page.
- Every color comes from `Tokens` or `FilesPalette`, never from a literal in a view. Custom themes will depend on it.
- Don't copy code from Files before checking which of its two licenses covers it
  ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md#files)).

## Checks

Before you open a pull request:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p fg-theme -p fg-import -p fg-properties -p fg-views -p fg-shell -p fg-app
```

If you touched a `glint-*` crate, run its tests as well. On a Windows that isn't set to English, some of them fail
because they expect `1,204` where Windows writes `1.204`. CI runs on an English Windows, where they pass.

CI runs the window tests with [cargo-nextest](https://nexte.st), which gives each test a process of its own. So a test
must not count on another one having run before it. `cargo nextest run -p fg-shell` does the same here, and is faster.

### Tests

Every new feature and every fix of a bug must come with tests in the automated test suite, in the same pull request. The
test of a fix fails without it. Where a test can't check a change, such as a text or a color, say in the pull request how
you tried it. [docs/development.md](docs/development.md#testing) says how each part is tested.

If a change reads foreign data, talks to a server or asks for more rights, update
[docs/threat-model.md](docs/threat-model.md) too.

### Risky changes

From stage 6 of the [roadmap](docs/roadmap.md) on, a risky change gets one more review before it is merged. A change is
risky if it

- copies, moves, overwrites or deletes files, or changes archives,
- has to do with passwords or encryption,
- reads foreign data, talks to a server or asks for more rights, or
- installs updates.

When in doubt, treat it as risky. The maintainer arranges the review, and whoever does it didn't write the change. It can
be an AI agent that starts without the author's own assessment. It looks at the change in three ways:

1. What is wrong with it, and where could someone lose data?
2. Which unusual cases break it? Think of a cancelled copy, a full disk, a file in use, a file another program made,
   empty and huge files, very many files, long paths and network drives.
3. Which behavior has no test, or a test that would pass anyway?

Each finding is checked. Real bugs are fixed before the merge, with a test that fails without the fix. The pull request
says what was reviewed and what came out of it.

Write commit subjects as `feat(sidebar): …`, `fix(home): …`, `docs: …` and so on.

## Releases

Only the maintainer makes them. [docs/releasing.md](docs/releasing.md) says how, and
[docs/development.md](docs/development.md) how to [add or update a crate](docs/development.md#adding-or-updating-a-crate)
and [update a bundled tool](docs/development.md#updating-a-bundled-tool).

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).

Please sign off your commits with `git commit -s`. That adds a line `Signed-off-by:` with your name and e-mail address, by
which you state what the [Developer Certificate of Origin](https://developercertificate.org/) says: that you wrote the
change or are allowed to pass it on under this license. The line is public, like the rest of the commit.

Who decides what gets in is in [GOVERNANCE.md](GOVERNANCE.md).
