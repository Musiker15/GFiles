# Stage 7c: folders

## 1. A color and a sign

- **Folder icon…** is in the right-click menu of a folder under **More**. It offers twelve colors and 47 signs. Type a word, such
  as `tree`, to look through all the signs there are. Their names are in English.
- The top of the dialog shows the folder as it will look, large and as it is in a list.
- **From a file…** opens the page **Customize** of the folder's properties, with the icons of Windows, of programs and of `.ico`
  files. **Remove icon** gives the folder its plain look back.
- `Ctrl+Z` takes each change back, also one that was made in the properties. `Ctrl+Y` does it again.

## 2. What is written into the folder

- The icon is a hidden file in the folder, such as `.gfiles-folder-3b82f6-star.ico`. Windows writes its name into the folder's
  `desktop.ini`, as it does for an icon that is chosen in File Explorer. Everything else in that file stays.
- The name has no path in it, so the icon goes along when the folder is moved, copied or renamed.
- When the folder gets another icon or none, the hidden file goes.
- The folder keeps its date. It is 10 milliseconds later, because File Explorer wouldn't look at the folder again otherwise.
- Icons that Glint drew are known by their names and treated the same.
- If another program changed the folder's look since, or another folder has its name now, `Ctrl+Z` leaves it alone and GFiles
  says so.
- If something goes wrong halfway, such as a full disk, GFiles puts back what was there.

These folders can't have one, and the dialog and the properties say so: drives, links to folders, folders that are only online, and Windows' own
folders such as Documents, whose icon and name come from Windows.

**Flatten folder** no longer moves the files that say how a subfolder looks, also an icon file of your own in it. A subfolder with an icon of its own stays, even if
nothing else is in it any more.

## 3. To look at by hand

- [ ] A folder with a color and a sign in GFiles and in File Explorer, in the list, as large icons and in the sidebar.
- [ ] The same on a USB stick, on a network drive and in OneDrive.
- [ ] Rename the folder, move it to another drive and copy it.
- [ ] Change it while a window of File Explorer shows it. File Explorer can take a second.
- [ ] The dialog with the keyboard alone, and at a large text size.

## 4. Known gaps

- Servers that GFiles shows as a drive weren't tried. If such a drive doesn't keep the marks of files, GFiles says that the icon
  couldn't be written, and leaves the folder as it was.
- The color is one of twelve. There is no color wheel.
