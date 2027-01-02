# Changelog

What someone who uses GFiles notices, newest first. The notes of a release are its section here.

## Next version

- **Size on disk** is a column now. It says what files and folders really take up on the drive, and the list can be sorted and
  grouped by it. Right-click the list's header to choose it. A folder is gone through first and says "…" until then.
- **A list can keep all of its columns.** Where they don't fit, they scroll sideways and the names stay in place: with
  `Shift` and the wheel, a swipe on the touchpad, `←` and `→`, or the bar at the foot of the list. Switch it on with
  **Settings → Layout → Keep all columns**.
- **Text files can be changed in the preview.** Switch it on with **Settings → Layout → Edit text files in the preview**, then
  press **Edit** over the text and save with `Ctrl+S`. GFiles asks before something that isn't saved is lost, and Windows
  waits with shutting down.
- **Copy picture** puts a picture itself on the clipboard, to paste it into a chat or a document. It is in the right-click menu
  under **More**, under the preview, and as a button in the corner of the picture.
- **A folder can have a color and a sign of its own.** Right-click it and choose **More → Folder icon…**. File Explorer shows
  the icon too, and it goes along when the folder is moved or copied. `Ctrl+Z` takes it back, also when the icon was chosen
  in the properties.
- **Search without accents.** `resume` finds `résumé`, and `muller` finds `Müller`. If you type the accent, only names that have
  it are found. With instant search on, GFiles has to update its service first: **Settings → Search** offers that.
- **External drives are searched while they are unplugged.** A search of the whole PC finds what was on them when instant
  search last saw them, and says which drive it is and how old its index is.
- **Names and folder sizes from Everything.** If Everything 1.5 or later runs on your PC, **Settings → Search → Search with
  Everything** uses its index for the drives that instant search doesn't have. That needs no administrator and works in a
  portable GFiles too.
- **GFiles speaks Vietnamese.** It comes up by itself if Windows is in Vietnamese, or choose it in **Settings → General**. The
  setup stays in English. Much of it is a first draft: [tell us what sounds wrong](docs/translating.md).
- **Move left** and **Move right** in the menu of a column's header put the column somewhere else, as dragging it does.
- The menu of the list's header can be used with the keyboard. Until now the keys went to the list behind it.
- **Size on disk** in the properties counts a file with several names in a folder once.
- **GFiles finds the devices on your network.** **Network → Devices on the network** in the sidebar shows computers, printers,
  scanners, media players, routers and whatever else answers, in groups as in File Explorer. A click on a computer opens its
  shared folders, one on a printer or a router opens its page in the browser. Computers that were found are in the sidebar too.
- **The Linux system of Docker Desktop** is in the sidebar under **WSL**, beside the other distributions.
- **Compatibility settings for all users**: the page **Compatibility** in the properties of a program now has them beside your
  own. Windows asks for an administrator when you save them.
- **Switch the inheritance of permissions off and on** under **Security → Advanced permissions** in the properties. Switched off,
  the inherited entries stay as the item's own, so nobody's access to it changes.
- If a drive doesn't keep permissions, such as a server that GFiles shows as a drive, the properties window says so when you save
  them. It used to close as if they had been saved.
- The home page uses the whole width of the small window you get with `F12`.
- **Clean up no longer offers parts of installed programs**, which it did when it looked through a whole drive. If a program
  stopped working after a clean-up, take the files back out of the Recycle Bin or install it again.
- With instant search on, folders show their sizes right away and not only after the first search.
- Moving the pointer over videos no longer fills the processor and the memory.
- A name can be changed from capital to small letters on USB sticks too.
- **Flatten folder** leaves the `desktop.ini` and the icon of a subfolder where they are. They used to move up, and the folder
  above could get the subfolder's icon.
- A file whose rename was cut off, as when the stick was pulled out, keeps its name within the temporary one. **Clean up** no
  longer offers it as a temporary file.
- `Alt+Enter` in the sidebar opens the properties of the folder, where it opened the folder itself.
- A phone that Windows takes a while to set up shows by itself.
- A right-click works in the box that renames, and in Windows' submenus that lie over the menu of GFiles.
- Buttons that come with the pointer can be seen when you get to them with `Tab`.
- The button that empties the Recycle Bin says **Delete permanently**. In most languages it said that the bin was empty.

