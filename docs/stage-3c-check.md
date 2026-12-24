# Stage 3c: files and folders

Stage 3c brought the actions of Files that GFiles still lacked for files and folders. Which one fits a selection is
decided in one place (`fg-shell/src/file_actions/rules.rs`), which the keys, the menus and the palette all ask. What
Windows has to do is in the new crate `fg-actions`. Glint's crates changed in [patches 71 to 73](glint-patches.md).

| Where | What is new |
|---|---|
| Undo | Redo with Ctrl+Y |
| Making things | Shortcuts to the selection or to anything typed, a folder with the selection in it, any new item from a dialog, data streams |
| Folders | Flattening: the files in the subfolders move up, and empty folders are removed |
| Installing and running | Fonts, certificates and drivers. As another user, with PowerShell, and a terminal as administrator |
| Pictures and media | Lock screen, slideshow on the desktop, play all |
| Archives | Into a folder of your choice, right here, or smartly. Passwords are asked for first |
| Tags | "Open all" in the sidebar and on the home page |
| Files of GFiles | The log, its folder and the settings file |
| Properties | A page with the data streams of a file |

## 1. Speed

Measured on December 24, 2026 with `scripts/compare.ps1`, while the PC was busy with other work, so all numbers are higher
than usual and vary a lot:

| Warm start, median of 7 | Glint | GFiles |
|---|---|---|
| Into a folder | 321 ms | 340 ms |
| With the info pane | 321 ms | 333 ms |
| With five tabs | 339 ms | 302 ms |

Nothing of this stage runs at the start or while a list scrolls. Which actions fit is worked out when a menu or the
palette opens.

## 2. Checked

Each rule has a test, and for those that move, delete or write something the rule was broken on purpose to see its test
fail. What Windows does was checked without doing it: the tests give a stand-in the job and look at what it was asked.

A review of the whole stage found eight faults the tests had missed. All are fixed:

- Undo of a flattened folder failed on drives without a Recycle Bin, and with saved web pages, whose folder Windows
  moves along with the page. Files now move by their names alone, and Undo makes the folders again.
- With copies sent to the queue, or another copy going on, Undo of a flattened folder or of a folder with the selection
  took back too much or too little.
- When not everything could move, nobody was told.
- A redo that skipped something said it was done, and what it did couldn't be taken back.
- "Run with PowerShell" ran `a1.ps1` instead of `a[1].ps1`, because brackets stand for letters there.
- The terminal for administrators was started by its name alone, which Windows looks for in the current folder first.

Two mistakes came up when the menus of this PC were read for the names of what they can do:

- Windows has no name for installing a font by which a program could call it. GFiles copies the font and lists it for
  the person who is signed in, as Files does.
- Installing a certificate is missing from the menu as soon as another program opens certificates. GFiles asks Windows
  for it directly.

On the screen we made shortcuts, folders with the selection and items from the dialog, flattened folders and extracted
archives, one of them with a password, and took each of these back but for the last. A wrong password is refused. We also
looked at the menus and at the page with the data streams.

Not checked yet:

- The steps that Windows takes over: pinning to Start, the lock screen, the slideshow, installing a driver or a
  certificate, and running as another user. They change the PC they run on.
- The dialogs with a screen reader.

## 3. Where it differs from Files on purpose

- Flattening asks first, says how many files move, and is one step of Undo. Files that would replace another stay.
- Extracting never replaces what is there. What comes is numbered.
- Data streams are in the properties of a file, not between the files of a list.
- Ctrl+Shift+E on several archives gives each its own folder where it needs one.
- Unpinning from Start is missing. Windows has no way for a program to do it.

## 4. Known gaps

- A folder that flattening removed comes back with its attributes, but not with rights of its own.
- Files that only an administrator may move stay where they are, and GFiles says so. It doesn't ask for one.
- If you cancel the question for a password, the other archives that need one aren't extracted either.
- A font that is installed has the name of its file in the list of Windows, as in Files, until it is installed again by
  Windows.
