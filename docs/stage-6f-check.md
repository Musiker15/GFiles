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

## 2. Rules for a folder

**Rules…** is in the right-click menu of a folder and of the empty space in the one you are in, and in `Ctrl+K`.

- A rule asks for a name, extensions, a kind (pictures, videos, music, documents, archives, programs), a size and an age. What
  is left empty doesn't matter, and all that is given has to fit. A rule without anything is not saved. `*` as the name is
  for every file.
- A name without `*` or `?` fits when it is part of the file's name. `;` separates several.
- The age counts from the day the file came to this folder's drive, or was changed if that was later. An old photo that was
  copied here today is new.
- The files go to another folder, get a new name, or go to the Recycle Bin. New names are made as in **Batch rename**, except
  that `{label}` and `{tags}` aren't there. A file whose name already looks like the pattern keeps it. A pattern with a
  placeholder that doesn't exist, such as `{year}`, can't be saved. A file that lacks what the pattern asks for, such as a
  song without a title, stays as it is.
- A file goes by the first rule that fits. The arrows change the order.
- Files in subfolders are only included when you tick that. Folders themselves are never moved.
- **Preview** shows each file with what would happen. What you untick stays. Nothing is overwritten: a file whose name is
  taken gets a number.
- All of a run is one step for `Ctrl+Z`. A file that has changed since the preview stays where it is, and so does one whose
  place was taken meanwhile. When one file can't be put back, the others still are.
- Files only go to the Recycle Bin where the drive has one, it is switched on and the file fits in. The others stay.
- GFiles makes no folder for a rule. If the folder the files go to isn't there, for example because its drive is away, they
  stay.
- Between two drives, Windows moves the files and may ask something, for example when the other drive is full.

### Rules that run by themselves

**Run by themselves** is off at first, and each folder has its own switch.

- They run only while GFiles does, also in the notification area. GFiles looks about every 20 seconds.
- A file has to stay the same for 30 seconds, and no program may have it open. Half downloads (`.crdownload`, `.part` and
  others) are left alone, and so is the empty file a browser puts beside one.
- A notice says how many files were tidied, with **Undo**. While the window is hidden, an installed GFiles sends a notification of
  Windows instead.
- What you take back stays: the same file isn't tidied a second time unless it changes. That also holds for what you unticked
  in the preview, whether you tidied then or closed the window.
- A file that got its name from a rule isn't renamed again, unless you change the rules of the folder.
- A file that couldn't be moved is tried again after ten minutes.
- A program that is running stays where it is.
- While the window for the rules is open, none run, in any window of GFiles. A run that has already begun is finished. What
  you change in one window holds in all. If two have the rules of the same folder open, the second one shows what the first
  changed instead of writing over it.

### What is left alone

| What | Why |
|---|---|
| A whole drive, the folders of Windows and of programs, an account's own folder | One slip would hit too much. Folders in an account's folder, such as Downloads, are fine |
| Folders with a password | Their files have no Recycle Bin |
| Hidden files and Windows' own | They are rarely meant |
| Files that are only online | Moving them would download them |
| Links | It would be unclear what moves |
| A saved web page with its folder of pictures | It needs that folder beside it |

No rule can move files into the folders of Windows or of programs or into a folder with a password, and no rule can start a
program.

The rules are kept in `rules.json` in GFiles' folder in `%LOCALAPPDATA%`. If the file can't be read, GFiles says so and
doesn't write over it. `rules-done.json` beside it has what the rules did, for the last 10,000 files.

## 3. Still to try

- Rules in the Downloads folder that run by themselves, during a big download in each of the usual browsers.
- A folder with many real photos, on a hard disk and on a network drive.
- A OneDrive folder in which some files are only online.