## 0.6.0

- **A window for SQLite databases**: **Edit database** in the right-click menu, or the pencil in the preview. It shows every row
  of every table, however many there are, sorts and filters them, and has all that is in a cell beside them: long texts, JSON
  laid out, pictures. Cells and rows can be changed, added and deleted, also by pasting from a spreadsheet. `Ctrl+S` writes all of
  it at once or nothing, never over what another program has changed meanwhile, and there is a copy to go back to. Its tab
  **SQL** runs SQL of your own, with suggestions and a history. If something fails nothing is changed, and what would delete
  or change a whole table is asked about first. **Structure** shows and changes the tables themselves, their columns and
  indexes. Rows come in from CSV, Excel and OpenDocument, and go out as CSV, JSON or SQL. **New → SQLite database** makes an
  empty one, and a database can be checked and made smaller.
- **Rename with a second click on the name**, a slow one, as in File Explorer. The item has to be the only one selected, and a
  double click still opens it. **Settings → Files and folders** switches this off.
- **A right click on a part of the path** opens the menu of that folder.
- **Show more options for the empty space in a folder** and for the folders in the sidebar opens Windows' own menu, with what
  other programs add there. `Shift`+right click on empty space goes straight to it. What you make with its **New** can be named
  at once, and `Ctrl+Z` takes it back.
- **You choose what a new tab opens**: the home page as before, the folder you are in, or one you pick
  (**Settings → General → New tabs open**).
- **`Ctrl+Tab` can go to the tab you used last.** Hold `Ctrl` and press `Tab` again to go further back. It is off until you
  switch it on in **Settings → General**.
- **Drag an archive with the right button** and the menu offers to extract it where you let go, right there or in a folder of
  its own.
- **An archive can go to the Recycle Bin once it is extracted.** Only when everything came out of it, with all its parts, and
  `Ctrl+Z` brings it back. It is off until you switch it on in **Settings → Files and folders**.
- **A file that a program has open** no longer just stops a delete, a move or a rename. GFiles names the program and offers to
  close it, as the X on its window does, so it can ask about unsaved work first. If it still runs after ten seconds you can end
  it by force, after a warning. Then what you wanted goes on. **Who has it open?** in the right-click menu tells you at any
  time. Services, parts of Windows and File Explorer are only named.
- **A folder opens on the virtual desktop you are on.** If a GFiles window is there it gets a tab, otherwise a new window
  opens. GFiles used to take you to the desktop its window was on. **Settings → Advanced** switches this off.
- **`Ctrl+G` in the Open and Save dialogs of other programs** goes to the folder that was last in front in GFiles. A file name
  you typed stays. You can pick other keys or none in **Settings → Advanced**.
- **Pinned folders can stand in groups** in the sidebar. A group has a name, folds away and opens all its folders in tabs.
  File Explorer goes on showing the same pins as a plain list.
- **Changed settings**, the last page of the settings, lists what isn't as GFiles came. Each entry has the way to its setting
  and one back to how it was. For a bug report you can copy the list as text, without your paths and names.
- **3D models in the preview**: STL, OBJ, 3MF, glTF and GLB. Drag to turn a model, zoom with the wheel. Below it are its size
  and how many triangles it has. Of a model with more than five million you only see that.
- **Books in the preview**: EPUB and Kindle's MOBI, AZW, AZW3 and PRC, with cover, chapters and pictures. Of a book with a copy
  protection you see the title and the cover.
- **AVIF pictures need no extension from the Microsoft Store any more**, in the preview, among the tiles, in the search and for
  **Convert…**. Those with more than 8 bits to a color no longer come out too bright.
- **The sound of videos that Windows has no codec for** (AC-3, DTS, TrueHD) plays, once FFmpeg is there. The preview says so
  and has a button to install it.
- **The search in files reads text files and documents together.** With **Also look inside → Documents** switched on it left out
  text files, and nothing said so. With `ext:` in the box it reads only what can hold such files. A word that is in very
  many lines of text files leaves room in the list for what is in the documents.
