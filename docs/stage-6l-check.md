# Stage 6l: what had no date yet

What is in Glint's crates is in [the patches](glint-patches.md), from 253.

## 1. MSI packages and locked drives

- **MSI packages.** A right click on a single `.msi` has **Install package**. **Repair package** and **Uninstall package** are
  there too if Windows says that the product in this package is installed. A package of another big version of the same
  program is usually another product to Windows, so it only has the first. One of a small update can be the same product: then
  all three are there, and Windows' installer says so if it needs the package it was installed from. Everything after that is
  Windows' installer with its own windows, its questions and its administrator prompt. Nothing is done silently. If reading
  the package takes longer than 80 milliseconds, the menu opens without those two rows and has them the next time. They can be
  switched off in **Settings → General → Customize the context menu**. The command palette has all three for any package.
- **Drives locked by BitLocker** say **Locked** where the space would be. Every way to open one leads to Windows' window for
  the password: the sidebar, the home page, the address bar, a new tab, Back, or a folder deep inside. Only one such window is
  open for each drive, and the place you asked for last opens. When it closes, GFiles looks whether the drive is open and goes
  there, unless you have gone somewhere else in that tab. A folder that is only read again asks for nothing and says that it
  is locked. So does a locked drive without a letter, one mounted in a folder, or one of another computer: Windows' window
  isn't for those. If it was unlocked in File Explorer, GFiles notices once you open it.
- **Tabs from the last time** on a drive that is locked don't ask for the password at the start. They show your profile
  folder, a notice says why, and the next start tries again.
- **Not included:** locking a drive again, and patches (`.msp`).

To look at by hand:

- [ ] A stick with BitLocker: plug it in, look at the sidebar and the home page, open it, type a wrong password, close the
      window, open it again and type the right one.
- [ ] Open a folder on it from the address bar while it is locked.
- [ ] Open it in a new tab, and from the menu of the drive in File Explorer.
- [ ] Open it, go somewhere else, pull it out, plug it back in and press **Back**.
- [ ] Pull it out while Windows asks for the password.
- [ ] A small MSI package: install it, look at the menu again, repair and uninstall it.
- [ ] An MSI package from the internet: Windows warns about it as it does in File Explorer.

## 2. Tabs at the side

- **Settings → Appearance → Tabs** has **At the top**, as before, and **At the side**. There is a command for it too, which has
  no key until you give it one in **Settings → Keyboard shortcuts**.
- At the side, the tabs stand below each other in a column at the far left (at the right in Arabic and Hebrew). They do all that
  they do at the top: pin, rename, drag to another place or into a window of their own, take dropped files, their menu, the list
  of all tabs and closing with the middle button. The menu says **Close tabs above** and **Close tabs below**.
- The edge of the column is dragged, or moved with the arrow keys. Made very narrow, it shows only the icons, and a tab's name
  is in its tooltip. The width is kept for the next start.
- A thin row stays at the top to drag the window by, with the profile and Windows' buttons.
- Where the window gets narrow, the column does too, down to the icons, so that the files keep their room. In a window that is
  narrower still, in compact mode and in the dialogs of other programs, the tabs are at the top as before.

To look at by hand:

- [ ] Drag a tab up and down, past the pinned ones, out of the window and back.
- [ ] More tabs than fit: the wheel scrolls them, also while a tab is dragged.
- [ ] Two screens with different scaling: move the window from one to the other, then drag a tab across.
- [ ] In Arabic or Hebrew: the column is at the right, and its edge follows the mouse.
- [ ] Make the window small and large again, and use compact mode.

## 3. Previews in windows of their own

- **Quick Look** has a button for it, and the menu of the preview pane a row: **Open in a window of its own**. Files on a disk
  have it, folders and what is in an archive don't.
- The window stays with its file while you go on in the list. About once a second, GFiles looks whether the file was written to,
  moved or renamed, and shows it as it is then. A move is followed on the same drive. Once the file is deleted or its drive is
  gone, the window says so and keeps what it showed.
- The pin in the title bar keeps the window in front of all others. `Escape` or `Ctrl+W` closes it.
- A file has one window: asked for again, it comes to the front. Twelve can be open at once. They close with GFiles and don't
  come back at the next start. While GFiles goes on in the notification area, they stay.
- A file in a folder with a password: its window closes when the folder is locked. So does that of a file on a drive that is
  ejected. A video or song that is open can't be overwritten by another program until its window is closed.
- Windows' own previewers, such as Word's, show one file at a time. The window you use has it, and the others show a card until
  you click into them.

To look at by hand:

- [ ] A picture, a video, a PDF file and a text file side by side while you go on in the list.
- [ ] Save the text file in an editor and watch the window. Rename it, move it, delete it, put it back.
- [ ] Two Word documents in two windows, and a third in the preview pane.
- [ ] The pin, with another program in front.
- [ ] A file on a stick: pull the stick out and plug it back in. Eject the stick while a video on it plays in a window.
- [ ] Two screens with different scaling: move a window from one to the other.
