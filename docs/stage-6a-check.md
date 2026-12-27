# Stage 6a: faster copying

GFiles now does big copies itself. Until now that ended at 5,000 files or 256 MB, and Windows' copy engine did the rest,
which takes many small files one after another. The work is in Glint's crates
([patches 140 to 143](glint-patches.md)).

| What | How |
|---|---|
| Who copies | The quick way copies what is done in a moment. What is bigger goes to the copy queue, and what is special to Windows |
| Order | One file from each folder in turn, because threads that write into one folder wait for each other |
| Threads | 1 for hard disks and sticks, 2 for network drives, 8 for SATA SSDs, 16 for NVMe SSDs. Of two drives the slower counts |
| Several copies | Side by side if they share no disk and no server, otherwise in their order |
| Names that are taken | Replace it, replace if newer, skip it or keep both |
| Speed limit | One for all copies together, off at first |

## 1. What stays with Windows

- Folders that need an administrator, cloud files, links to folders, encrypted and system files, folders such as Documents,
  and web pages with the folder of their files. If GFiles finds one only while it lists the files, it hands the whole
  copy to Windows.
- Moves to a drive or a server that keeps no streams, such as a stick with FAT32 or exFAT. Windows asks before they are lost.
- Copies into the folder that the item is in, also by another path. Windows gives such a copy a name of its own.
- Everything, once **Copy and move faster** is off.

## 2. What keeps your files safe

- A file is replaced only once its copy is complete. The copy is made beside it, gets the rights of the old file, and then
  takes its name. If the copy fails or is cancelled, the old file is still there and nothing of the copy is left.
- A file of 1 MB or more gets its name only once it is whole. Until then it ends in `.copying`. If GFiles is ended in
  the middle, no half file looks like the newer one.
- A new file never goes over one that appeared since GFiles looked.
- A move deletes the originals at the end. Each one goes only if it hasn't changed since and its copy is there in full size.
- A file is never copied onto itself, whatever path leads to it: a drive that stands for a folder, a junction, or a share
  under another name. Two shares of one server can lead to one file without the server saying so. A move notices that before
  it deletes anything, and leaves the file.
- What Windows couldn't copy on the second try either stays on the list.
- If two items of one copy have the same name, the one that gives way isn't copied, and a move leaves it where it is.

## 3. Checked

- 12,000 files of 4 KB in 40 folders, from one NVMe SSD to another: 46 seconds with Windows' engine, 1 second with GFiles.
- 10,000 such files within one SSD: 5.1 seconds with one thread, 1.7 seconds with 16.
- A copy held to 50 MB/s, a name that was taken, a file that was in use and then went with **Try again with Windows**, and
  the settings, all on the screen.
- A [review from three sides](../CONTRIBUTING.md#risky-changes), and a second one of the fixes. The first found that a move
  onto the same folder by another path deleted the only copy, and five more serious mistakes. The second found that this
  could still happen with two shares of one server, and four more. All of them are fixed and tested.

Not checked yet:

- Hard disks, sticks and network drives. The PC we tested on has only SSDs.
- A drive pulled out in the middle of a copy.

## 4. On purpose

- Only copies that you send to the queue yourself are read back and compared. The others would take twice as long, and
  Windows doesn't do it either.
- If a job needs more room than there is, it stops before it copies anything. What it skips isn't counted.
- On its own drive an item is moved by a new path, so there is no question about newer files.
- The speed limit doesn't hold for what Windows copies.
- The panel opens by itself only once a copy has run for a second or asks something. A copy that went well leaves the list.

## 5. Known gaps

- After a crash, or if another program holds on to it, a file that ends in `.copying` may stay behind. It can be
  deleted. Going on with such a copy is planned for [6c](roadmap.md#stage-6-faster-copying-and-more).
- A power cut can still damage a file that was copied just before it, as with every copy that Windows hasn't written out yet.