- **A PDF can be deleted, moved and replaced while its preview is open.** GFiles kept the file open until now, which could
  also stop it from deleting the original of a folder that was given a password.
- **The preview of a Word file waits** while Word is asking you something in another window. It gave up at once before. If
  Word stays busy, the preview says so.
- **Names with letters beyond English are sorted by the region set in Windows**: é stands beside e, and Chinese names go by
  pinyin where the region is China. They used to come after z. Groups by name are in the same order.
- **A helper program that Windows can't start**, such as Difftastic on a PC without the Visual C++ runtime, no longer opens
  Windows' error message at every comparison. GFiles then compares line by line, as it does without Difftastic.
- **Install, repair and uninstall MSI packages from the right-click menu.** The last two are there when the package is
  installed on your PC. Windows' own installer does the work and asks as usual.
- **Drives locked by BitLocker** have a lock and say **Locked** in the sidebar and on the home page. A click on one opens
  Windows' window for the password, and once the drive is unlocked GFiles goes to it. GFiles never sees the password.
- **Tabs at the side**: **Settings → Appearance → Tabs** puts them below each other in a column at the side, with room for long
  names. They do all they do at the top. The column is as wide as you drag it, and shows only the icons when it is very narrow.
- **Previews in windows of their own**: a button in Quick Look, and a row in the menu of the preview pane. The window stays with
  its file while you go on in the list. It shows what is written to the file, follows it when it is moved or renamed, and says
  so when it is gone. Several can be open side by side, and a pin keeps one in front of all other windows.
- **Commands that were in English in every language** are translated again: **Install font**, **Convert…**, the Git commands,
  sorting and grouping in the palette, and about sixty more.

## 0.5.0

- **RAR archives open faster**, above all those with many small files, and GFiles reads them with open source code alone. A
  link in an older RAR now shows where it points, and a later part of a split archive lists what goes on in it even when the
  first part is missing.
- **`gfiles` in the terminal** opens folders, selects files, says what is open, finds files by name and converts them, with
  JSON for scripts. **Settings → Advanced** switches it on, and [a page of its own](docs/command-line.md) says what it can do.
- **GFiles for PCs with an ARM processor** (Windows 11), as a setup, a portable zip and through Scoop. winget and the
  Microsoft Store will have it once Microsoft has accepted GFiles there. It runs without Windows' translation, and can show
  the menus and previews of programs made for ARM. If you have GFiles on such a PC already, it changes over by itself with
  the update after this one and keeps your settings. Programs that add entries to the right-click menu only for x64 aren't
  in it any more then. To go back, install the setup for x64: GFiles stays with it. So far the version for ARM has only been
  tested on GitHub's machines.
- **Four more languages**: French, Italian, Portuguese (Brazil) and Hebrew. What GFiles adds to Glint used to be only in English
  and German. It is now in all twelve, and the setup speaks French and Italian too. Many of these texts are first drafts:
  [tell us what sounds wrong](docs/translating.md).
- **The details in the properties can be changed** also when another program has just read the file. They were read-only then.
- **A clone you stop leaves no folder behind.** That happened now and then, as Windows held on to a file for a moment.

## 0.4.0

- **Pin a tab** in its right-click menu. It stands on the left, only as wide as its icon, stays when you close tabs by key
  or middle button, and is there again at every start.
- **Give a tab a name** with a double-click on it or **Rename tab…** in its menu. It keeps the name when it goes to another
  folder.
- **Sort by up to three columns**: `Shift`+click on the header of the second and the third. The headers show which comes
  first.
- **Photos**, a new layout (`Ctrl+Shift+O`): pictures and videos side by side, each whole and in its own shape. If you like,
  the adaptive layout uses it for folders of pictures and videos (**Settings → Layout**).
- **Clean up** finds **duplicate files**: files with the same content below a folder, whatever their names. One click chooses
  all but the oldest, the newest or the one with the shortest path. One of each always stays, and GFiles looks at it again
  right before the others go to the Recycle Bin.
- **Rules for a folder** (**Rules…** in its right-click menu): files of a certain name, kind, size or age go to another
  folder, get a new name or go to the Recycle Bin. A preview shows what would happen, and one `Ctrl+Z` takes it all back. If
  you like, the rules run by themselves, for example in Downloads.
