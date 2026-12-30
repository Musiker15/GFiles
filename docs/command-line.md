# GFiles in the terminal

`gfiles` opens folders in GFiles from a terminal, says what is open there, and converts and finds files without a window.

```
gfiles .                                 # the folder you are in
gfiles select report.pdf notes.md        # show both, selected
gfiles state                             # what is open and selected
gfiles search tax 2026 --in D:\Papers    # find files by name
gfiles convert *.png --to pdf            # one PDF of all pictures in this folder
```

## Switch it on

| GFiles from | How |
| :--- | :--- |
| the setup, winget | **Settings → Advanced → Use “gfiles” in the terminal**. It puts the folder `bin` beside GFiles into the `PATH` of your account, and nothing else. Terminals that you open after that know the command. Switching it off takes the entry out again, and so does uninstalling |
| Scoop, the Microsoft Store | Nothing to do |
| the portable zip | Start it by its path: `E:\GFiles\bin\gfiles.exe`. A portable copy changes nothing on the PC |

In the folder that GFiles itself is in, `cmd` takes `gfiles` for the app, as it looks there first. Everywhere else it is the
command.

## Commands

| Command | What it does |
| :--- | :--- |
| `gfiles [open] [PATH]...` | Opens each folder in a tab. For a file its folder opens, with the file selected, and an archive opens like a folder. Without a path GFiles comes to the front. `--new-window` gives each folder a window of its own |
| `gfiles select PATH...` | Opens the folder of each file or folder and selects them there, those of one folder together |
| `gfiles state` | Prints the windows with their panes and tabs, the profile and what is selected. A GFiles that has just been started is listed once its first folder is there |
| `gfiles search WORDS...` | Finds files and folders by name, the best matches first. `--in FOLDER` searches below a folder, `--limit` says how many (100), `--hidden` takes hidden ones too. It needs [instant search](instant-search.md). A portable copy that reads the drives itself can answer only while GFiles is open |
| `gfiles convert PATH... --to KIND` | Makes files into another kind, beside the originals. Nothing is replaced: a name that is taken gets a number. `--quality small`, `good` or `best`, `--max PIXELS` and `--no-metadata` are what the dialog has. `Ctrl+C` stops it |

A path can have `*` and `?` in the name of a file: `gfiles select *.log`. Hidden files are left out then. One command opens at most
100 tabs or 20 windows. `select` takes thousands of files.

A place can have its name in Windows instead of a path: `gfiles shell:Downloads`, `gfiles \\nas`.

`gfiles help COMMAND` has all options of a command. If a folder is called like one, write `gfiles open state` or
`gfiles .\state`.

## In scripts

- `state`, `search` and `convert` print JSON with `--json`. New fields can come, and the ones that are there keep their names.
- The exit code is 0 when it worked, 1 when something didn't, and 2 for a command line that makes no sense. What went wrong
  is on the standard error. A search that finds nothing ends with 0.
- The output is UTF-8. Windows PowerShell 5 and `cmd` read what they store in a variable or a file as the old code page of
  Windows, unless you run `[Console]::OutputEncoding = [Text.Encoding]::UTF8` or `chcp 65001` first. PowerShell 7 and Git
  Bash need nothing for that on the screen.
- Control characters in a file's name are printed as `�`, so that a name can't steer your terminal. The JSON has them as they
  are.

This selects the ten newest PDFs below a folder:

```powershell
$found = gfiles search ext:pdf --in D:\Papers --limit 5000 --json | ConvertFrom-Json
gfiles select ($found | Sort-Object modified -Descending | Select-Object -First 10).path
```

## What it says to whom

`gfiles` asks the open windows through a named pipe that only programs of your account can open. Any of them can ask, as they
could read your files anyway. What is in a [folder with a password](locked-folders.md) is left out: `state` only says that one
is open. A GFiles that runs as administrator answers only a terminal that does too.

It isn't a second program with a copy of the code. `gfiles.exe` starts `GFiles.exe --cli` without a window and passes on what
that prints. When you stop it, GFiles.exe stops as well and clears up.
