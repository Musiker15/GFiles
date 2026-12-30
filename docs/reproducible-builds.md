# Reproducible builds

Whoever builds a version of GFiles from its source with the same tools gets the same files as the release, byte for byte.
That way anyone can check that a release was made from the code in this repository and nothing else.

The first release that this holds for is 0.2.2.

## What is the same

| File | Same bytes |
| :--- | :--- |
| `GFiles.exe`, `gfiles-cli.exe` (`bin\gfiles.exe` once it is packed), `glint-index.exe` | Yes |
| The setups, for x64 and for ARM | Yes, as long as releases aren't code-signed. A signature has a time in it, so then only the programs can be compared |
| `rg.exe`, `fd.exe` | They aren't built here. They are the official releases, checked against their SHA-256 |
| The portable zips | The files in them. A zip itself depends on the version of 7-Zip |
| The `.sig` files, `latest.json` | No. Only the maintainer's key can make the signature |
| The package in the Microsoft Store | No. Microsoft signs it |

The release workflow checks this each time, for x64 and for ARM. A second machine builds the same commit in other folders, without any secret,
and there is no draft unless both came to the same result.

## Check a release

You need Windows, Git, Node.js 26, Rust, Visual Studio's C++ build tools and [NSIS](https://nsis.sourceforge.io).
`GFiles_<version>_build.json`, which is with the release, has the versions that made it. The compiler and the linker decide
which bytes come out, so `rustc`, `msvc`, `windowsSdk` and `nsis` have to be the same as in there.

```powershell
git clone --branch v<version> https://github.com/Musiker15/GFiles
cd GFiles
rustup override set <the version of rustc>
node scripts/fetch-tools.mjs
node scripts/build-release.mjs
node scripts/gpui-installer.mjs --no-build
Get-FileHash target\ui\release\bundle\GFiles-setup.exe
```

The files for ARM take a PC with an ARM processor, and `GFiles_<version>_arm64_build.json`.

`node scripts/build-tools.mjs` prints your versions the same way. If your setup isn't the same as the release's, compare
`GFiles.exe` with the one that `GFiles-portable.zip` has: that tells you whether the programs or the packing differ.

## How it works

Without help, two builds would differ in five things:

- **Times.** The linker writes the time of the build into each program. With `/Brepro` it writes a number made from the
  contents. The setup keeps the times of the files in it, and those are the time of the commit
  (or `SOURCE_DATE_EPOCH`, if that is set). Icons that `rust-embed` puts into the program came with the time
  they were unpacked on the PC. Its feature `deterministic-timestamps` makes that 0, and `fg-app` switches it on.
- **Folders.** The names of source files are in the messages of a crash. `--remap-path-prefix` replaces the folders of the
  PC with `/gfiles`, `/cargo` and `/rust`. C code names its files too, and there `/d1trimfile` leaves the folder out. For
  ARM both flags for C are in the variable `CL`, since some crates take Clang there, which doesn't know them. So your user name
  isn't in a program you build, either.
- **Line ends.** `.gitattributes` gives every checkout the same ones, whatever Git is set to.
- **Versions of crates.** `Cargo.lock` has them all, and `--locked` holds the build to it.
- **Chance.** For one function LLVM made one of two programs, at random, with the same source and in the same folder. It is
  written another way now (`run_step` in [`undo.rs`](../crates/glint-explorer/src/explorer/undo.rs)). If two builds differ
  again and nothing above explains it, compile each crate several times and compare: that is how this one was found.

The release workflow keeps the programs of its second build for a week, as the artifacts `programs-again-x64` and
`programs-again-arm64`. The first build's are in the setups, which are in the artifacts `release-x64` and `release-arm64`.

The first two are in [`scripts/lib/release-build.mjs`](../scripts/lib/release-build.mjs), which every script that builds a
release uses. A plain `cargo build --release` works as well, but its programs aren't comparable.
