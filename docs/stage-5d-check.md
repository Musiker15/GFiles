# Stage 5d: folders with a password

How they are used, what protects them and how they are kept is in [folders with a password](locked-folders.md).
`fg-locked` has the encryption, the format and the folder that WinFsp shows. The dialogs are in `fg-shell` (`locked/`),
the rows of the sidebar in `fg-views`. Glint's crates changed in [patches 125 to 128](glint-patches.md).

## 1. What is kept safe

- GFiles itself writes nothing from an open folder to the disk unencrypted. rclone's `crypt` was the first idea for this. It keeps
  files that are open in an unencrypted cache, so the folder has a format of its own.
- The original is deleted only after every file was read back and compared, after a question, and only if nothing in it
  changed since. The same holds for the protected folder when its protection is removed: it is locked first, then
  compared, and it stays when there is anything in it that GFiles can't read, such as a cloud's second copy of a file.
- A half-made copy goes when copying fails or is stopped. Nobody can open it before that.
- One GFiles at a time shows a folder on a PC. Two would write over each other.
- Only the account that opened a folder can use it. While it is open, nobody can move or delete the locked one.
- When a change of the password fails halfway, the old one stays. When the file with the key or its copy is damaged, the
  other one mends it the next time the folder opens.
- Locking asks first while a program has a file open. So does closing the window.
- GFiles leaves names in an open folder out of its session, its history and its views, out of its file of tags and out of
  Windows' recent files. Searches there and folders chosen for other programs aren't remembered either. It makes
  thumbnails there without Windows' cache, and no playable copies of videos, no copies of files in archives and no
  drawings of EPS files.

## 2. Checked

The tests of `fg-locked` look at the bytes on the disk, change some of them, write files in every order, and take a
folder in and out again. Three of them need WinFsp and run in the CI job **servers**: programs work in an open folder,
many use it at once, and a file is moved while a program has it open. The window tests go through making, opening,
locking, protecting, undoing and changing the password, with an ordinary folder in the place of WinFsp's.

A review by reading found ways to lose files when a protection is removed, and files that could be taken for each other
on disks without steady file numbers. Those are fixed, and each has a test that fails without the fix.

Not checked yet:

- The setup of WinFsp started from the dialog, on a PC where Windows asks for an administrator.
- An open folder in the real window, with Office, a video player and an editor working in it.
- A folder in OneDrive while it syncs.
- The dialogs in Arabic and with a screen reader.

## 3. On purpose

- A folder isn't marked in a list as protected: GFiles would have to look into each one.
- The password isn't kept anywhere, also not for the next start.
- Tags and labels in an open folder last until GFiles closes. Kept, they would name the files.
