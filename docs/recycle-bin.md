# The Recycle Bin

GFiles shows the Recycle Bin as a place of its own. It opens from the sidebar when it is pinned there, and when you type `Recycle Bin` in the address bar, or `shell:RecycleBinFolder`, File Explorer's name for it. It lists what your account deleted on every drive, as File Explorer's Recycle Bin does, with the name each item had, the folder it was deleted from (**Deleted from**), when (**Date deleted**, which sorts as dates do), and its size. A folder's size is everything that was in it.

## Where it comes from

Windows keeps each deleted item as a file or folder named `$R…` in the hidden `$Recycle.Bin\<your account's SID>` folder of its drive, next to a `$I…` record with the same ending, which holds the path it was deleted from, when, and its size. GFiles asks the shell for the Recycle Bin's items, every drive's (and those of a folder like Documents that's kept on another drive or a server), then reads each one's `$I` record: version 1 from Windows Vista to 8.1, version 2 from Windows 10 on. An item without a readable record isn't listed; File Explorer leaves it out too.

Nothing watches the Recycle Bin. GFiles reads it again after it deletes, restores or empties anything, and with `F5`.

## Restoring

**Restore** moves each item from its `$R` path back into the folder it was deleted from, under its name, through Windows' own file engine, the way Undo after a delete does. A name that's taken there gets Windows' *Replace or Skip* dialog. If the folder it was deleted from is gone, it's made again first, as File Explorer does. The item's `$I` record goes once it's back. **Undo** (`Ctrl+Z`) recycles what was restored.

## Restoring to another folder

Drag items out of the Recycle Bin onto a folder in GFiles, or cut them (`Ctrl+X`) and paste them there (`Ctrl+V`). They are restored into that folder under the names they had, instead of the folder they were deleted from. It is always a move, whatever key you hold. If a name is taken, GFiles asks as **Restore** does.

**Undo** puts them back in the Recycle Bin. A stick or a network drive has none, so there GFiles says beforehand that `Ctrl+Z` can't put them back, and keeps no step for it.

An archive, the Shelf and **Paste as link** don't take items of the Recycle Bin. On the clipboard and in a drag, GFiles offers them in a format of its own, so other programs see nothing that they could take.

## Deleting for good

`Delete` in the Recycle Bin, or **Delete for good**, asks first in GFiles' own dialog, naming what goes (Windows' dialog would name each item by its `$R` file). Then each `$R` file or folder is deleted through Windows' file engine, and its `$I` record after it. Nothing takes this back.

**Empty the Recycle Bin** asks once, in GFiles. Windows then empties every drive's bin and shows its progress without asking again, and GFiles reads what's left.

## What doesn't happen there

What's in the Recycle Bin isn't opened (`Enter` shows it in Quick Look), renamed or copied where it is. It can't be dragged into other programs either: they would get it named as Windows keeps it (`$RXXXXXX.ext`). Restore it first, then use it like any other file. Nothing is pasted or made in the Recycle Bin, and files dropped on it are deleted, as in File Explorer. Folder sizes, disk usage, Git, text search and the terminal leave it out, and it isn't added to folder history.