- **Drag attachments out of Outlook and pictures out of a browser** straight into a folder, onto a tab, into the sidebar or
  into an archive. `Ctrl+V` takes attachments you copied too, and files from a Remote Desktop window or from a ZIP that is
  open in File Explorer. Windows warns you before you open what came from the internet this way.
- **Take items out of the Recycle Bin to any folder**: drag them there, or cut and paste them. They get their old names back,
  and `Ctrl+Z` puts them back in the Recycle Bin.
- **Phones, cameras and music players** show in the sidebar and in This PC as soon as you plug them in, and open like any
  folder: with thumbnails, and with copying, dragging, renaming and deleting in both directions. If a phone is locked, GFiles
  tells you what to do on it.
- **Dialogs of older programs**: once GFiles answers the Open and Save dialogs of other programs (**Settings → Advanced**), it
  does the same for the older ones that installers still show, "Browse For Folder" among them.
- **Quick search finds more than files**: programs, Windows' settings and, if you switch them on, the bookmarks of your
  browsers. It also works out sums such as `12*4`, `15% of 80` or `3 GB in MB`, and `Enter` copies the result.
  `Ctrl+Shift+Enter` starts a program as administrator. Each group can be switched off in **Settings → Search**.
- **Preview mails, databases and notebooks**: mails (`.eml`, `.msg`) with their attachments, which you can open or drag out,
  SQLite databases as tables, and Jupyter notebooks as they read. Pictures from the internet in a mail aren't loaded.
- **Start OneDrive** when it is off: the sidebar says so, and a bar over its folders has a button to start it. Opening a file
  that is only online offers the same.
- **Instant search in the portable GFiles**, without a service or an administrator: it reads your NTFS drives itself while it
  runs. Switch it on in **Settings → Search**. Search as you type, folder sizes and the disk usage map work with it. What it
  read is gone when you close GFiles, unless you want it kept.
- The search in the settings finds the switch for the Open and Save dialogs.
- Files that you let go right after they reach a folder land in it. Before, such a quick drop could do nothing.
- When you drag files out of a GFiles window that lies behind another one, GFiles no longer jumps in front of the window
  that you want to drop them on.
- When GFiles answers another program's Open or Save dialog, it waits up to four seconds for that program. On a slow PC,
  GFiles gave up too early.
- When that dialog has a message up, such as "File not found", cancelling in GFiles no longer closes the dialog behind it.
  You see both and decide there.
- GFiles always offers the types of file of the other program's dialog. Now and then the list was missing.
- Keys work again when you go from the settings to a folder. Sometimes none did until you clicked somewhere.

## 0.3.0

Copying and packing are much faster in this version, and GFiles picks up a copy again after a crash. It can also change
what is in an archive, and has tools for PDFs.

### Copying and moving

- **Big copies are much faster.** GFiles now does them itself, however many files there are, and shows its own panel with
  **Pause** when one takes a while. Until now Windows copied from 5,000 files or 256 MB on. Folders that need an
  administrator, cloud files, links and encrypted files are still Windows' to copy. If you want Windows to do everything,
  turn off **Settings → Files and folders → Copy and move faster**.
- Copies between different drives run at the same time. Those that share a drive wait for each other.
- When a name is taken you can also choose **Replace if newer**.
- A file that is replaced stays until its copy is complete. A copy that fails or that you cancel leaves the old file there.
  Big files get their name only once they are whole.
- What couldn't be copied can be tried again with Windows, which asks for the rights it needs.
- **Settings → Files and folders → Speed limit** holds copies back, so that your network stays usable.
- **Copies go on after a crash.** When GFiles was closed, or the PC lost power, in the middle of a copy, GFiles offers to
  go on with it at the next start. Files that are copied already aren't copied again. A move compares each of
  them with its original first, and a copy does so with the last ones if Windows was restarted too. When a disk is pulled
  out during a copy, the copy waits for it.
- The PC doesn't fall asleep while GFiles copies, packs or unpacks. The screen may still turn off.

### Drives and archives

