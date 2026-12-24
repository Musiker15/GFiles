# Stage 3g: the Shelf, libraries and the sidebar

| Where | What is new |
|---|---|
| Shelf | A card at the end of the window that keeps files of any folder, in place of Glint's basket |
| Address | Short names for folders: `@documents` |
| Libraries | One list of everything in all of their folders |
| Sidebar | Sections in the order you want, "Copy" in a folder's menu, icons that folders have of their own, open folders that are read again after something was done, an edge you can move with the keyboard |
| Pins | Folders are pinned to Windows' Quick access, also by dropping them on "Pinned". Groups of panes are pinned too |
| Import from Files | The Shelf and its button, folder aliases |

Glint's crates changed in [patches 84 to 92](glint-patches.md).

## 1. Two mistakes from before

- **"Pin to sidebar" did nothing you could see.** It changed a list of Glint's, while the sidebar shows what is pinned to
  Windows' Quick access. It changes that one now, and File Explorer shows the same.
- **A drop with Shift held on the basket told the other program that its files were moved.** They weren't, and a program
  that hears that may delete its own. No place that keeps no files says so any more.

## 2. The Shelf

- It holds paths, not copies. What was moved or deleted meanwhile leaves it once the window comes to the front.
- "Delete" in its menu deletes the files. The key `Delete` only takes them off the Shelf.
- It is empty at each start, as in Files.
- A window under 700 pixels has no room for it, and the small window in front doesn't show it.

## 3. Folder aliases

As long as nobody changes them, the desktop, documents, downloads, pictures, music and videos have one each, by their
names in the language of GFiles. A name can't have a `\` or `/` in it, and case doesn't matter. An `@` without a matching
alias is a letter like any other, so a folder that begins with one can still be typed.

## 4. Libraries

- A folder of a library that can't be read, on a drive that is away for one, is left out. If none can be read, the tab says
  so.
- Windows has eight seconds to say what is in a library. On one PC it never answered until the next restart.
- A library has no folder sizes and no disk map.
- What is pasted, made or dropped there goes into the folder Windows saves to. A search by name looks in all folders, one
  for text only in that one.

## 5. Checked

Each rule has a test. Pinning is tested against a list of the test's own: no test changes Quick access.

A review of the whole stage by someone who hadn't written it found fifteen things, all fixed. The ones that mattered:

- After a click on the Shelf the list still had the keyboard, so `Delete` deleted the file selected there.
- A short drag inside a library moved the file to its default folder, and whether a drop copied or moved went by the
  drive of the library's file.
- Folders open in the sidebar were watched, and Windows lets nobody rename or move a folder above a watched one. They are
  read again after something was done, and when the window comes to the front.
- When Windows couldn't say what is pinned, the names given to pins were lost.
- Several commands tried to make things in the library's file: a folder with the selection, a shortcut, a terminal.
- `Enter` on a button of the Shelf also opened the folder of the item selected.

On the screen we put files on the Shelf, copied them from there and cleared it, opened a library in the sidebar, moved a
section, widened the sidebar and went to a folder by its short name.

Not checked yet:

- Pinning and unpinning on a PC. It changes Quick access.
- A library with a folder on another PC.

## 6. Where it differs from Files on purpose

- Files shows its Shelf only in builds for its own developers. Here it is a setting like any other, off at first.
- Pins can't be put in another order. Windows has no way to do it but taking all of them out and pinning them again,
  which could lose some.
- Files types the `@` itself on a key. Here the command "Go to a folder alias" does it, and you can give it a key.
