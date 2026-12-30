# Stage 6i: platform

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 220 on.

## 1. RAR archives without UnRAR

RAR archives are read with [rars](https://github.com/bitplane/rars) in place of RARLAB's UnRAR. It is written in Rust and has
an open source license, which UnRAR's isn't. The switch is Glint's, and so are most of its tests.

- The reader runs where UnRAR did: in a process of its own that can't change your files or start other programs, and may use
  5 GB of memory.
- What GFiles could read before, it still reads: RAR 4 and 5, solid, split into parts, and with a password.
- A symbolic link in an older RAR opens as a small file that holds where it points. It couldn't be read before.
- A later part of a split archive lists the files that go on in it when the first part isn't there, and says why they can't
  be read. The list was empty before.

### Measured

147 crates from crates.io, 21,497 files and 881 MB, packed three ways with WinRAR 7.30. The times are the median of three
runs that read everything, on the development PC. The files and bytes were the same each time.

| Archive | UnRAR 7.1 in GFiles 0.4 | rars 0.13.6 |
| :--- | ---: | ---: |
| Compressed | 5.2 s | 0.75 s |
| Solid | 2.6 s | 0.53 s |
| Stored | 12.3 s | 0.33 s |
| Only its list (compressed) | 0.08 s | 0.03 s |

These are the two libraries alone, without the process around them. Glint measured a solid RAR 5 that took 40% longer than
with UnRAR, so there are archives that are slower now.

### Still to try

- Your own RAR archives, old ones and some with a password among them.

## 2. The command line

[command-line.md](command-line.md) describes the command `gfiles`. It is in `fg-cli` and `fg-console`, and
`fg-shell/src/terminal.rs` answers it in a window.

- `bin\gfiles.exe` is a console program of half a megabyte. It starts `GFiles.exe --cli` and passes on what that prints,
  since a terminal doesn't wait for a program without a console or show what it says.
- Each window answers on a named pipe of its own. Only the same account can open it, and only with the same rights if GFiles
  runs as administrator. `gfiles` looks at who owns the pipe before it says anything.
- Of a folder with a password, `state` says that one is open and nothing else.
- The switch in the settings writes the `PATH` of the account. Entries with variables, quotes or nothing between two
  semicolons stay as they are written.
- The setup, the portable zip, Scoop and the package for the Microsoft Store all carry the command. The setup's and the
  package's are tried on CI's machine at every pull request, with a real window.

A question to an open window took 0.07 s here with a debug build.

### Still to try

- `gfiles` in Windows Terminal, `cmd` and Git Bash, and `Ctrl+C` during a long conversion.
- The switch in the settings of an installed copy.

## 3. Windows on ARM

- A release has a setup, a portable zip and a package for the Microsoft Store for ARM as well. The files for x64 keep their
  names. winget and Scoop take the one that fits the PC.
- An installed x64 GFiles on an ARM PC takes the setup for ARM as its next update, once it is newer than 0.4.0. Folder,
  settings, tabs and tags stay.
- The setup for ARM says so on another PC and installs nothing.
- Two places had to change in the code itself: the assembly that wipes the stack after a password, and which programs
  are downloaded ([tools](tools.md)).
- CI runs all tests on GitHub's ARM machine after each merge, with real connections through rclone and WinFsp. It also
  installs the setup and the Store package there.

### Still to try

- All of it on a real ARM PC, above all the graphics, right-click menus and previews of other programs, and sleep.

## 4. Languages

- French, Italian, Portuguese (Brazil) and Hebrew are in the choice under **Settings → General**, and GFiles takes the first
  of Windows' languages that it has. Portuguese from Portugal isn't taken for Brazilian.
- GFiles' own texts have catalogs of their own in `locales/gfiles/`, in every language.
- `node scripts/i18n.mjs status` finds every text translated, with the placeholders and count forms its language needs, and
  tests go through menus, the preview, the palette and the status bar in every language.
- The setup, the Store package and the text for the Store page have French and Italian.

### Still to try

- Somebody who speaks it reads French, Italian, and the new texts of the other languages.
- The window in Hebrew, mirrored, on a real screen.
- French and Italian have to be added to the Store page in Partner Center by hand once. After that the script fills them.