- **USB hard disks can be ejected** while GFiles shows them. Until now an open tab or instant search kept them from it.
  Drives that can be ejected have a button for it in the sidebar and on the home page, and **Eject** in their menu. Tabs on
  the drive go to **This PC**. While GFiles copies from or to a drive, it isn't ejected.
- **Map network drive…** and **Disconnect**, in the sidebar's **Network** section, in a drive's menu and in `Ctrl+K`.
- **Packing is several times faster.** Zip, 7z and tar.gz archives are packed on all cores, and archives with many small
  files are unpacked by several threads.
- **Compress with options…** asks for the archive's name, how hard to pack, a password and the size of its parts. It takes
  the place of **Compress with a password…**. **tar.gz** is new in **Compress to**.
- Zip and 7z archives can be split into parts, for a FAT32 stick or a mail. GFiles opens them from their first part
  (`photos.7z.001`), as 7-Zip does.
- **Change what is in a zip, a 7z or a tar**, compressed ones like `.tar.gz` too: delete, rename, make folders, paste, and
  drop files on any folder in it. Files are always copied in, and the originals stay. Deleting asks first, as an archive
  has no Recycle Bin. The old archive stays until the new one is complete.
- **Passwords of archives** are encrypted while GFiles keeps them. It forgets them when you close its window, when the PC
  goes to sleep, and after 15 minutes without use.

### PDFs

- **PDF tools**, off until you turn on **Settings → General → PDF tools**. The menu of PDFs then combines several into one,
  turns, moves, deletes and takes out pages, splits a PDF, makes it smaller, and sets or removes a password. The originals
  stay as they are, and everything happens on your PC.
- PDFs encrypted with AES-256 show in the preview after you type their password. Until now GFiles called them damaged.

### Everyday use

- **Duplicate** (`Ctrl+Alt+D`) puts a copy of the selection beside it.
- **New folders from a list…** makes a folder for each line. `2026\January` makes a folder in a folder.
- **Groups can be closed** with the arrow before their title, all of them with **Collapse all groups** in the title's menu
  and in `Ctrl+K`.
- **Files dragged with the right mouse button** open a menu when they are let go: copy, move or create a shortcut. The
  right-click menu now opens when the button is let go, as in File Explorer.
- **Programs start from the address bar** in the open folder, such as `cmd`, `wt` or `code .`.
- `Ctrl+Shift+A` searches the open tabs. Tabs of the same name now say which folder they are in, and resting on a tab
  shows its whole path.
- **Hold files over a folder or a tab** and it opens, so that you can drop them deeper inside. Held near the edge, they
  scroll the list.
- **Tabs, pins and Back follow a folder** that you rename or move in GFiles.
- What you delete is gone from every tab, pane and search at once, and comes back there with Undo.
- **The arrow keys in Photos** go through the whole folder when you open a picture from GFiles, as they do from File
  Explorer.
- The right-click menu warns of **programs that look like a document**, such as `invoice.pdf.exe`.
- Thumbnails show up faster. GFiles takes less memory while you don't see its window.
- Icons of files and folders are sharp on screens set to 125 or 150 %.

### Fixed

- **Moves can no longer take the wrong file.** Moving `report.` also deleted a `report` beside it, and a link or junction
  that was moved to another drive lost what it points at. Links now stay where they are, and GFiles says so.
- **Undo gives back what it took and no more.** When a folder had been copied, moved or restored into one of the same name,
  Undo also took what was there before. Items that stayed behind in a move are no longer on its list, and one that is
  gone no longer keeps the others from going back.
- What you drag or copy out of an archive arrives whatever its size. The copy queue was sometimes too late for it.
- In the columns layout, the menu of an item in another column acts on that item. It acted on the selection beside it.
- **Compare panes** no longer says "All match" of folders whose content nobody compared, and **Sync** waits while only one
  pane is in a folder that both have.
- **Labels, tags and comments on USB sticks** go along with each file. A folder that was copied into one of the same name
  put its own over those that were there.
- Files from an archive that you downloaded are marked as downloaded too, as File Explorer does it. Windows then asks
  before such a program runs.
- **Ask before moving to the Recycle Bin** works on a new Windows as well. GFiles asks now, not Windows.
- A drag ends when the button is let go, even while GFiles is busy.

## 0.2.2

