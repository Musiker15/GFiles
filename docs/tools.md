# Tools

GFiles runs command-line tools for some of its features, most of them written in Rust. Three come with it. Most of the rest install when a feature first needs one: that feature shows an **Install** card, and **Settings → Advanced → Tools** lists every tool by what it's for, with its version, what GFiles uses it for, where it came from, a progress bar while it installs, and **Install**, **Update** (or **Update all**) or **Remove**.

## Bundled

| Tool | In GFiles |
| :--- | :--- |
| [ripgrep](https://github.com/BurntSushi/ripgrep) (`rg.exe`) | Searching inside files (the search box, on Enter) |
| [fd](https://github.com/sharkdp/fd) (`fd.exe`) | Finding files by name where instant search doesn't |
| [pdu](https://github.com/KSXGitHub/parallel-disk-usage) (built in) | Folder sizes and disk-usage maps where instant search doesn't |

ripgrep and fd are the official Windows releases, unmodified, installed next to `GFiles.exe`. pdu's engine (the parallel-disk-usage crate) is built into `GFiles.exe`, which runs it in a copy of itself so a measurement no longer wanted stops at once. If ripgrep or fd is missing (a security tool quarantined it, say), GFiles uses one installed on the PC instead, and **Install** puts it back from its official release, the same build that GFiles comes with. `scripts/install.ps1` copies both next to `GFiles.exe`, and downloads them first if the repository doesn't have them yet.

## Installed when a feature needs them

| Tool | In GFiles | From (winget only when the release can't be downloaded) |
| :--- | :--- | :--- |
| [FFmpeg](https://ffmpeg.org/) | A video the preview can't play gets a copy that plays (with the PC's hardware encoder when it has one), a video whose sound Windows has no codec for (AC-3, DTS, TrueHD) plays with it, and **Convert…** for sound, videos, WebP and AVIF | its release, 9.1 (with ffprobe), else winget `Gyan.FFmpeg.Essentials` |
| [Difftastic](https://github.com/Wilfred/difftastic) | Compare two files: code compared by its structure | its release, 0.72.0, else winget `Wilfred.difftastic` |
| [jaq](https://github.com/01mf02/jaq) | jq filters over JSON, YAML and TOML in their preview | its GitHub release, v3.2.0 |
| [7-Zip](https://7-zip.org) | Disk images, installers and packages opened like folders: ISO, IMG, VHD(X), VMDK, DMG, WIM, ext4/APFS images, NSIS installers, DEB, RPM | its release's installer, 26.06, whose 7z payload GFiles unpacks itself (nothing in it runs); a 7-Zip installed in Program Files is used too |
| [stet](https://github.com/AndyCappDev/stet) | EPS drawings, Illustrator's among them, in previews and thumbnails: a PostScript interpreter written in Rust, in a process of its own that has limits on its time and memory and reads no file but the drawing and the PC's fonts | its GitHub release, 0.13.0 |
| [pandoc](https://pandoc.org/) | **Convert…** for documents: Word, OpenDocument, HTML, Markdown, RTF, EPUB and text. It takes in only the pictures in a document or in its folder, and nothing from the web | its GitHub release, 3.15 |
| [rclone](https://rclone.org/) | [Connections](remote.md#servers-and-clouds) to SFTP, FTP and WebDAV servers, Google Drive, OneDrive and Dropbox. It runs only while something is connected, and its own settings on this PC are left alone | its GitHub release, 1.76.1 |

A connection, and a [folder with a password](locked-folders.md), also takes [WinFsp](https://github.com/winfsp/winfsp) (*WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos*, GPLv3 with an exception for free software), the driver by which Windows shows a program's files as a drive. GFiles downloads its release 2.2 from GitHub, checks it against a pinned SHA-256 and has Windows install it, which asks for an administrator. It is in Windows' list of installed apps, and you remove it there.

**On a PC with an ARM processor**, the GFiles for ARM comes with ripgrep and gets 7-Zip and rclone made for ARM too, and WinFsp brings a driver for it. The fd and Difftastic for ARM need a Visual C++ runtime that few PCs have. jaq, stet and pandoc have no release for ARM, and the FFmpeg here has none either. Those are the x64 ones, which Windows 11 translates.

**From a script.** `GFiles.exe tools install <id>…` installs tools the same way as Settings → Advanced (the ids are in [`tools.rs`](../crates/glint-core/src/tools.rs)). One that's on the PC already is left as it is.

## Where they go

Every tool installs on every PC, with winget or without it: each has its own release pinned, and that comes first.

-   **From its own release** (first for every tool): downloaded over HTTPS from the URL pinned in [`crates/glint-core/src/tools.rs`](../crates/glint-core/src/tools.rs), through the PC's proxy if it has one (a download that can't connect, or breaks off, is tried again over IPv4 alone, which gets through on networks whose IPv6 is broken), checked against the SHA-256 pinned beside it (a download that doesn't match is thrown away), and only the program (and anything it needs beside it) taken out, into `%LOCALAPPDATA%\dev.musiker15.gfiles\tools\<tool>\`, for your account alone, with no administrator prompt. Beside it GFiles writes `glint-version.txt`, the version it put there, so the version is known without running the program. **Update** in Settings → Advanced appears only for a copy GFiles downloaded whose version is known and older than the one pinned now. It replaces the copy in place, even while it runs: a running program's file can be renamed, so its files are moved aside, into a folder ending in `.old` in `tools`. One that can't be deleted yet stays there. `cargo test --lib -- --ignored pinned_releases` downloads and unpacks every pinned release, to check new pins.
-   **With winget**, only when the release can't be downloaded (a network that blocks GitHub) and never over a copy GFiles downloaded: `winget install --id <id> --exact --source winget --scope user`, silently, with its progress in the card and a **Stop**. winget doesn't come first because its source updates are slow, it shows a prompt now and then, and it can install a newer version than GFiles knows. Its copy would also stand behind one GFiles downloaded earlier, and **Update** would never go away.
-   **Already on the PC**: GFiles uses a copy it finds on `PATH`, in winget's links and packages, Scoop's shims, Cargo's `bin` or Chocolatey's `bin`, and installs nothing.

GFiles builds each tool's arguments itself, from typed options (the UI never passes flags through), runs it without a shell or a window, reads its JSON where it has one, and stops it with **Stop** or when the tab moves on to something else.

## Removing them

-   **Downloaded by GFiles**: **Remove** in Settings → Advanced deletes its folder.
-   **Installed with winget**: GFiles leaves those alone, since you may use them elsewhere too. Remove one with `winget uninstall --id <id>`, or in **Settings → Apps → Installed apps** in Windows.
-   **After uninstalling GFiles**: `scripts/install.ps1 -Uninstall` keeps GFiles' data. The tools it downloaded are in `%LOCALAPPDATA%\dev.musiker15.gfiles\tools`, which you can delete.
