# The setup program

`installer.nsi` is a script for [NSIS](https://nsis.sourceforge.io) 3. The setup installs GFiles for one person, without
administrator rights, and brings an installed one up to date.

```powershell
node scripts/gpui-installer.mjs            # builds everything and packs target/ui/release/bundle/GFiles-setup.exe
node scripts/gpui-installer.mjs --dry-run  # says what it would pack
```

It finds `makensis.exe` through `MAKENSIS`, the `PATH`, `%LOCALAPPDATA%\tauri\NSIS` and `Program Files\NSIS`.

## What it leaves on the PC

Everything is the person's own:

- the folder `%LOCALAPPDATA%\Programs\GFiles`, or the one that was chosen, with `GFiles.exe`,
  `bin\gfiles.exe` (the command for the terminal), `rg.exe`, `fd.exe`, `glint-index.exe` (the service for instant search, which is off until it is turned on), the licenses, `uninstall.exe` and
  `GFiles.install.json`, by which the app knows that it is installed
- the shortcut `GFiles` in the Start menu, and one on the desktop if that was ticked on the last page
- the registry keys `HKCU\Software\Musiker15\GFiles` (the folder) and
  `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\GFiles`

A copy that `scripts/install.ps1` put into the same folder is taken over. A newer version goes where the last one is, so the
page for the folder shows only the first time. If a file can't be written, the program from before is put back. An installed Files or Glint stays as it is.

## Switches

| Switch | What it does |
| :--- | :--- |
| `/S` | no window at all |
| `/P` | only a progress bar |
| `/UPDATE` | the app asked for it: wait until it has quit, and leave the shortcuts as they are |
| `/R` | with `/S` or `/P`: start GFiles afterwards, with what follows `/ARGS` |
| `/NS` | no shortcuts |
| `/D=<folder>` | another folder. It comes last, without quotes. A copy in the old one is taken off first, and with it what was turned on for Win+E and folders |

The updater relies on `/P /UPDATE /R /ARGS` and `/S /UPDATE` (`crates/glint-updater/src/installer.rs`), so they stay as they
are.

## Taking it off

The uninstaller has the app give `Win+E` and folders back first (`GFiles.exe --remove-integration`). If that fails it asks
whether to go on, and without a window it stops with 3. It keeps the settings unless the box for them is ticked. The
service for instant search is shared with Glint, so it stays where Glint is installed, and otherwise the uninstaller asks.
Without a window it stays. Something that someone put into the folder isn't touched. If the uninstaller breaks off, everything works as before.

`%LOCALAPPDATA%\Programs\GFiles\uninstall.exe /S` takes it off without a question.

## The files here

| File | What it is |
| :--- | :--- |
| `installer.nsi` | the script. Shortcuts and closing the app are macros of Glint's installer (`crates/glint/installer/utils.nsh`) |
| `words.nsh` | what it says, in English and German. Windows' language decides |
| `art/` | the pictures, at eight scalings. `npm run installer-art` draws them from the logo |

`scripts/test-installer.ps1` tries all of this for real. CI runs it on each pull request.
