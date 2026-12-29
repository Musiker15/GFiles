# Stage 6f: duplicate files and rules

The parts in Glint's crates are listed in [the patches](glint-patches.md) from 185 on.

## 1. Duplicate files

**Clean up…** has a fifth tab, **Duplicate files**. It finds files with the same content below the folder, whatever their
names.

- GFiles compares the sizes first, then the first and last 4 KB, and reads as a whole only what is still alike. Two files
  are duplicates when their BLAKE3 checksums match.
- Each group is headed by a file's name and says how much it frees. The group that frees the most comes first.
- **Keep: Oldest**, **Newest** or **Shortest path** chooses all the others of every group. A copy often
  has the date of its original. Then the one that was made here first counts as the older one.
- **One always stays.** The last file of a group can't be chosen, and `Ctrl+A` leaves the oldest.
- Before anything goes to the Recycle Bin, GFiles looks whether one that stays is still the same file and hasn't changed since
  it was read, even if a program has put its date back. If not, the group stays, and a message says so. A chosen file that
  has changed stays too. Where Windows itself asks first, as on a drive without a Recycle Bin, the look comes before that
  question.
- With a search in the box above, only what is listed is chosen. **Keep** still leaves the oldest of all files of the group,
  even if the search hides it. `Ctrl+A` then chooses everything that is listed, as the hidden one stays.
- Two files are alike when their content is. What Windows keeps beside it, such as other data streams, isn't compared.

### What is left out

| What | Why |
|---|---|
| Files that are only online | Comparing would download them |
| Files with several names (hard links) | Deleting one name frees nothing |
| Links and empty files | They take up no room |
| Folders with a password | Both copies of the key are needed, and open folders have no Recycle Bin |
| Servers that GFiles shows as folders | Everything would have to be downloaded, and they have no Recycle Bin |
| Windows' folder, hidden folders, `AppData`, `Program Files`, `ProgramData`, `Windows.old` | Programs need their files where they are |
| Build output and package caches | **Developer junk** has them as a whole |

Hidden folders, `AppData`, the program folders and build output are only left out below the folder you look in. If you
start in one of them, it is searched.

Files that couldn't be read, for example because a program holds them open or because their drive can't say which file is
which, are counted in the line under the results.

A hard disk is read by one thread, an SSD by two to eight.

## 2. Still to try

- A folder with many real photos, on a hard disk and on a network drive.
- A OneDrive folder in which some files are only online.
