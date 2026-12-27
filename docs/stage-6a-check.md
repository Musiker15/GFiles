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
- Moves to a drive with FAT32 or exFAT. Such a drive has no room for a file's streams, and Windows asks before they are lost.
- Everything, once **Copy and move faster** is off.

## 2. What keeps your files safe

- A file is replaced only once its copy is complete. The copy is made beside it, gets the rights of the old file, and then
  takes its name. If the copy fails or is cancelled, the old file is still there and nothing of the copy is left.
- A new file never goes over one that appeared since GFiles looked.
- A move deletes an original only after its copy, and only if the original hasn't changed since.
- If two items of one copy have the same name, the one that gives way isn't copied, and a move leaves it where it is.

## 3. Checked

MEASURED

## 4. On purpose

- Only copies that you send to the queue yourself are read back and compared. The others would take twice as long, and
  Windows doesn't do it either.
- On its own drive an item is moved by a new path, so there is no question about newer files.
- The speed limit doesn't hold for what Windows copies.
- The panel opens by itself only once a copy has run for a second or asks something. A copy that went well leaves the list.
