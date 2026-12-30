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

## 2. Starting OneDrive

When OneDrive is installed and signed in but not running, its entry in the sidebar says **Off**. The folder opens as always.

- A bar over the folder says that nothing is synced, with **Start OneDrive** in it. The same is in the entry's right-click
  menu.
- Opening a file that is only online says so and offers to start OneDrive, however it is opened: with a double-click, with
  **Open with**, or as an archive. Before, the app for the file reported an error. GFiles asks OneDrive once more before it
  says that, and opens the file if it runs by now.
- Without an account, the entry says **Not signed in**, and a click on it starts OneDrive, which asks for the sign-in itself.
- A personal account and one of a company or a school have an entry each, and each says its own state.

GFiles never starts OneDrive by itself, and reads nothing of an account but where its folder is. There is no such entry where
OneDrive isn't installed or where you hid it in File Explorer. Where a company turned it off, GFiles doesn't offer to start
it.

GFiles asks Windows whether OneDrive takes care of a folder. It looks again each time its window comes to the front, every five
seconds while the bar is shown, and every second while OneDrive starts. If it isn't connected after half a minute, GFiles says
so.

Libraries of SharePoint and Teams that OneDrive syncs under a company's name have no **Off**, as nothing in their entry says that
they are OneDrive's. While an entry says **Off**, its menu has the start and the ways to open the folder, and not the rest of a
folder's menu.

### Checked

The tests connect and disconnect a cloud folder of their own to see what Windows says about it. OneDrive itself wasn't
stopped or started for them.

### Still to try

- Quit OneDrive, look at the sidebar and the folder, start it from there.
- The same with an account signed out, and with a personal and a company account together.
- Open a file that is only online while OneDrive is off.
