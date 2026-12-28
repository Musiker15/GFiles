# Stage 6c: drives

Until now a USB hard disk couldn't be ejected while GFiles showed one of its folders, or while instant search had an index
of it. The work is in Glint's crates ([patches 150 to 153](glint-patches.md)), the buttons are in GFiles' own.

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

## 2. What to know

- A video that plays in GFiles is open. Close it first. A document that another program shows in the preview is closed when
  you eject the drive in GFiles, but not when you do it elsewhere.
- When a program checks or formats a USB disk, the service lets go of it for that time. For disks inside the PC it doesn't.
- An ejected disk that is plugged in again is searched by the index within a minute.
- When a disk is pulled out, the service doesn't save its index, as the last changes may not have been read. The next time
  it starts from the index saved before and reads the changes since from the disk.
- A disk in a Thunderbolt or USB4 case can say that it is an NVMe disk inside the PC. Then it has no button, and is ejected
  in the taskbar. Tabs and the service let go of it there too.

## 3. Checked

The tests on GitHub make a small virtual disk and have Windows remove it for real:

- with a watched folder on it,
- with the search service following it, first refused because of an open file, then allowed. The saved index has the file
  that was written last,
- with a program that locks the volume. That only tests that GFiles hears of it, as the virtual disk isn't a USB disk.

## 4. Still to try

- [ ] A real USB hard disk with an open tab: eject it in GFiles, in File Explorer and in the taskbar.
- [ ] The same during a copy to it.
- [ ] A USB hard disk with two partitions.
- [ ] A stick, and a card in a reader.
- [ ] Pull a disk out, plug it in again and press `F5`: the tab shows new files by itself again.
