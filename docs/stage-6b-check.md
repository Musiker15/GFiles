# Stage 6b: archives

Until now GFiles packed everything on one core and unpacked one file after another. The work is in Glint's crates
([patches 144 to 148](glint-patches.md)). Sections 1 to 5 are about packing and unpacking, section 6 is about changing
what is inside an archive.

| What | How |
|---|---|
| Packing | Zip, 7z and tar.gz on all cores. A tar.zst stays on one, because its library knows no other way |
| Unpacking | A zip, and a 7z with several blocks, by several threads. From anything else, files of up to 1 MB are written by several |
| Hard disks and sticks | One file at a time, as in [6a](stage-6a-check.md). More threads make them slower |
| **Compress to → With options…** | Name, format, how hard to pack, password and parts. It takes the place of **With a password…** |
| Parts | A zip or a 7z of 25 MB, 100 MB, 4 GB for FAT32, or a size of your own |

## 1. What stays as it was

- What was packed is an ordinary zip, 7z, gzip or tar. Nobody needs GFiles to open it.
- A file that can't be read is left out and named. If a file gets shorter while it is packed, a tar stops, and a zip or a
  7z takes it as it is then.
- Every file is checked against its checksum when it is unpacked, and all limits against bombs hold.
- When packing or unpacking fails or is stopped, nothing is left, and no part either.

## 2. What to know

- A 7z packed hard needs much memory for each thread. GFiles starts only as many threads as fit into half of the memory
  that is free.
- In a 7z every file is a block of its own. Damage costs one file and not all of them, and several threads can unpack it.
  Many small files that are alike get a little bigger that way.
- Files over 16 MB in a zip with a password are packed on one core.
- File Explorer opens no archive in parts. The dialog says so.
- Nothing can be added to an archive in parts.
- Names with letters beyond ASCII are marked as UTF-8 in a tar. Windows' own `tar` got them wrong before. It leaves out
  names with letters that the PC's code page doesn't have, such as Japanese ones on a German PC. 7-Zip and GFiles take
  them.
- A password with letters like ä isn't taken for a zip, as 7-Zip couldn't open it.
- When two files of one name come from different folders, the second gets a number.

## 3. Checked

125 MB of source code and pictures in 1,772 files, on an SSD and 16 threads:

| | Packed in | To | Unpacked in |
|---|---|---|---|
| zip | 0.4 s | 41 MB | 1.2 s |
| zip with a password | 1.6 s | 41 MB | not measured |
| 7z, fast | 0.9 s | 34 MB | 1.6 s |
| 7z, normal | 6.8 s | 30 MB | 1.6 s |
| tar.gz | 0.5 s | 40 MB | 1.3 s |
| tar.zst | 1.3 s | 56 MB | 1.7 s |

- 7-Zip tests all of them without an error, those with a password and in parts too. What .NET makes of the zip, and
  Windows' `tar` of the 7z and the tar.gz, is the same as what went in, with umlauts in the names.
- The dialog, on the screen.
- A [review from three sides](../CONTRIBUTING.md#risky-changes). It packed 70,000 files, went past the 4 GB limits,
  damaged archives and stopped 240 times in the middle, and lost no data. It did find that **Stop** took up to 226
  seconds to work on a 7z, that 7-Zip couldn't open a zip whose password had an umlaut, that an archive of 1,000 parts
  or more didn't open, and that a split archive was unpacked into a folder with a wrong name. These and the smaller
  mistakes are fixed, and the serious ones have a test.

Not checked yet:

- Hard disks, sticks and network drives. The PC we tested on has only SSDs.
- A disk that runs full while packing.

## 4. On purpose

- A 7z packed hard takes long. **Fast** is seven times as fast here, and the archive is only 4 MB bigger.
- Packing runs at a low priority, so that the PC stays usable.

## 5. Known gaps

- An archive in parts that lies in another archive has to be copied out first. GFiles says so.
- After a crash, an unfinished archive may stay behind. It can be deleted.

## 6. Changing what is inside

A zip, a 7z and a tar, compressed ones too, take new files and folders, and what is in them can be deleted and renamed.
[Changing an archive](archives.md#changing-an-archive) says how it works.

What to know:

- The new archive is written beside the old one and read back before it takes its place. That needs room for a second one.
- A compressed tar is packed again as a whole. In a zip and a 7z, what stays is copied as it is.
- There is no Recycle Bin in an archive and no Undo for a change. Deleting always asks first.
- What goes in is always a copy, also after **Cut** and with `Shift` held.

Checked:

- Archives of 125 MB with 1,772 files, each changed four times: a new file, one deleted, a new folder, and the top folder
  renamed. A change takes 0.1 seconds in a zip or a 7z, 0.7 in a tar.gz and 1.7 in a tar.zst. 7-Zip finds no error, and
  every other file is the same as before.
- The same with archives that 7-Zip had encrypted, a 7z with hidden names and a zip with the old encryption among them.
  Afterwards every file in them is still encrypted, and a wrong password opens none.
- On the screen: a new folder with its name typed, the question before deleting, and both menus. 7-Zip then saw in the zip
  what the window showed.
- A [review from three sides](../CONTRIBUTING.md#risky-changes) with archives of 7-Zip, Python, GNU tar and Windows' tar.
  When a change was stopped or failed, or another program held the archive, the old one was always still there. Two
  mistakes were serious: every change damaged a zip packed with LZMA for 7-Zip, and of two changes at the same moment one
  could be lost. The others were smaller, like **Stop** not being heard while the new archive was read back, and new files
  in an emptied archive with a password not being encrypted. These are fixed and have a test. A second look at the fixes
  found four small gaps, which are closed too.

Not checked yet:

- A full disk, network drives, OneDrive, and an archive behind a symbolic link.
- A 7z of more than 4 GB.

On purpose:

- These stay as they are: RAR, CAB and MSI, archives in parts or in another archive, and files that are only a zip inside,
  such as Word documents.
- Several items at once can't be renamed in an archive.

Known gaps:

- What stays in a zip loses three details that hardly any program looks at: whether an entry is marked as text, which
  program made it, and a date that is none, which becomes 1980.
- When another program, or a second GFiles, puts its version of an archive in place in the same instant as GFiles, one of
  the two changes can be lost, though both say that they are done. That instant is about 2 ms long. One GFiles makes its
  changes one after the other.
- GFiles remembers a password by the path of the archive until it is closed. An empty archive that takes the place of one
  with a password gets it too.
- **Stop** can take a few seconds to be heard while tens of thousands of files are being gathered.
