# Stage 6g: dragging

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 191 on.

## 1. Files without a path

An attachment in a mail or a picture in a web page isn't a file on the disk yet. Its program makes one when you let go of it
or paste it.

- Drag it onto a folder: in the list, the tiles or the columns, in the sidebar, on the home page, on a tab or in the
  address bar. An archive that GFiles can change takes it too. The Recycle Bin and the Shelf don't.
- **Ctrl+V** and **Paste files** do the same with what was copied: attachments, files in a Remote Desktop window, or files
  in a ZIP that File Explorer shows.
- It is always a copy, whatever key or button you use.
- A notice shows the progress when it takes a moment, with **Stop**. A few programs, older ones above all, don't let go of
  the drag until all is written.
- If a name is taken, the usual question comes. `Ctrl+Z` takes the copy back.
- What can't be had is named with the reason, and the rest comes anyway.

### What GFiles doesn't trust

The other program chooses the names, so they are treated like the names in an archive.

- A name can't lead out of the folder or to another drive. Characters that Windows doesn't allow are replaced.
- Two attachments with the same name both come, the second one with a number.
- The files are marked as from the internet, so Windows warns before one is opened. When the program says where they are
  from, that counts instead.
- Files from a Remote Desktop and from a ZIP in File Explorer are marked only when the program says so.
- An archive has no place for the mark, so files dropped into one don't keep it.
- A name that names nothing, such as `..`, is reported, and the rest comes.

### Dragging out and in

- Files that you let go right after they reach a folder land in it.
- A GFiles window that lies behind another one stays there while you drag files out of it. A click without a drag brings it
  to the front.

## 2. Out of the Recycle Bin

- Drag an item onto a folder: in the sidebar, on a tab, in the address bar, on the home page, or in the other half of a
  split window. Or cut it and paste it. It is there under its old name.
- `Ctrl+Z` puts it back in the Recycle Bin, not in the folder it was deleted from.
- A taken name brings the same question as **Restore**.
- A stick or a network drive has no Recycle Bin, so GFiles asks first.
- **Copy** still says that it doesn't work there, and what does. File Explorer and other programs don't take a drag, and
  they have nothing to paste.

## 3. Phones, cameras and players

- Plug a phone in. It shows in the sidebar, on the home page and in This PC, and goes away again when you unplug it. A tab
  that shows it goes to This PC then.
- A locked phone shows "Nothing to show yet" and what to do on it. Once it is unlocked and allows file transfer, its
  storages come by themselves.
- Its folders open with thumbnails, previews and all views.
- Copy, paste and drag from the phone to a folder and back. Rename, and make a folder.
- Moving within the phone copies first, checks the copy and then deletes the original.
- Deleting always asks, with `Delete` and `Shift+Delete`, whatever the settings say. `Ctrl+Z` can't bring it back.
- What needs a file on a disk isn't offered there: search, tags, folder sizes, packing, comparing, rules, Clean up, folders
  with a password, the terminal, Git, new files, and pinning to the sidebar.
- **Open** and **Open with…** give the app a copy, so what you change in it doesn't go back to the phone.
- `This PC\Pixel 8\DCIM`, as File Explorer writes it, opens in the address bar.

## 4. Still to try

- An Android phone and an iPhone, locked and unlocked: list a big photo folder, copy it to the PC, and unplug the phone
  halfway through a copy.
- Move a folder with subfolders within an Android phone, and count what is in it before and after.
- Move a few photos from the PC to the phone and back. The originals go once the copies are whole; a message that a copy
  differs from its original, though it doesn't, would mean that the phone gives wrong sizes.
- Put a file of the PC and a photo of the phone on the Shelf, select both and delete them. Windows asks about the photo, and
  the file is in the Recycle Bin.
- Scroll through a folder with photos on the PC while a big copy to the phone runs: the thumbnails come as ever.

- Outlook, the classic and the new one: an attachment, several at once, a whole mail.
- Edge, Chrome and Firefox: a picture and a link.
- Remote Desktop: a big file and a folder, copied there and pasted here, and **Stop** halfway.
- A ZIP in File Explorer: copy a folder in it and paste it.
- An item out of the Recycle Bin onto the desktop, into File Explorer and into a mail: none of them takes it.
- Drag files out of a GFiles window that lies half behind another one, with the mouse and with a pen.
