# Stage 6h: search and preview

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 208 on.

## 1. Dialogs with the older look

**Settings → Advanced → Open and Save dialogs** now covers the dialogs from before Windows Vista too. Installers and older
programs still show them. The switch is off until you turn it on, as before.

- **Browse For Folder**: GFiles shows in its place, with what the program wrote over the tree in the strip at the foot.
- **Open and Save As with the older look**: GFiles opens in the folder that the dialog shows. What the program added to its
  dialog, such as a check box, is in the strip.
- A name you leave as the program gave it keeps the extension that Windows hides. In an older dialog that shows a folder on
  another computer it doesn't: GFiles can't tell which folder that is, and gives the whole path.

Windows' own dialog shows where GFiles can't be sure what the program wants:

- the folder tree begins somewhere else than at the desktop or This PC,
- the tree has no box to type a folder into,
- the program put its own words on the button or hid the box for the name,
- the dialog is the oldest kind, with one list for folders and one for files,
- the program runs as administrator.

A program can grey out OK for folders it doesn't want. GFiles gives it such a folder all the same, just as typing one into
the dialog does, and the program has to say what is wrong.

A dialog that answers nothing for a moment, because it reads a large folder or one on a share, is waited for. Glint gave up
on it after half a second.

### Checked

Most of the tests use real dialogs of Windows on a desktop that nobody sees. The review before the merge found one real
fault: with the dialog in Documents, saving to another folder called Documents could end up in the first one. That one, and
the smaller ones beside it, have a test each now.

### Still to try

- An installer that asks for a folder.
- An older program that opens and saves files, best one with options of its own in the dialog.
