# Stage 3c: files and folders

Stage 3c brought the actions of Files that GFiles still lacked for files and folders. Which one fits a selection is
decided in one place (`fg-shell/src/file_actions/rules.rs`), which the keys, the menus and the palette all ask. What
Windows has to do is in the new crate `fg-actions`. Glint's crates changed in [patches 71 to 73](glint-patches.md).

| Where | What is new |
|---|---|
| Undo | Redo with Ctrl+Y |
| Making things | Shortcuts to the selection or to anything typed, a folder with the selection in it, any new item from a dialog, data streams |
| Folders | Flattening: the files in the subfolders move up, and empty folders go to the Recycle Bin |
| Installing and running | Fonts, certificates and drivers. As another user, with PowerShell, and a terminal as administrator |
| Pictures and media | Lock screen, slideshow on the desktop, play all |
| Archives | Into a folder of your choice, right here, or smartly. Passwords are asked for first |
| Tags | "Open all" in the sidebar and on the home page |
| Files of GFiles | The log, its folder and the settings file |
| Properties | A page with the data streams of a file |

## 1. Speed

SPEED

## 2. Checked

Each rule has a test, and for those that move, delete or write something the rule was broken on purpose to see its test
fail. What Windows does was checked without doing it: the tests give a stand-in the job and look at what it was asked.

Two mistakes came up when the menus of this PC were read for the names of what they can do:

- Windows has no name for installing a font by which a program could call it. GFiles copies the font and lists it for
  the person who is signed in, as Files does.
- Installing a certificate is missing from the menu as soon as another program opens certificates. GFiles asks Windows
  for it directly.

Not checked yet:

- Any of this on the screen, and the steps that Windows takes over: pinning to Start, the lock screen, the slideshow,
  installing a driver or a certificate, and running as another user.
- The dialogs with a screen reader.

## 3. Where it differs from Files on purpose

- Flattening asks first, says how many files move, and is one step of Undo. Files that would replace another stay.
- Extracting never replaces what is there. What comes is numbered.
- Data streams are in the properties of a file, not between the files of a list.
- Ctrl+Shift+E on several archives gives each its own folder where it needs one.
- Unpinning from Start is missing. Windows has no way for a program to do it.

## 4. Known gaps

- A font that is installed has the name of its file in the list of Windows, as in Files, until it is installed again by
  Windows.