- Key files of PuTTY's and WinSCP's (`.ppk`) open too when their password has letters like `£` or `ä`, and so do those whose
  key ends with zeros that an older program left out.
- With a key file, GFiles says whether its password is wrong or whether it can't read the key at all.
- **You can check a release yourself**: two machines build each version, and it only comes out when both made the same
  files, byte for byte. The [guide](docs/reproducible-builds.md) says how to build and compare them on your own PC.

## 0.2.1

- **SFTP with the SSH agent**: you can choose which of the agent's keys a server gets. Until now GFiles tried them all, and
  a server that allows only a few tries stopped with "Too many authentication failures".
- **Key files of PuTTY's** (`.ppk`), with or without a password, work for SFTP too.

## 0.2.0

- **A tree as a layout** (`Ctrl+Shift+8`): the arrow before a folder shows what is in it under its row, as deep as you
  like. `→` and `←` open and close folders. It can be the default layout too.
- **Convert…** in the menu of pictures, songs, videos and documents: photos to JPEG or one PDF, a video to MP4 or its
  sound to MP3, a Word document to PDF, and many more. Everything happens on your PC. For sound, videos and documents
  GFiles installs FFmpeg or pandoc when you first need them.
- **Connect to a server or cloud…**: SFTP, FTP and WebDAV servers, Google Drive, OneDrive and Dropbox open like a drive
  or a folder, for every program on the PC. The first connection installs rclone and WinFsp.
- **Folders with a password**: files and their names are encrypted on the disk. Make a new one or protect a folder you
  have, open it with its password or its recovery key, and lock it in the sidebar. The first one installs WinFsp.
- **Profiles**, each with its own settings, tabs, pinned folders, tags and connections, for work and home for example. A
  button beside the tabs switches between them.
- **Extensions** add commands to the menus and show more kinds of files in the preview. Install one from a folder, a zip or
  the address of its GitHub repository. GFiles shows what it may do first and holds it to that. How to write one is in
  the [guide](docs/extensions.md).
- **7z archives with a password** are as hard to break into as those of 7-Zip. Until now a password in one could be tried
  out about 2,000 times faster. If you made one with GFiles 0.1 that has to stay secret, make it again.
- Every dialog, the palette and the properties window open in the middle of the window.
- The small notices about updates and about taking over tags from Files close by themselves after a few seconds.

## 0.1.1

This version is for the Microsoft Store. In a copy from the setup program or the zip, nothing changes.

- **A package for the Microsoft Store**, which updates itself through the Store. `Win+E` can open GFiles there too. *Open in
  GFiles* in File Explorer needs the copy from the setup program.

## 0.1.0

The first version of GFiles, a file manager for Windows 10 (1809 or later) and 11. It has the look and the habits of
[Files](https://github.com/files-community/Files) v4.4 and runs on the engine of
[Glint](https://github.com/shadijhade/glint), so a folder opens in milliseconds.

- **The window of Files**: tabs in the title bar, sidebar, home page, info pane and status bar. Details, list, cards,
  grid and columns are there as layouts, and one that suits what is in the folder.
- **Panes and tabs**: up to six panes in a tab, tabs that you pull out into a window of their own, and everything open
  again after a restart.
- **Files' actions**, with their keys: create shortcuts, combine and flatten folders, hashes, signatures, compatibility
  settings, owners and permissions.
- **Git**: branches, commits, fetch, pull and push, and columns with the state of each file.
- **From Glint**: folder sizes in the list, instant search over whole drives, search in files, a map of disk usage,
  previews without the program for them, and archives that open like folders.
- **Your own way**: keys, toolbar, sidebar, themes and a picture behind the window. The Shelf collects files that you
  need again in a moment.
- **In other programs**: GFiles can take over `Win+E`, opening folders, and the Open and Save dialogs. All three are off
  until you turn them on.
- **From Files**: tags, pinned folders and settings come along, with a look at what changes first and a way back.

It comes as a setup program, which needs no administrator rights and keeps itself up to date, and as a zip that keeps its
settings beside the program. Files and Glint can stay installed next to it.

The setup program isn't signed yet, so Windows may stop it with "Windows protected your PC". **More info** and then
**Run anyway** starts it.
