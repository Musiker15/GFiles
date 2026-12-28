# Stage 6c: drives

Until now a USB hard disk couldn't be ejected while GFiles showed one of its folders, or while instant search had an index
of it. And a copy that was cut off had to begin anew. The work is in Glint's crates
([patches 150 to 155](glint-patches.md)), the buttons for ejecting are in GFiles' own.

## 1. Ejecting

Windows asks every program that registered for a drive before it removes it, and refuses when something on it is still open
afterwards. GFiles and its search service now answer that question. It doesn't matter who ejects the drive: GFiles, File
Explorer or the taskbar.

| Who has something open | What happens |
|---|---|
| Tabs, which watch their folders | The folders are closed. Once the drive is gone, the tabs show **This PC**. If it stays, they are watched again a second later |
| The search service | It saves the index of the drive and closes the drive, for which Windows waits up to 20 seconds |
| A copy from or to the drive | The drive stays, and GFiles says why |

- The button is in the sidebar and on the home page, **Eject** in the drive's menu. Sticks, cards, discs and USB hard disks
  have it, disks inside the PC don't.
- A USB disk with several partitions goes as a whole.
- When a drive was pulled out without being ejected, its tabs stay where they are. It is often back in a moment.

## 2. Going on with a copy

Each copy or move that GFiles does itself writes down how far it is. The file is in
`%LOCALAPPDATA%\dev.musiker15.gfiles\copies` and goes when the copy ends. When GFiles finds one at the start, the copy was cut
off, and the panel offers **Continue** and **Discard**.

| What it finds | What it does |
|---|---|
| A copy that is as it was made | It isn't copied again |
| The same, in a move or after a restart of Windows | It is compared with its original first: in a move every copy, in a copy those of the last ten minutes |
| A file half-copied | It is copied anew |
| An original that was changed since | It is copied again |
| A copy that was changed since | It stays, its original too, and the panel says so |
| Another file where a copy should go | The panel asks, also when the answer before was the same for all |
| Another drive under the same letter, or none | The copy waits, and the panel says which drive it needs |
| Not enough room any more | The copy waits, and the panel says so |

- A file counts as half-copied when nothing is in it that its original doesn't have: it begins like the original, and the
  rest is missing or zeros. Dates and names don't decide that. Everything else may be somebody's work, and stays.
- An answer about a name that is taken is written down at once and still holds. When the file there was changed since,
  the panel asks again. When it is changed later still, just before its turn, it stays and is on the list of what wasn't
  copied.
- A move deletes no original before all its files are copied. If it was cut off while it deleted them, it goes on with
  that.
- When a disk is pulled out during a copy, the copy waits too. Plug it in again and choose **Continue**. What was copied in
  the ten minutes before is compared then.
- **Discard** keeps what is copied and deletes only the files half-copied.
- When you close GFiles during such a copy, the question says that it can go on later.

This isn't written down, and so can't go on: short copies, what Windows copies, copies from or to a connection (a server
or a cloud) or a folder with a password, copies of a folder together with something in it, and packing. Copies from or to a
network folder are. A big file that was cut off begins anew.

Three limits:

- When a move wasn't checked after copying and the power goes while the originals are deleted, a copy may not be on the disk
  yet. It is the same with a move in File Explorer. With the check, each copy was read from the disk before.
- After a copy that was cut off, Undo takes back the files one by one. The folders it had made stay, empty.
- Comparing goes file by file. A move of very many small files takes a while to go on.

## 3. What to know

- A video that plays in GFiles is open. Close it first. A document that another program shows in the preview is closed when
  you eject the drive in GFiles, but not when you do it elsewhere.
- When a program checks or formats a USB disk, the service lets go of it for that time. For disks inside the PC it doesn't.
- An ejected disk that is plugged in again is searched by the index within a minute.
- When a disk is pulled out, the service doesn't save its index, as the last changes may not have been read. The next time
  it starts from the index saved before and reads the changes since from the disk.
- A disk in a Thunderbolt or USB4 case can say that it is an NVMe disk inside the PC. Then it has no button, and is ejected
  in the taskbar. Tabs and the service let go of it there too.

## 4. Checked

The tests on GitHub make a small virtual disk and have Windows remove it for real:

- with a watched folder on it,
- with the search service following it, first refused because of an open file, then allowed. The saved index has the folder
  that was made last,
- with a program that locks the volume. That only tests that GFiles hears of it, as the virtual disk isn't a USB disk.

Other tests end a copy at every line it wrote down, and one kills the process in the middle of a copy and of a move. Each
time all files have to be there afterwards. More of them cut a copy off twice, zero or shorten copies as a power cut can,
and change files in between.

## 5. Still to try

- [ ] A real USB hard disk with an open tab: eject it in GFiles, in File Explorer and in the taskbar.
- [ ] The same during a copy to it.
- [ ] A USB hard disk with two partitions.
- [ ] A stick, and a card in a reader.
- [ ] Pull a disk out, plug it in again and press `F5`: the tab shows new files by itself again.
- [ ] A big copy to a USB disk: pull the disk out, plug it in and go on.
- [ ] End GFiles in the Task Manager during a copy, and once restart the PC, with files that aren't important.
