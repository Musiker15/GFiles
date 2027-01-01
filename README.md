<div align="center">

<img src="assets/logo/GFiles.svg" width="112" alt="GFiles logo: a green folder whose wall forms a G, with a yellow sheet as its bar">

# GFiles

**A fast file manager for Windows with tabs, previews, tags, cloud and SFTP connections, and folders with a password.**

[![CI](https://github.com/Musiker15/GFiles/actions/workflows/ci.yml/badge.svg)](https://github.com/Musiker15/GFiles/actions/workflows/ci.yml)
[![CodeQL](https://github.com/Musiker15/GFiles/actions/workflows/codeql.yml/badge.svg)](https://github.com/Musiker15/GFiles/actions/workflows/codeql.yml)
[![Release](https://img.shields.io/github/v/release/Musiker15/GFiles?color=2ea44f)](https://github.com/Musiker15/GFiles/releases/latest)
[![Scoop](https://img.shields.io/scoop/v/gfiles?bucket=https%3A%2F%2Fgithub.com%2FMusiker15%2Fscoop-bucket&color=2ea44f)](#scoop)
[![License: MIT](https://img.shields.io/badge/license-MIT-2ea44f)](LICENSE)
[![Downloads](https://img.shields.io/github/downloads/Musiker15/GFiles/total?color=2ea44f)](https://github.com/Musiker15/GFiles/releases)

[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust)](https://www.rust-lang.org)
[![UI: GPUI](https://img.shields.io/badge/UI-GPUI-c2410c)](https://www.gpui.rs)
[![Listed on Rustyard](https://rustyard.store/badge.svg)](https://rustyard.store/apps/gfiles/)

[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/18815/badge)](https://www.bestpractices.dev/projects/18815)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Musiker15/GFiles/badge)](https://scorecard.dev/viewer/?uri=github.com/Musiker15/GFiles)

[![As seen on Open Source Alternatives](https://www.opensourcealternatives.to/badge-osa.svg)](https://www.opensourcealternatives.to)

<img src="screenshots/hero.png" width="100%" alt="GFiles with a project folder open: the sidebar on the left, files with colored labels and tags in the list, and the preview of a picture on the right">

</div>

GFiles opens a folder with thousands of files in milliseconds and looks at home on Windows 11. It has tabs with up to six
panes, previews, colored labels and tags, folder sizes, Git and a search that can find a file on any drive as you type.

It also does what usually takes a program of its own:

- open archives like folders, and pack zip, 7z and tar.zst
- connect to SFTP, FTP and WebDAV servers, Google Drive, OneDrive and Dropbox
- convert pictures, songs, videos and documents
- keep files in folders that are encrypted with a password
- switch between profiles, and grow with extensions

GFiles is written in Rust. Its window follows the layout of [Files](https://github.com/files-community/Files) v4.4, and the
engine that lists, copies and searches comes from [Glint](https://github.com/shadijhade/glint). Connections, converting,
folders with a password, profiles and extensions are its own.

> [!NOTE]
> This is an early version. It can stand in for File Explorer already, but expect rough edges.
> [docs/features.md](docs/features.md) says what works, and [docs/roadmap.md](docs/roadmap.md) what is open.

## Install

You need Windows 10 (1809 or later) or Windows 11, 64-bit. On a PC with an ARM processor it needs Windows 11.

[**Download the setup**](https://github.com/Musiker15/GFiles/releases/latest/download/GFiles-setup.exe) and run it. It
needs no administrator rights, and GFiles keeps itself up to date from then on. The setup isn't signed yet, so Windows may
stop it with "Windows protected your PC". **More info** and then **Run anyway** starts it.

If you don't want to install anything, take the [portable zip](https://github.com/Musiker15/GFiles/releases/latest/download/GFiles-portable.zip), which
[keeps its settings in its own folder](docs/portable.md).

For a PC with an ARM processor there are a [setup](https://github.com/Musiker15/GFiles/releases/latest/download/GFiles-setup-arm64.exe)
and a [portable zip](https://github.com/Musiker15/GFiles/releases/latest/download/GFiles-portable-arm64.zip) of their own. So far
they have only been tested on GitHub's machines. If you use GFiles on such a PC, please
[say how it goes](https://github.com/Musiker15/GFiles/issues).

`Win+E` and folders stay with File Explorer until you turn them on in GFiles' settings.
[docs/explorer-integration.md](docs/explorer-integration.md) says what that changes. An installed Files or Glint isn't
touched.

To build GFiles yourself, follow [CONTRIBUTING.md](CONTRIBUTING.md#set-up).

### Scoop

With [Scoop](https://scoop.sh) it is:

```powershell
scoop bucket add musiker15 https://github.com/Musiker15/scoop-bucket
scoop install musiker15/gfiles
```

### Winget

winget will have it as `Musiker15.GFiles` once Microsoft has accepted the package.

### Microsoft Store

Microsoft store will have it once Microsoft has accepted the package.

## Documentation

| What | Where |
| :--- | :--- |
| What is open, and what stays as it is | [docs/roadmap.md](docs/roadmap.md) |
| What was built, stage by stage, with a check page for each | [docs/stages.md](docs/stages.md) |
| Every action of Files, and whether GFiles has it | [docs/feature-parity.md](docs/feature-parity.md) |
| Speed compared with Glint, and known gaps | [docs/stage-2d-check.md](docs/stage-2d-check.md), [docs/roadmap.md](docs/roadmap.md) |
| Taking over tags and settings from Files | [docs/import-from-files.md](docs/import-from-files.md) |
| A copy on a stick that keeps its settings beside it | [docs/portable.md](docs/portable.md) |
| `gfiles` in the terminal and in scripts | [docs/command-line.md](docs/command-line.md) |
| Win+E, opening folders, and what that changes in the registry | [docs/explorer-integration.md](docs/explorer-integration.md) |
| How it updates itself, and how a release is made | [docs/architecture/updates.md](docs/architecture/updates.md), [docs/releasing.md](docs/releasing.md) |
| How to check that a release was made from this code | [docs/reproducible-builds.md](docs/reproducible-builds.md) |
| What we changed in Glint's crates, and why | [docs/glint-patches.md](docs/glint-patches.md) |
| What GFiles sends and keeps | [docs/privacy.md](docs/privacy.md) |
| What it defends against, and what it doesn't | [docs/threat-model.md](docs/threat-model.md) |
| Who decides what | [GOVERNANCE.md](GOVERNANCE.md) |
| What changed in each version | [CHANGELOG.md](CHANGELOG.md) |
| Building, testing and finding your way around the code | [CONTRIBUTING.md](CONTRIBUTING.md), [docs/development.md](docs/development.md) |

What GFiles does is described in [docs/features.md](docs/features.md). Some parts have a page of their own, for example
[archives](docs/archives.md), [folders with a password](docs/locked-folders.md), [profiles](docs/profiles.md), [extensions](docs/extensions.md), [instant search](docs/instant-search.md) and [labels and tags](docs/marks.md).

## Help and contributing

Ask questions in the [discussions](https://github.com/Musiker15/GFiles/discussions) and report bugs in the
[issues](https://github.com/Musiker15/GFiles/issues). If you want to change something, start with
[CONTRIBUTING.md](CONTRIBUTING.md). For security problems, read [SECURITY.md](SECURITY.md) first.

GFiles is a project of its own. Please don't send its bugs to Files or Glint.

## License

[MIT](LICENSE). GFiles contains Glint's code and follows the design of Files;
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) has the notices for both.
